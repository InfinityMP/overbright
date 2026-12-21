//! The SSH way (docs/developing/admin-protocol.md "An SSH tunnel"): the client starts
//! `ssh -N -L LOCAL.sock:/run/ob-server/admin.sock USER@HOST` itself, waits for the local end to appear, talks to it as
//! to a local socket, and stops the child and removes the local end when the session ends.
//!
//! - **SSH does the authentication**: the user's agent, keys, `~/.ssh/config` and `known_hosts`. Nothing of it is
//!   stored here. A passphrase or password prompt goes to the terminal as with any `ssh` (ssh reads it from the tty).
//! - **The local end** lives in a folder of the user's own with mode 0700: `$XDG_STATE_HOME/overbright/live`
//!   (`~/.local/state/overbright/live`), or `$XDG_RUNTIME_DIR/ob-live` when that path is too long for a socket. Its name holds
//!   the host and the process, so two sessions never meet. The client removes it as soon as it is connected (the
//!   ssh child keeps the forward it serves) and again at the end.
//! - **ssh's own words** are what a failure shows (`Permission denied (publickey)`, `Could not resolve hostname`, a
//!   refused forward): its error output is kept and shown when it stops before the forward is up.
//! - **A destination is never an option**: one that starts with `-` or holds a space or a control character is
//!   refused before anything starts (`-oProxyCommand=…` would run a program), and it is passed after `--`.
//! - Windows: OpenSSH there cannot forward to a local socket the standard library can open; the key way is the
//!   Windows way (a later part of #1079). `ssh -L 127.0.0.1:PORT:/run/ob-server/admin.sock` over TCP is a possible
//!   later addition for it.

use crate::Error;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The server's socket on the far side when none is named: the service's (`RuntimeDirectory=ob-server`).
pub const DEFAULT_REMOTE_SOCKET: &str = "/run/ob-server/admin.sock";

/// How long ssh has to set the forward up (it may be asking for a passphrase meanwhile).
pub const FORWARD_WAIT: Duration = Duration::from_secs(60);

/// Where and how to tunnel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SshWay {
    /// `USER@HOST`, `HOST`, or a `Host` of the user's ssh config.
    pub dest: String,
    /// The server's socket on that machine.
    pub remote_socket: String,
    /// The ssh program (`ssh` from the PATH).
    pub program: OsString,
    /// The folder for the local end (None: the user's state folder, see the module's words).
    pub local_dir: Option<PathBuf>,
}

impl SshWay {
    pub fn new(dest: &str) -> SshWay {
        SshWay {
            dest: dest.to_string(),
            remote_socket: DEFAULT_REMOTE_SOCKET.into(),
            program: "ssh".into(),
            local_dir: None,
        }
    }
}

/// Why a destination is refused, or None.
pub fn dest_problem(dest: &str) -> Option<&'static str> {
    if dest.is_empty() {
        return Some("it is empty");
    }
    if dest.starts_with('-') {
        return Some("it starts with '-' (it would be read as an option of ssh)");
    }
    if dest.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Some("it holds a space or a control character");
    }
    None
}

/// The ssh arguments for a forward from `local` to the server's socket.
pub fn ssh_args(w: &SshWay, local: &Path) -> Vec<OsString> {
    let mut fwd = local.as_os_str().to_owned();
    fwd.push(":");
    fwd.push(&w.remote_socket);
    let mut v: Vec<OsString> = ["-N", "-o", "ExitOnForwardFailure=yes", "-o", "ServerAliveInterval=15", "-o"]
        .iter()
        .map(OsString::from)
        .collect();
    // The local end is made owner-only by ssh itself (the folder is 0700 too), and a dead one in its place replaced.
    v.push("StreamLocalBindUnlink=yes".into());
    v.push("-o".into());
    v.push("StreamLocalBindMask=0177".into());
    v.push("-L".into());
    v.push(fwd);
    v.push("--".into());
    v.push(w.dest.clone().into());
    v
}

/// The local end's file name: the destination's letters and digits, and this process.
fn local_name(dest: &str, n: u32) -> String {
    let host: String = dest
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' })
        .take(40)
        .collect();
    format!("{host}-{}-{n}.sock", std::process::id())
}

/// The folder for local ends: given, else `$XDG_STATE_HOME/overbright/live` (`~/.local/state/…`), else the runtime
/// folder when the state folder's path would make a socket path too long.
fn local_dirs(given: Option<&Path>) -> Vec<PathBuf> {
    if let Some(d) = given {
        return vec![d.to_path_buf()];
    }
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from).filter(|p| p.is_absolute());
    let mut v = Vec::new();
    if let Some(s) = env("XDG_STATE_HOME").or_else(|| env("HOME").map(|h| h.join(".local").join("state"))) {
        v.push(s.join("overbright").join("live"));
    }
    if let Some(r) = env("XDG_RUNTIME_DIR") {
        v.push(r.join("ob-live"));
    }
    v
}

/// A socket path's limit (`sun_path` is 104 bytes on macOS, 108 on Linux, with its NUL).
const SOCKET_PATH_MAX: usize = 100;

/// A running forward: the ssh child and its local end. Dropping it stops the child and removes the local end.
pub struct Tunnel {
    child: Child,
    local: PathBuf,
    stderr: Arc<Mutex<String>>,
}

impl std::fmt::Debug for Tunnel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Tunnel").field("local", &self.local).finish_non_exhaustive()
    }
}

impl Tunnel {
    /// Starts ssh and waits until the forward is up (its local end is a socket), or says why not with ssh's words.
    pub fn open(w: &SshWay) -> Result<Tunnel, Error> {
        if let Some(why) = dest_problem(&w.dest) {
            return Err(Error::Connect(format!("ssh destination '{}': {why}", w.dest)));
        }
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = local_name(&w.dest, n);
        let mut why_not = Vec::new();
        let mut local = None;
        for d in local_dirs(w.local_dir.as_deref()) {
            let p = d.join(&name);
            if p.as_os_str().len() > SOCKET_PATH_MAX {
                why_not.push(format!("{}: the path is too long for a socket", d.display()));
                continue;
            }
            match own_folder(&d) {
                Ok(()) => {
                    local = Some(p);
                    break;
                }
                Err(e) => why_not.push(format!("{}: {e}", d.display())),
            }
        }
        let Some(local) = local else {
            return Err(Error::Connect(format!("no folder for the tunnel's local end ({})", why_not.join("; "))));
        };
        let mut cmd = Command::new(&w.program);
        cmd.args(ssh_args(w, &local)).stdin(Stdio::inherit()).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| {
            Error::Connect(format!("ssh could not be started ({}): {e}", Path::new(&w.program).display()))
        })?;
        let stderr = Arc::new(Mutex::new(String::new()));
        if let Some(mut err) = child.stderr.take() {
            let keep = stderr.clone();
            std::thread::spawn(move || {
                use std::io::Read;
                let mut buf = [0u8; 1024];
                while let Ok(n) = err.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let mut k = keep.lock().unwrap_or_else(|p| p.into_inner());
                    if k.len() < 8192 {
                        k.push_str(&String::from_utf8_lossy(&buf[..n]));
                    }
                }
            });
        }
        let t = Tunnel { child, local, stderr };
        t.wait_up(w)
    }

    fn wait_up(mut self, w: &SshWay) -> Result<Tunnel, Error> {
        let until = Instant::now() + FORWARD_WAIT;
        loop {
            if is_socket(&self.local) {
                return Ok(self);
            }
            if let Ok(Some(status)) = self.child.try_wait() {
                // Let the reader thread take ssh's last words.
                std::thread::sleep(Duration::from_millis(100));
                let words = self.ssh_words();
                return Err(Error::Connect(if words.is_empty() {
                    format!("ssh to {} stopped ({status}) before the forward was up", w.dest)
                } else {
                    format!("ssh to {}: {words}", w.dest)
                }));
            }
            if Instant::now() > until {
                return Err(Error::Connect(format!(
                    "ssh to {}: the forward to {} was not up within {} s",
                    w.dest,
                    w.remote_socket,
                    FORWARD_WAIT.as_secs()
                )));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// What ssh wrote to its error output, cleaned for a terminal (one line a message, no control characters).
    pub fn ssh_words(&self) -> String {
        let s = self.stderr.lock().unwrap_or_else(|p| p.into_inner()).clone();
        s.lines()
            .map(|l| ob_net_proto::admin::admin_text_clean(l, 200))
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" / ")
    }

    /// The local end.
    pub fn local(&self) -> &Path {
        &self.local
    }

    /// Removes the local end's path (the connection made through it stays).
    pub fn forget_path(&self) {
        if is_socket(&self.local) {
            let _ = std::fs::remove_file(&self.local);
        }
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.forget_path();
    }
}

#[cfg(unix)]
fn is_socket(p: &Path) -> bool {
    use std::os::unix::fs::FileTypeExt;
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_socket())
}

#[cfg(not(unix))]
fn is_socket(_p: &Path) -> bool {
    false
}

/// Makes the folder (0700) when missing and checks it is the user's own and closed to others' writes.
#[cfg(unix)]
fn own_folder(d: &Path) -> Result<(), String> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    if std::fs::symlink_metadata(d).is_err() {
        std::fs::DirBuilder::new().recursive(true).mode(0o700).create(d).map_err(|e| e.to_string())?;
    }
    let m = std::fs::symlink_metadata(d).map_err(|e| e.to_string())?;
    let f = crate::folder::FolderFacts {
        symlink: m.file_type().is_symlink(),
        dir: m.is_dir(),
        uid: m.uid(),
        mode: m.mode(),
    };
    // SAFETY: geteuid has no preconditions and cannot fail.
    let me = unsafe { libc::geteuid() };
    match crate::folder::folder_problem(&f, me) {
        Some(why) => Err(why.replace("the server's user", "your user")),
        None => Ok(()),
    }
}

#[cfg(not(unix))]
fn own_folder(_d: &Path) -> Result<(), String> {
    Err("this system cannot open a local socket (use an operator key, a later version)".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_destination_is_never_an_option_and_goes_after_the_double_dash() {
        assert_eq!(dest_problem("op@lakeside"), None);
        assert_eq!(dest_problem("lakeside-box"), None);
        assert!(dest_problem("-oProxyCommand=touch /tmp/x").is_some());
        assert!(dest_problem("op@host -v").is_some());
        assert!(dest_problem("op@host\n").is_some());
        assert!(dest_problem("").is_some());
        let w = SshWay::new("op@lakeside");
        let a = ssh_args(&w, Path::new("/home/op/.local/state/overbright/live/x.sock"));
        let a: Vec<String> = a.iter().map(|s| s.to_string_lossy().into_owned()).collect();
        assert_eq!(a.last().unwrap(), "op@lakeside");
        assert_eq!(a[a.len() - 2], "--");
        assert!(a.contains(&"-N".to_string()));
        assert!(a.contains(&"ExitOnForwardFailure=yes".to_string()));
        assert!(a.contains(&"ServerAliveInterval=15".to_string()));
        assert!(a.contains(&"/home/op/.local/state/overbright/live/x.sock:/run/ob-server/admin.sock".to_string()));
    }

    #[test]
    fn local_names_are_plain_and_short() {
        let n = local_name("op@lake side/../x", 3);
        assert!(n.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)), "{n}");
        assert!(!n.contains('/'));
        assert!(local_name(&"h".repeat(500), 0).len() < 70);
    }
}
