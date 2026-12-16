//! Finding a host on the local network by its room code's room part.
//!
//! A hosted game answers a UDP broadcast on [`DISCOVERY_PORT`] that names its room part with the port it listens on.
//! The question and the answer carry no secret and no certificate: the joiner takes the answering address and then
//! proves the secret to it the usual way ([`crate::pake`]), so an answer from somebody else only costs the joiner a
//! refused connection. The answer is never longer than the question.

use crate::pake::{RoomCode, RoomId};
use crate::NetError;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

/// The UDP port a hosted game listens on for the question.
pub const DISCOVERY_PORT: u16 = 27021;

const ASK: &[u8; 5] = b"OBJ?2";
const ANSWER: &[u8; 5] = b"OBJ!2";
const QUESTION_LEN: usize = 5 + 4 + 3;

/// The answer of the host whose room part is `room` to a question datagram, or None when it is not a question for it.
pub fn answer_for(question: &[u8], room: RoomId, listen_port: u16) -> Option<Vec<u8>> {
    if question.len() != QUESTION_LEN || &question[..5] != ASK || question[9..12] != room.bits().to_be_bytes()[1..] {
        return None;
    }
    let mut a = ANSWER.to_vec();
    a.extend_from_slice(&question[5..9]);
    a.extend_from_slice(&listen_port.to_be_bytes());
    Some(a)
}

/// Asks the local network (and this machine) for the host of room `room` on `port` and collects the answers for
/// `wait`: the addresses players would connect to.
pub fn find_hosts(room: RoomId, port: u16, wait: Duration) -> Result<Vec<SocketAddr>, NetError> {
    crate::note_attempt();
    let s = UdpSocket::bind("0.0.0.0:0")?;
    s.set_broadcast(true)?;
    let mut nonce = [0u8; 4];
    rand_core::RngCore::fill_bytes(&mut rand_core::OsRng, &mut nonce);
    let mut q = ASK.to_vec();
    q.extend_from_slice(&nonce);
    q.extend_from_slice(&room.bits().to_be_bytes()[1..]);
    for to in [Ipv4Addr::BROADCAST, Ipv4Addr::LOCALHOST] {
        let _ = s.send_to(&q, SocketAddr::new(IpAddr::V4(to), port));
    }
    let end = Instant::now() + wait;
    let mut found: Vec<SocketAddr> = Vec::new();
    let mut buf = [0u8; 64];
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        s.set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
        let Ok((n, from)) = s.recv_from(&mut buf) else { break };
        if n == 11 && &buf[..5] == ANSWER && buf[5..9] == nonce {
            let host = SocketAddr::new(from.ip(), u16::from_be_bytes([buf[9], buf[10]]));
            if !found.contains(&host) {
                found.push(host);
            }
        }
    }
    Ok(found)
}

/// Looks for the host of a room code on the local network. Several answering hosts (two rooms with the same room part,
/// or somebody answering falsely) are tried one after the other. Err with the words when none takes it.
pub fn join_by_room(code: RoomCode, port: u16, wait: Duration) -> Result<crate::JoinCode, NetError> {
    let hosts = find_hosts(code.room, port, wait)?;
    match hosts.len() {
        0 => Err(NetError::Connect(
            "no game with this room code is hosting on this network (is the host on the same network and online play on? Otherwise use the code with the address)"
                .into(),
        )),
        1 => Ok(crate::JoinCode::with_secret(hosts[0], code.secret)),
        _ => {
            for h in hosts {
                let c = crate::JoinCode::with_secret(h, code.secret);
                if probe(&c).is_ok() {
                    return Ok(c);
                }
            }
            Err(NetError::Connect("hosts answered on this network, but none has this code's secret".into()))
        }
    }
}

/// Connects, proves the secret and hangs up: whether the code works.
pub fn probe(code: &crate::JoinCode) -> Result<(), NetError> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    rt.block_on(async {
        let (ep, conn) = crate::connect_raw(code, None, Duration::from_secs(3)).await?;
        conn.close(0u32.into(), b"probe");
        let _ = tokio::time::timeout(Duration::from_millis(300), ep.wait_idle()).await;
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_question_is_answered_and_the_answer_is_not_longer() {
        let room = RoomId::from_bits(0xA_BCDE);
        let q = [b"OBJ?2".as_slice(), &[1, 2, 3, 4], &[0x0A, 0xBC, 0xDE]].concat();
        let a = answer_for(&q, room, 27020).unwrap();
        assert!(a.len() <= q.len());
        assert_eq!(&a[5..9], &[1, 2, 3, 4]);
        assert_eq!(u16::from_be_bytes([a[9], a[10]]), 27020);
        assert!(answer_for(&q, RoomId::from_bits(0xA_BCDF), 1).is_none(), "another room's host stays quiet");
        assert!(answer_for(b"hello", room, 1).is_none() && answer_for(&[0; 12], room, 1).is_none());
    }
}
