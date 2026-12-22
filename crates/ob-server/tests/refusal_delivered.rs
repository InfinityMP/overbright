//! A refused player gets the reason however late the game reads its stream, and on a poor link (the server closes only after the
//! refusal was acknowledged, and quinn keeps what a closed connection already received). Loopback only.
use ob_net_proto::*;
use ob_server::{Server, ServerConfig, ServerHandle};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

fn start(config: ServerConfig) -> ServerHandle {
    let mut s = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.discovery = Some(0);
    s.config = config;
    s.max_per_ip = 64;
    s.limits = ob_net::Limits { handshake_burst: 1000, handshakes_per_minute: 60_000, ..ob_net::Limits::default() };
    s.start().expect("server starts")
}

/// One refused client (an older protocol) whose application reads `read_after` after the hello went out. Only that
/// task waits: the connection itself keeps acknowledging, as a game with a slow frame does. Returns what it read.
async fn refused_client(code: &ob_net::JoinCode, read_after: Duration) -> Result<ServerMsg, String> {
    let (_ep, conn) = ob_net::connect_raw(code, None, Duration::from_secs(5)).await.map_err(|e| e.to_string())?;
    let (mut send, mut recv) = conn.open_bi().await.map_err(|e| e.to_string())?;
    let hello = ClientMsg::Hello { version: PROTOCOL_VERSION - 1, build: "old".into() };
    send.write_all(&codec::encode_control(&hello).unwrap()).await.map_err(|e| e.to_string())?;
    tokio::time::sleep(read_after).await;
    let mut fr = codec::FrameReader::new();
    let mut buf = [0u8; 512];
    loop {
        match recv.read(&mut buf).await {
            Ok(Some(n)) => {
                fr.push(&buf[..n]);
                if let Some(p) = fr.next_frame().unwrap() {
                    let m = codec::decode_control::<ServerMsg>(&p).unwrap();
                    // Like the game: once the reason is read, the connection is let go.
                    conn.close(0u32.into(), b"bye");
                    return Ok(m);
                }
            }
            Ok(None) => return Err("closed with no reason".into()),
            Err(e) => return Err(format!("connection lost: {e}")),
        }
    }
}

fn lost_of_20(config: ServerConfig) -> usize {
    let h = start(config);
    let code = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let mut lost = 0;
    for i in 0..20u64 {
        let delay = Duration::from_millis(200 + (i % 4) * 200); // 200..800 ms
        match rt.block_on(refused_client(&code, delay)) {
            Ok(ServerMsg::Refused(RefuseReason::VersionMismatch { .. })) => {}
            other => {
                eprintln!("attempt {i} (read after {delay:?}): {other:?}");
                lost += 1;
            }
        }
    }
    h.stop();
    lost
}

#[test]
fn a_refusal_read_late_still_arrives() {
    let lost = lost_of_20(ServerConfig::default());
    eprintln!("refusals lost: {lost} of 20");
    assert_eq!(lost, 0, "the reason of a refusal was lost {lost} of 20 times");
}

fn stalled_client_lost_of_20(config: ServerConfig) -> usize {
    use ob_net::{Client, ClientEvent, ClientOptions, JoinRequest};
    let h = start(ServerConfig { accept_builds: vec!["0.99.0-pinned".into()], ..config });
    let code = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let mut lost = 0;
    for i in 0..20u64 {
        // The game's connection thread is busy for 300..900 ms right after its hello (a slow frame).
        let stall = Duration::from_millis(300 + (i % 4) * 200); // 300..900 ms
        let opts = ClientOptions { build: "0.13.9".into(), stall_after_hello: stall, ..ClientOptions::default() };
        let req =
            JoinRequest { room: "r".into(), profile: Profile { name: "T".into(), car: 2, color: 1 }, resume: None };
        let mut c = Client::connect(&code, req, opts).expect("client starts");
        let end = Instant::now() + Duration::from_secs(8);
        let mut got = false;
        let mut last = String::new();
        'poll: while Instant::now() < end {
            for e in c.poll_events() {
                match e {
                    ClientEvent::Msg(ServerMsg::Refused(RefuseReason::Other(_))) => {
                        got = true;
                        break 'poll;
                    }
                    ClientEvent::Closed(t) => {
                        last = t;
                        break 'poll;
                    }
                    _ => {}
                }
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        if !got {
            eprintln!("attempt {i} (stall {stall:?}): no reason; ended with {last:?}");
            lost += 1;
        }
        c.close();
    }
    h.stop();
    lost
}

/// The game's own client, its connection thread stalled right after the hello: the player still reads why.
#[test]
fn a_game_with_a_slow_frame_still_reads_why_it_was_refused() {
    let lost = stalled_client_lost_of_20(ServerConfig::default());
    eprintln!("real client, refusals lost: {lost} of 20");
    assert_eq!(lost, 0, "the reason was lost {lost} of 20 times");
}

/// A player on a poor link: the server's packets are delayed and often dropped, so the refusal needs a resend that
/// takes longer than the server's old half-second wait for the acknowledgement. The game reads at once.
#[test]
fn a_refusal_over_a_lossy_link_still_arrives() {
    let mut s = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.discovery = Some(0);
    s.max_per_ip = 64;
    s.limits = ob_net::Limits { handshake_burst: 1000, handshakes_per_minute: 60_000, ..ob_net::Limits::default() };
    s.link = Some(ob_net::LinkProfile {
        seed: 7,
        latency_ms: 120.0,
        jitter_ms: 20.0,
        loss: 0.35,
        ..ob_net::LinkProfile::perfect(7)
    });
    let h = s.start().expect("server starts");
    let code = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let mut lost = 0;
    let mut connected = 0;
    for i in 0..20 {
        match rt.block_on(refused_client(&code, Duration::ZERO)) {
            Ok(ServerMsg::Refused(RefuseReason::VersionMismatch { .. })) => connected += 1,
            Err(e) if e.contains("connect") || e.contains("timed out") && !e.contains("closed") => {
                eprintln!("attempt {i}: never connected: {e}");
            }
            other => {
                eprintln!("attempt {i}: {other:?}");
                lost += 1;
            }
        }
    }
    h.stop();
    eprintln!("lossy link: reason read {connected}, lost {lost} of 20");
    assert_eq!(lost, 0, "the reason of a refusal was lost {lost} of 20 times");
}

/// The default linger is a short one: a refusal read late arrives (the tests above), it holds a refusal's connection
/// only that long, and the server's stop takes at most that much longer.
#[test]
fn the_default_linger_is_short_and_does_not_slow_refusals_or_the_stop() {
    let linger = ServerConfig::default().close_linger_us;
    assert!((50_000..=200_000).contains(&linger), "the default linger is about 100 ms, not {linger} us");
    let h = start(ServerConfig::default());
    let code = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    // A reader that takes the reason at once: the refusal needs no more than the linger beyond the plain round trips.
    let mut slowest = Duration::ZERO;
    for _ in 0..10 {
        let t = Instant::now();
        let m = rt.block_on(refused_client(&code, Duration::ZERO));
        assert!(matches!(m, Ok(ServerMsg::Refused(RefuseReason::VersionMismatch { .. }))), "{m:?}");
        slowest = slowest.max(t.elapsed());
    }
    eprintln!("slowest refusal read at once: {slowest:?} (linger {linger} us)");
    assert!(slowest < Duration::from_millis(100) + Duration::from_micros(linger), "a refusal read at once took {slowest:?}");
    // The stop with a refusal in flight, with and without the linger: the linger adds nothing to it.
    let stop_with = |linger_us: u64| {
        let h = start(ServerConfig { close_linger_us: linger_us, ..ServerConfig::default() });
        let code = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
        let late = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            let _ = rt.block_on(refused_client(&code, Duration::from_millis(50)));
        });
        std::thread::sleep(Duration::from_millis(20));
        let t = Instant::now();
        h.stop();
        let stop = t.elapsed();
        let _ = late.join();
        stop
    };
    let (without, with) = (0..3).map(|_| (stop_with(0), stop_with(linger))).min_by_key(|(a, b)| *b + *a).unwrap();
    eprintln!("stop with a refusal in flight: {without:?} with no linger, {with:?} with {linger} us");
    // A connection that closes only just before the endpoint does is still draining when the stop waits for it (the
    // transport's own draining period, ~3 round-trip timeouts), so the stop may take up to the linger more, never more.
    assert!(with < without + Duration::from_micros(linger), "the linger held the stop: {with:?} against {without:?}");
}
