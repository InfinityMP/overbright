//! A plain UDP socket for QUIC where quinn's own UDP layer cannot set up its socket: one datagram per call, no
//! ECN marks, no packet info, no segmentation offload. quinn's layer refuses a socket whose network stack lacks one
//! of the options it sets (seen with Windows programs under Wine, which reject the ECN receive option); QUIC works
//! without them, only a little less efficiently.

use quinn::{
    AsyncUdpSocket, UdpPoller,
    udp::{RecvMeta, Transmit},
};
use std::fmt;
use std::io::{self, IoSliceMut};
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};

pub(crate) struct PlainSocket {
    io: tokio::net::UdpSocket,
}

impl fmt::Debug for PlainSocket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PlainSocket({:?})", self.io.local_addr())
    }
}

impl PlainSocket {
    /// Takes a bound socket; must be called inside a tokio runtime.
    pub(crate) fn wrap(socket: std::net::UdpSocket) -> io::Result<Arc<dyn AsyncUdpSocket>> {
        socket.set_nonblocking(true)?;
        Ok(Arc::new(PlainSocket { io: tokio::net::UdpSocket::from_std(socket)? }))
    }
}

struct Writable(Arc<PlainSocket>);

impl fmt::Debug for Writable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Writable")
    }
}

impl UdpPoller for Writable {
    fn poll_writable(self: Pin<&mut Self>, cx: &mut Context) -> Poll<io::Result<()>> {
        self.0.io.poll_send_ready(cx)
    }
}

impl AsyncUdpSocket for PlainSocket {
    fn create_io_poller(self: Arc<Self>) -> Pin<Box<dyn UdpPoller>> {
        Box::pin(Writable(self))
    }

    fn try_send(&self, t: &Transmit) -> io::Result<()> {
        match self.io.try_send_to(t.contents, t.destination) {
            Ok(_) => Ok(()),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Err(e),
            // As quinn's own layer: a datagram that cannot be sent is lost, QUIC sends it again.
            Err(e) => {
                log::debug!("online: a datagram was not sent: {e}");
                Ok(())
            }
        }
    }

    fn poll_recv(
        &self,
        cx: &mut Context<'_>,
        bufs: &mut [IoSliceMut<'_>],
        meta: &mut [RecvMeta],
    ) -> Poll<io::Result<usize>> {
        let (Some(buf), Some(m)) = (bufs.first_mut(), meta.first_mut()) else { return Poll::Ready(Ok(0)) };
        let mut rb = tokio::io::ReadBuf::new(buf);
        loop {
            match self.io.poll_recv_from(cx, &mut rb) {
                Poll::Ready(Ok(addr)) => {
                    let len = rb.filled().len();
                    *m = RecvMeta { addr, len, stride: len, ecn: None, dst_ip: None };
                    return Poll::Ready(Ok(1));
                }
                // Windows reports an earlier send's "port unreachable" on the next receive: not this socket's fault.
                Poll::Ready(Err(e)) if e.kind() == io::ErrorKind::ConnectionReset => {
                    rb.clear();
                    continue;
                }
                other => return other.map(|r| r.map(|_| 0)),
            }
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.io.local_addr()
    }

    fn max_transmit_segments(&self) -> usize {
        1
    }

    fn max_receive_segments(&self) -> usize {
        1
    }

    fn may_fragment(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{identity::ServerIdentity, tls};

    /// A QUIC connection, a stream and a datagram both ways with both ends on the plain socket.
    #[test]
    fn quic_runs_over_plain_sockets() {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async {
            let id = ServerIdentity::generate().unwrap();
            let mut scfg = quinn::ServerConfig::with_crypto(Arc::new(tls::server_crypto(&id, tls::Service::Game).unwrap()));
            scfg.transport_config(Arc::new(crate::transport_config()));
            let runtime = quinn::default_runtime().unwrap();
            let s = PlainSocket::wrap(std::net::UdpSocket::bind("127.0.0.1:0").unwrap()).unwrap();
            let addr = s.local_addr().unwrap();
            let server = quinn::Endpoint::new_with_abstract_socket(
                quinn::EndpointConfig::default(),
                Some(scfg),
                s,
                runtime.clone(),
            )
            .unwrap();
            let c = PlainSocket::wrap(std::net::UdpSocket::bind("127.0.0.1:0").unwrap()).unwrap();
            let mut client =
                quinn::Endpoint::new_with_abstract_socket(quinn::EndpointConfig::default(), None, c, runtime).unwrap();
            client.set_default_client_config(tls::client_config(Some(id.fingerprint())).unwrap());
            let accept = tokio::spawn(async move {
                let conn = server.accept().await.unwrap().await.unwrap();
                let (mut send, mut recv) = conn.accept_bi().await.unwrap();
                let got = recv.read_to_end(64).await.unwrap();
                send.write_all(&got).await.unwrap();
                send.finish().unwrap();
                let d = conn.read_datagram().await.unwrap();
                conn.send_datagram(d).unwrap();
                conn.closed().await;
            });
            let conn = client.connect(addr, tls::SERVER_NAME).unwrap().await.unwrap();
            let (mut send, mut recv) = conn.open_bi().await.unwrap();
            send.write_all(b"hello").await.unwrap();
            send.finish().unwrap();
            assert_eq!(recv.read_to_end(64).await.unwrap(), b"hello");
            conn.send_datagram(b"pose".to_vec().into()).unwrap();
            assert_eq!(&conn.read_datagram().await.unwrap()[..], b"pose");
            conn.close(0u32.into(), b"done");
            let _ = accept.await;
        });
    }
}
