//! The admin protocol's local socket (#1079 L4, docs/developing/admin-protocol.md "The local socket").
//!
//! - **Where**: `admin-socket = PATH`; by default `$RUNTIME_DIRECTORY/admin.sock` (systemd's `RuntimeDirectory=`),
//!   else `$XDG_RUNTIME_DIR/ob-server-PORT/admin.sock`, else off ([`default_path`]). `admin-socket = off` turns it off.
//! - **The folder** is made if missing; it must be a real folder (not a symlink) of the server's own user that neither
//!   group nor others may write ([`folder_problem`], the rule of SSH's StrictModes). Otherwise the socket is not opened
//!   (one log line; the game server still starts).
//! - **Who may reach it**: with no group set, folder 0700 and socket 0600: the server's user (and root). With
//!   `admin-group`, folder 0750 and socket 0660, both of that group. With `admin-watch-group` (a second group), the
//!   socket's file mode cannot name two groups: the folder is 0711 and the socket 0666, so every local user can
//!   connect and **the peer check alone decides** (as the system D-Bus socket does). Either way every connection is
//!   checked with the kernel's peer credentials before a byte is read ([`role_for`]): the server's user and root are
//!   owner, `admin-group` members moderate, `admin-watch-group` members watch, anybody else is closed and logged as
//!   `admin: refused local user UID`.
//! - **A leftover socket** is removed only when it is a socket of the server's user and nothing answers on it; a
//!   second server answering there keeps it, and this one opens no socket ([`clear_leftover`]).
//! - **The socket is bound without changing the process's umask** (other threads may be making files): it is made in
//!   the checked folder, which nobody else may enter yet (0700) or write (0750, 0711), then given its mode and group.
//!
//! Windows: Rust's standard library has no Unix sockets there; a named pipe with an owner-only ACL comes later as its
//! own part. On Windows [`open`] says so and the server runs without the admin socket.

// The folder's rule is shared with the client, which checks a socket's folder before it trusts it (ob-admin).
#[cfg(unix)]
use ob_admin::folder::{FolderFacts, folder_problem};
use ob_net_proto::admin::Role;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// The socket's file name in its folder.
pub const SOCKET_NAME: &str = "admin.sock";

/// Seconds a new session has for its `Hello`.
pub const HELLO_SECS: u64 = 10;

/// A group named in the settings, resolved at the start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub name: String,
    pub gid: u32,
}

/// The local socket's settings (`admin-socket`, `admin-group`, `admin-watch-group`, `admin-sessions`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SocketConfig {
    pub path: PathBuf,
    /// Members are `moderate`.
    pub group: Option<Group>,
    /// Members are `watch`.
    pub watch_group: Option<Group>,
    /// Sessions open at once ([`ob_net_proto::admin::limits::LOCAL_SESSIONS`]).
    pub sessions: usize,
}

impl SocketConfig {
    pub fn new(path: PathBuf) -> Self {
        SocketConfig { path, group: None, watch_group: None, sessions: ob_net_proto::admin::limits::LOCAL_SESSIONS }
    }

    /// (folder mode, socket mode, the group both get).
    pub fn modes(&self) -> (u32, u32, Option<u32>) {
        match (&self.group, &self.watch_group) {
            (_, Some(_)) => (0o711, 0o666, None),
            (Some(g), None) => (0o750, 0o660, Some(g.gid)),
            (None, None) => (0o700, 0o600, None),
        }
    }

    /// The `--check-config` lines.
    pub fn describe(&self) -> Vec<String> {
        let mut who = "the server's own user and root (owner)".to_string();
        if let Some(g) = &self.group {
            who.push_str(&format!(", group {} (moderate)", g.name));
        }
        if let Some(g) = &self.watch_group {
            who.push_str(&format!(", group {} (watch)", g.name));
        }
        let mut v = vec![
            format!("admin socket: {}", self.path.display()),
            format!("admin socket: who may connect: {who}; at most {} sessions at once", self.sessions),
        ];
        let (fm, sm, _) = self.modes();
        v.push(if self.watch_group.is_some() {
            format!(
                "admin socket: folder {fm:o}, socket {sm:o}: every local user can reach it and the peer check alone decides (two groups cannot share one file mode)"
            )
        } else {
            format!("admin socket: folder {fm:o}, socket {sm:o}")
        });
        v
    }
}

/// The socket's default place: `$RUNTIME_DIRECTORY` (systemd; the first of several), else `$XDG_RUNTIME_DIR/ob-server-PORT`,
/// else none (the admin socket is off).
pub fn default_path(runtime_directory: Option<&OsStr>, xdg_runtime_dir: Option<&OsStr>, port: u16) -> Option<PathBuf> {
    let first = |v: &OsStr| -> Option<PathBuf> {
        let s = v.to_string_lossy();
        let p = s.split(':').next().unwrap_or("").trim().to_string();
        (!p.is_empty() && Path::new(&p).is_absolute()).then(|| PathBuf::from(p))
    };
    if let Some(d) = runtime_directory.and_then(first) {
        return Some(d.join(SOCKET_NAME));
    }
    xdg_runtime_dir.and_then(first).map(|d| d.join(format!("ob-server-{port}")).join(SOCKET_NAME))
}

/// The setting `admin-socket` as given: None (not given: the default place), `off`, or a path.
pub fn resolve(setting: Option<&str>, port: u16) -> Option<PathBuf> {
    match setting {
        Some("off") => None,
        Some(p) => Some(PathBuf::from(p)),
        None => default_path(
            std::env::var_os("RUNTIME_DIRECTORY").as_deref(),
            std::env::var_os("XDG_RUNTIME_DIR").as_deref(),
            port,
        ),
    }
}

/// The peer as the kernel says it: its uid, and every group it is in (primary and supplementary).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peer {
    pub uid: u32,
    pub groups: Vec<u32>,
}

/// The role of a local peer, or None (closed before a byte is read). The server's own user and root are owner; a
/// member of `admin-group` moderate; of `admin-watch-group` watch.
pub fn role_for(peer: &Peer, server_uid: u32, group: Option<u32>, watch_group: Option<u32>) -> Option<Role> {
    if peer.uid == server_uid || peer.uid == 0 {
        return Some(Role::Owner);
    }
    let member = |g: Option<u32>| g.is_some_and(|g| peer.groups.contains(&g));
    if member(group) {
        return Some(Role::Moderate);
    }
    member(watch_group).then_some(Role::Watch)
}

/// Why an existing folder (made by somebody else: the operator, systemd) does not fit the groups in `cfg`, in words that
/// say what to set; None when it fits. The server changes only a folder it made itself. `mode` and `gid` are the
/// folder's. With `admin-group` the folder must belong to that group and let it in (the group's execute bit);
/// with `admin-watch-group` everybody must be let in (others' execute bit). Without a group nothing is needed.
pub fn fit_problem(cfg: &SocketConfig, dir: &Path, mode: u32, gid: u32) -> Option<String> {
    let (fmode, _, want_gid) = cfg.modes();
    let mut problems = Vec::new();
    let mut fix = Vec::new();
    let mut mode_bad = false;
    if let (Some(g), Some(group)) = (want_gid, &cfg.group) {
        if gid != g {
            problems.push(format!("its group is gid {gid}, not {} (gid {g})", group.name));
            fix.push(format!("chgrp {} {}", group.name, dir.display()));
        }
        if mode & 0o010 == 0 {
            problems.push(format!("its group may not enter it (mode {:o})", mode & 0o7777));
            mode_bad = true;
        }
    }
    if cfg.watch_group.is_some() && mode & 0o001 == 0 {
        problems.push(format!("other users may not enter it (mode {:o}), which admin-watch-group needs", mode & 0o7777));
        mode_bad = true;
    }
    if problems.is_empty() {
        return None;
    }
    if mode_bad {
        fix.push(format!("chmod {fmode:o} {}", dir.display()));
    }
    Some(format!(
        "its folder {} was there before the server and {}; the server changes only a folder it made itself. Set it \
         yourself ({}), or give admin-socket a folder that does not exist yet",
        dir.display(),
        problems.join(" and "),
        fix.join(" && ")
    ))
}

/// What is at the socket's path already (`lstat`): nothing, a socket (its owner), or something else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leftover {
    None,
    Socket { uid: u32 },
    Other,
}

/// What to do with a leftover: true to remove it (a dead socket of the server's own), or why the socket is not opened.
/// `answers`: whether a connection to it succeeded (a server is running there).
pub fn leftover_verdict(l: Leftover, server_uid: u32, answers: impl FnOnce() -> bool) -> Result<bool, String> {
    match l {
        Leftover::None => Ok(false),
        Leftover::Other => Err("something that is not a socket is in its place".into()),
        Leftover::Socket { uid } if uid != server_uid => {
            Err(format!("a socket of uid {uid} is in its place (not the server's user)"))
        }
        Leftover::Socket { .. } if answers() => Err("another server answers on it".into()),
        Leftover::Socket { .. } => Ok(true),
    }
}

#[cfg(unix)]
pub use self::unix::*;

#[cfg(unix)]
mod unix {
    use super::*;
    use std::ffi::{CStr, CString};
    use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};

    /// The server's own (effective) uid.
    pub fn server_uid() -> u32 {
        // SAFETY: geteuid has no preconditions and cannot fail.
        unsafe { libc::geteuid() }
    }

    /// A group by name or number, from the system's group database.
    pub fn lookup_group(name: &str) -> Result<Group, String> {
        if let Ok(gid) = name.parse::<u32>() {
            return Ok(Group { name: group_name(gid).unwrap_or_else(|| name.to_string()), gid });
        }
        let c = CString::new(name).map_err(|_| format!("group '{name}' is not a group name"))?;
        let mut buf = vec![0 as libc::c_char; 16 * 1024];
        // SAFETY: an all-zero group struct is a valid out-parameter.
        let mut gr: libc::group = unsafe { std::mem::zeroed() };
        let mut out: *mut libc::group = std::ptr::null_mut();
        // SAFETY: the pointers are valid for the call and the buffer's length is passed.
        let r = unsafe { libc::getgrnam_r(c.as_ptr(), &mut gr, buf.as_mut_ptr(), buf.len(), &mut out) };
        if r != 0 || out.is_null() {
            return Err(format!("there is no group '{name}' on this machine"));
        }
        Ok(Group { name: name.to_string(), gid: gr.gr_gid })
    }

    fn group_name(gid: u32) -> Option<String> {
        let mut buf = vec![0 as libc::c_char; 16 * 1024];
        // SAFETY: as in lookup_group.
        let mut gr: libc::group = unsafe { std::mem::zeroed() };
        let mut out: *mut libc::group = std::ptr::null_mut();
        // SAFETY: the pointers are valid for the call and the buffer's length is passed.
        let r = unsafe { libc::getgrgid_r(gid, &mut gr, buf.as_mut_ptr(), buf.len(), &mut out) };
        if r != 0 || out.is_null() || gr.gr_name.is_null() {
            return None;
        }
        // SAFETY: getgrgid_r filled gr_name with a NUL-terminated string inside buf.
        Some(unsafe { CStr::from_ptr(gr.gr_name) }.to_string_lossy().into_owned())
    }

    /// A user's name and primary group from the system's user database.
    pub fn user_of(uid: u32) -> Option<(String, u32)> {
        let mut buf = vec![0 as libc::c_char; 16 * 1024];
        // SAFETY: an all-zero passwd struct is a valid out-parameter.
        let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
        let mut out: *mut libc::passwd = std::ptr::null_mut();
        // SAFETY: the pointers are valid for the call and the buffer's length is passed.
        let r = unsafe { libc::getpwuid_r(uid, &mut pw, buf.as_mut_ptr(), buf.len(), &mut out) };
        if r != 0 || out.is_null() || pw.pw_name.is_null() {
            return None;
        }
        // SAFETY: getpwuid_r filled pw_name with a NUL-terminated string inside buf.
        let name = unsafe { CStr::from_ptr(pw.pw_name) }.to_string_lossy().into_owned();
        Some((name, pw.pw_gid))
    }

    /// Every group a user is in (the user database's view: primary and supplementary), with `gid` (the peer's own
    /// primary group as the kernel says it) always included.
    pub fn groups_of(uid: u32, gid: u32) -> Vec<u32> {
        let mut v = vec![gid];
        let Some((name, primary)) = user_of(uid) else { return v };
        let Ok(c) = CString::new(name) else { return v };
        let mut n: libc::c_int = 64;
        loop {
            let mut list = vec![0 as libc::gid_t; n as usize];
            let mut got = n;
            // SAFETY: list holds `got` entries; getgrouplist writes at most that many and sets `got`.
            #[cfg(target_vendor = "apple")]
            let r =
                unsafe { libc::getgrouplist(c.as_ptr(), primary as libc::c_int, list.as_mut_ptr().cast(), &mut got) };
            #[cfg(not(target_vendor = "apple"))]
            let r = unsafe { libc::getgrouplist(c.as_ptr(), primary, list.as_mut_ptr(), &mut got) };
            if r >= 0 {
                v.extend(list.iter().take(got.max(0) as usize).map(|g| *g as u32));
                break;
            }
            if got <= n || n >= 65_536 {
                break;
            }
            n = got;
        }
        v.sort_unstable();
        v.dedup();
        v
    }

    /// The audit log's name for a local operator: its user name (admin text, at most `USER_CHARS`), else `uid N`.
    pub fn user_words(uid: u32) -> String {
        let name = user_of(uid)
            .map(|(n, _)| ob_net_proto::admin::admin_text_clean(&n, ob_net_proto::admin::limits::USER_CHARS));
        name.filter(|n| !n.is_empty()).unwrap_or_else(|| format!("uid {uid}"))
    }

    /// An open admin socket.
    pub struct AdminSocket {
        pub listener: std::os::unix::net::UnixListener,
        pub cfg: SocketConfig,
        /// The socket file's (device, inode), so only this socket is removed at the end.
        id: (u64, u64),
    }

    impl AdminSocket {
        pub fn path(&self) -> &Path {
            &self.cfg.path
        }

        /// Removes the socket file at the stop, when it is still this one.
        pub fn remove(&self) {
            if let Ok(m) = std::fs::symlink_metadata(&self.cfg.path) {
                if m.file_type().is_socket() && (m.dev(), m.ino()) == self.id {
                    let _ = std::fs::remove_file(&self.cfg.path);
                }
            }
        }
    }

    fn facts(m: &std::fs::Metadata) -> FolderFacts {
        FolderFacts { symlink: m.file_type().is_symlink(), dir: m.is_dir(), uid: m.uid(), mode: m.mode() }
    }

    /// The start's check of a folder that already exists (`main`, before anything starts): Err with the words when the
    /// groups in `cfg` need a mode or group the folder does not have. A folder that is not there yet is fine (the
    /// server makes it).
    pub fn check_existing_folder(cfg: &SocketConfig) -> Result<(), String> {
        let dir = cfg.path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
        match std::fs::symlink_metadata(dir) {
            Ok(m) if m.is_dir() => fit_problem(cfg, dir, m.mode(), m.gid()).map_or(Ok(()), Err),
            _ => Ok(()),
        }
    }

    /// Makes the folder if missing, checks it, clears a dead socket of the server's own, binds and sets the modes.
    /// The error is the one log line the server says (the game server starts without the socket).
    pub fn open(cfg: &SocketConfig) -> Result<AdminSocket, String> {
        let path = &cfg.path;
        let place = |why: String| format!("admin: the admin socket {} is not opened: {why}", path.display());
        let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
        let me = server_uid();
        let (fmode, smode, gid) = cfg.modes();
        let mut made = false;
        match std::fs::symlink_metadata(dir) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                made = true;
                let mut b = std::fs::DirBuilder::new();
                std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
                b.create(dir).map_err(|e| place(format!("its folder {} cannot be made: {e}", dir.display())))?;
                if let Some(g) = gid {
                    std::os::unix::fs::chown(dir, None, Some(g))
                        .map_err(|e| place(format!("its folder cannot be given group {g}: {e}")))?;
                }
                std::fs::set_permissions(dir, std::fs::Permissions::from_mode(fmode))
                    .map_err(|e| place(format!("its folder's mode cannot be set: {e}")))?;
            }
            Err(e) => return Err(place(format!("its folder {} cannot be read: {e}", dir.display()))),
        }
        let m = std::fs::symlink_metadata(dir).map_err(|e| place(format!("its folder cannot be read: {e}")))?;
        if let Some(why) = folder_problem(&facts(&m), me) {
            return Err(place(format!("its folder {}: {why}", dir.display())));
        }
        // A folder that was there before the server started is never changed (its group, its mode): it is checked, and
        // the start says what to set when it does not fit. Only a folder this call made has been given its group and
        // mode above.
        if !made {
            if let Some(why) = fit_problem(cfg, dir, m.mode(), m.gid()) {
                return Err(place(why));
            }
        }
        let left = match std::fs::symlink_metadata(path) {
            Ok(m) if m.file_type().is_socket() => Leftover::Socket { uid: m.uid() },
            Ok(_) => Leftover::Other,
            Err(_) => Leftover::None,
        };
        let answers = || std::os::unix::net::UnixStream::connect(path).is_ok();
        if leftover_verdict(left, me, answers).map_err(place)? {
            std::fs::remove_file(path)
                .map_err(|e| place(format!("the dead socket in its place cannot be removed: {e}")))?;
            log::info!("admin: removed a dead admin socket at {}", path.display());
        }
        let listener =
            std::os::unix::net::UnixListener::bind(path).map_err(|e| place(format!("it cannot be bound: {e}")))?;
        let done = (|| -> std::io::Result<(u64, u64)> {
            if let Some(g) = gid {
                std::os::unix::fs::chown(path, None, Some(g))?;
            }
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(smode))?;
            listener.set_nonblocking(true)?;
            let m = std::fs::symlink_metadata(path)?;
            Ok((m.dev(), m.ino()))
        })();
        match done {
            Ok(id) => Ok(AdminSocket { listener, cfg: cfg.clone(), id }),
            Err(e) => {
                let _ = std::fs::remove_file(path);
                Err(place(format!("its mode cannot be set: {e}")))
            }
        }
    }
}

/// Windows: no admin socket yet (a named pipe comes later).
#[cfg(not(unix))]
pub fn open(cfg: &SocketConfig) -> Result<std::convert::Infallible, String> {
    Err(format!(
        "admin: the admin socket {} is not opened: this system has no local admin socket yet (a named pipe comes later)",
        cfg.path.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(uid: u32, groups: &[u32]) -> Peer {
        Peer { uid, groups: groups.to_vec() }
    }

    #[test]
    fn roles_come_from_the_peers_uid_and_groups() {
        // The server's user and root are owner.
        assert_eq!(role_for(&peer(1000, &[]), 1000, None, None), Some(Role::Owner));
        assert_eq!(role_for(&peer(0, &[]), 1000, None, None), Some(Role::Owner));
        // Another user: nobody's group is trusted unless named (the Docker lesson).
        assert_eq!(role_for(&peer(1001, &[100, 27]), 1000, None, None), None);
        assert_eq!(role_for(&peer(1001, &[100, 27]), 1000, Some(27), None), Some(Role::Moderate));
        assert_eq!(role_for(&peer(1001, &[100, 27]), 1000, Some(28), Some(100)), Some(Role::Watch));
        // In both: the higher role.
        assert_eq!(role_for(&peer(1001, &[27, 100]), 1000, Some(27), Some(100)), Some(Role::Moderate));
        assert_eq!(role_for(&peer(1001, &[5]), 1000, Some(27), Some(100)), None);
    }

    #[test]
    fn a_leftover_is_removed_only_when_dead_and_ours() {
        assert_eq!(leftover_verdict(Leftover::None, 1000, || unreachable!()), Ok(false));
        assert_eq!(leftover_verdict(Leftover::Socket { uid: 1000 }, 1000, || false), Ok(true));
        assert!(
            leftover_verdict(Leftover::Socket { uid: 1000 }, 1000, || true).unwrap_err().contains("another server")
        );
        // Another user's socket is never touched, nor asked.
        assert!(leftover_verdict(Leftover::Socket { uid: 7 }, 1000, || unreachable!()).unwrap_err().contains("uid 7"));
        assert!(leftover_verdict(Leftover::Other, 1000, || unreachable!()).is_err());
    }

    #[test]
    fn the_default_place_follows_systemd_then_the_users_runtime_folder() {
        let p = |r: Option<&str>, x: Option<&str>| default_path(r.map(OsStr::new), x.map(OsStr::new), 27020);
        assert_eq!(p(Some("/run/ob-server"), Some("/run/user/1000")), Some("/run/ob-server/admin.sock".into()));
        assert_eq!(p(Some("/run/a:/run/b"), None), Some("/run/a/admin.sock".into()));
        assert_eq!(p(None, Some("/run/user/1000")), Some("/run/user/1000/ob-server-27020/admin.sock".into()));
        assert_eq!(p(Some(""), Some("relative")), None);
        assert_eq!(p(None, None), None);
        assert_eq!(resolve(Some("off"), 1), None);
        assert_eq!(resolve(Some("/data/admin.sock"), 1), Some("/data/admin.sock".into()));
    }

    #[test]
    fn modes_follow_the_groups() {
        let mut c = SocketConfig::new("/run/x/admin.sock".into());
        assert_eq!(c.modes(), (0o700, 0o600, None));
        c.group = Some(Group { name: "obmods".into(), gid: 900 });
        assert_eq!(c.modes(), (0o750, 0o660, Some(900)));
        c.watch_group = Some(Group { name: "obwatch".into(), gid: 901 });
        assert_eq!(c.modes(), (0o711, 0o666, None));
        assert!(c.describe().iter().any(|l| l.contains("peer check alone decides")));
    }
}
