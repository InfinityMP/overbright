//! The admin protocol's client (Studio Live, #1079; the protocol: docs/developing/admin-protocol.md).
//!
//! Used by `ob-server admin …` (the operator's command line) and by Studio's Live page. No window, no server code, no
//! async runtime: plain threads and blocking streams.
//!
//! - [`client`]: one session ([`Client`]): the hello, typed requests, every page of a list, live updates, the
//!   server's request budget kept on this side.
//! - [`ssh`]: the SSH way ([`ssh::Tunnel`]): an `ssh -L` child forwarding a local socket to the server's.
//! - [`folder`]: the socket folder's check (the server's before it binds, the client's before it trusts a socket).
//! - [`live`]: a session on a background thread for a window that must never wait ([`live::Live`]): the latest
//!   snapshot, reconnects, and requests answered through a channel.
//! - [`fixture`]: a recorded set of answers ([`fixture::Fixture`], `ob-server admin record FILE`) that Studio draws
//!   from without a server (`--live-fixture FILE`).
//! - [`find`]: where the server's socket is on this machine when nobody named it.
//! - [`target`]: the command line's words for targets and durations; [`json`]: the `--json` form of an answer.
//! - [`keys`]: operator keys (`ob-server admin key new`), which sign in on the key way ([`Way::Remote`]: a QUIC
//!   connection to the server's own port, its certificate pinned, `ob_net::admin_remote`).
//!
//! Platforms: the socket and the SSH way are Unix (Linux, macOS). On Windows the crate builds, and both say they are
//! not available there; Windows reaches a server with an operator key ([`Way::Remote`]).

pub mod client;
pub mod find;
pub mod fixture;
pub mod folder;
pub mod json;
pub mod keys;
pub mod live;
pub mod ssh;
pub mod target;

pub use client::{Client, RemoteWay, Way, Welcome};

/// Why a session could not be opened or a request did not go through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The server could not be reached (no socket, ssh failed, permission): the words say why.
    Connect(String),
    /// The server at that address shows another certificate than the pinned one (the words name both).
    WrongPin(String),
    /// The server speaks another admin version.
    Version { server: u16 },
    /// The server refused the request (or the session).
    Refused(ob_net_proto::admin::AdminRefusal),
    /// The server closed the session.
    Closed,
    /// No answer in time.
    Timeout,
    /// The server sent something this client cannot take.
    Protocol(String),
    /// Reading or writing the stream failed.
    Io(String),
}

impl Error {
    pub(crate) fn io(e: std::io::Error) -> Error {
        match e.kind() {
            std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::ConnectionReset => Error::Closed,
            _ => Error::Io(e.to_string()),
        }
    }

    /// The words for a person (the CLI's stderr, Studio's status line).
    pub fn words(&self) -> String {
        match self {
            Error::Connect(w) => w.clone(),
            Error::WrongPin(w) => format!("This is not the server the pin names ({w})."),
            Error::Version { server } => ob_net_proto::admin::version_words(*server),
            Error::Refused(r) => r.words(),
            Error::Closed => "The server closed the admin session.".into(),
            Error::Timeout => "The server did not answer in time. An action may still take effect: look at the audit log before \
                               you try again."
                .into(),
            Error::Protocol(w) => format!("The server sent something this program cannot read: {w}"),
            Error::Io(w) => format!("The admin session broke: {w}"),
        }
    }

    /// What to do about an error that trying again does not mend (None: trying again may help).
    pub fn advice(&self) -> Option<&'static str> {
        use ob_net_proto::admin::AdminRefusal;
        match self {
            Error::Refused(AdminRefusal::BadProof) => Some(
                "Ask the server's owner to check your key's line in its admin keys file (the whole line, and its until= \
                 day), then connect again. Three refused sign-ins lock your address out for 10 minutes.",
            ),
            Error::WrongPin(_) => Some(
                "Do not go on before the server's owner has confirmed its pin over a channel you trust (the 'admin pin:' \
                 line of ob-server --check-config): it may be another server, or this one has a new certificate.",
            ),
            _ => None,
        }
    }

    /// The command line's exit code: 2 for a refusal, 1 for everything else (could not connect, broke).
    pub fn exit_code(&self) -> i32 {
        match self {
            Error::Refused(_) => 2,
            _ => 1,
        }
    }
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.words())
    }
}

impl std::error::Error for Error {}
