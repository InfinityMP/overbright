//! The socket folder's check, the rule of SSH's StrictModes (docs/developing/admin-protocol.md "The local socket").
//! The server checks its own folder before it binds ([`folder_problem`] with its own uid); a client checks the folder
//! of the socket it is about to talk to ([`client_problem`]), so a socket somebody else planted in a folder they can
//! write is never trusted (threat T5 of the design). Pure functions of what `lstat` says, tested with fixed facts.

/// What `lstat` says of a socket's folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FolderFacts {
    pub symlink: bool,
    pub dir: bool,
    pub uid: u32,
    /// The mode bits (`st_mode`; only the permission bits are looked at).
    pub mode: u32,
}

/// Why the folder is not safe for a socket of `owner`'s, or None: a real folder (not a symbolic link) of `owner` that
/// neither group nor others may write.
pub fn folder_problem(f: &FolderFacts, owner: u32) -> Option<String> {
    if f.symlink {
        return Some("it is a symbolic link".into());
    }
    if !f.dir {
        return Some("it is not a folder".into());
    }
    if f.uid != owner {
        return Some(format!("it belongs to uid {}, not to the server's user (uid {owner})", f.uid));
    }
    if f.mode & 0o022 != 0 {
        return Some(format!("group or others may write it (mode {:o})", f.mode & 0o7777));
    }
    None
}

/// What `lstat` says of the socket file itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SocketFacts {
    pub socket: bool,
    pub uid: u32,
}

/// Why a client should not talk to this socket, or None. The socket must be a socket; its folder must be a real folder
/// that neither group nor others may write, owned by the socket's owner (the server's user) or by root (`/run`'s
/// folders, a container's mount). `me` is the client's own uid: a socket of the client's own user in its own folder is
/// always fine (the ssh tunnel's local end, a server the operator runs as itself).
pub fn client_problem(folder: &FolderFacts, sock: &SocketFacts, me: u32) -> Option<String> {
    if !sock.socket {
        return Some("it is not a socket".into());
    }
    if sock.uid != me && sock.uid != 0 && folder.uid != sock.uid && folder.uid != 0 {
        return Some(format!(
            "its folder belongs to uid {}, but the socket to uid {}: somebody else may have put it there",
            folder.uid, sock.uid
        ));
    }
    let owner = if folder.uid == 0 { 0 } else { sock.uid };
    let owner = if folder.uid == me { me } else { owner };
    folder_problem(folder, owner)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_must_be_a_real_folder_of_its_owner_closed_to_writes() {
        let ok = FolderFacts { symlink: false, dir: true, uid: 1000, mode: 0o40700 };
        assert_eq!(folder_problem(&ok, 1000), None);
        assert_eq!(folder_problem(&FolderFacts { mode: 0o40750, ..ok }, 1000), None);
        assert_eq!(folder_problem(&FolderFacts { mode: 0o40711, ..ok }, 1000), None);
        let wrong_owner = folder_problem(&FolderFacts { uid: 1001, ..ok }, 1000).unwrap();
        assert!(wrong_owner.contains("1001"), "{wrong_owner}");
        assert!(
            folder_problem(&FolderFacts { symlink: true, dir: false, ..ok }, 1000).unwrap().contains("symbolic link")
        );
        assert!(folder_problem(&FolderFacts { dir: false, ..ok }, 1000).unwrap().contains("not a folder"));
        assert!(folder_problem(&FolderFacts { mode: 0o40770, ..ok }, 1000).unwrap().contains("770"));
        assert!(folder_problem(&FolderFacts { mode: 0o41777, ..ok }, 1000).unwrap().contains("may write"));
    }

    #[test]
    fn a_client_trusts_the_servers_folder_root_folders_and_its_own_only() {
        let server = 990;
        let me = 1000;
        let sock = SocketFacts { socket: true, uid: server };
        let folder = |uid, mode| FolderFacts { symlink: false, dir: true, uid, mode };
        // The service's /run/ob-server (the server's, 0750 with the admin group) and a root-owned folder.
        assert_eq!(client_problem(&folder(server, 0o40750), &sock, me), None);
        assert_eq!(client_problem(&folder(0, 0o40755), &sock, me), None);
        // The operator's own server, or the ssh tunnel's local end: the client's own folder and socket.
        assert_eq!(client_problem(&folder(me, 0o40700), &SocketFacts { socket: true, uid: me }, me), None);
        // A socket somebody planted: another user's folder holding the server's socket, a folder open to writes,
        // a symlinked folder, a file that is not a socket.
        assert!(client_problem(&folder(1234, 0o40700), &sock, me).unwrap().contains("somebody else"));
        assert!(client_problem(&folder(server, 0o40777), &sock, me).unwrap().contains("may write"));
        assert!(client_problem(&folder(0, 0o41777), &sock, me).unwrap().contains("may write"));
        let link = FolderFacts { symlink: true, dir: false, uid: server, mode: 0o120777 };
        assert!(client_problem(&link, &sock, me).unwrap().contains("symbolic link"));
        assert!(
            client_problem(&folder(server, 0o40700), &SocketFacts { socket: false, uid: server }, me)
                .unwrap()
                .contains("not a socket")
        );
    }
}
