//! LAN discovery by a real broadcast (#744): a question sent only to 255.255.255.255, never to this machine's own
//! address, reaches a hosted game's discovery socket and is answered from a private LAN address. The other discovery
//! tests ask the broadcast address and loopback together; this one proves the broadcast path alone.
//!
//! Needs a network with a broadcast route: the machine's LAN, or the private network the checks give the tests
//! (scripts/checks/home_mask.sh, HOME_MASK_NET=private: loopback plus a dummy LAN). Without one the test fails and says
//! so; it never passes without having seen the broadcast answered.

use ob_server::Server;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

#[test]
fn a_room_question_sent_only_by_broadcast_is_answered_from_the_lan() {
    let mut s = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0));
    // Any free port: a fixed 27021 would meet other test runs on this machine.
    s.discovery = Some(0);
    let h = s.start().expect("server starts");
    let dport = h.discovery_port().expect("discovery is on");
    let room = h.room_code().room;
    // The room question (discovery.rs): "OBJ?2", a nonce, the room part's low three bytes.
    let nonce = [0x5a, 0x17, 0xc3, 0x09];
    let mut q = b"OBJ?2".to_vec();
    q.extend_from_slice(&nonce);
    q.extend_from_slice(&room.bits().to_be_bytes()[1..]);
    let sock = UdpSocket::bind("0.0.0.0:0").unwrap();
    sock.set_broadcast(true).unwrap();
    if let Err(e) = sock.send_to(&q, SocketAddr::new(IpAddr::V4(Ipv4Addr::BROADCAST), dport)) {
        panic!("no broadcast route here ({e}): run on a LAN or under scripts/checks/home_mask.sh with HOME_MASK_NET=private");
    }
    let end = Instant::now() + Duration::from_secs(3);
    let mut buf = [0u8; 64];
    let mut seen = Vec::new();
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        sock.set_read_timeout(Some(left.max(Duration::from_millis(1)))).unwrap();
        let Ok((n, from)) = sock.recv_from(&mut buf) else { break };
        seen.push(from);
        if n == 11 && &buf[..5] == b"OBJ!2" && buf[5..9] == nonce {
            assert_eq!(u16::from_be_bytes([buf[9], buf[10]]), h.local_addr().port(), "the answer names the game's port");
            assert!(!from.ip().is_loopback(), "a broadcast answer comes over the LAN, not loopback: {from}");
            assert!(ob_net::discovery::private_address(from), "answered from a private address: {from}");
            h.stop();
            return;
        }
    }
    panic!("no answer to the broadcast question within 3 s (datagrams from {seen:?})");
}
