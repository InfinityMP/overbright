//! The servers Studio's Live page knows: a name and a way in each, kept in `live-servers.toml` beside Studio's own
//! settings (never in a mod). Never a password, never a private key's bytes: an operator key is a file whose path is
//! kept; ssh signs in with the user's own agent and keys.
//!
//! ```toml
//! [[server]]
//! name = "Lakeside lobby"
//! way = "ssh"
//! target = "op@lakeside"
//! socket = ""            # the server's socket on that machine; empty: the service's default
//! ```
//!
//! `way` is `socket` (`socket`: the path; empty: this machine's default), `ssh` or `key` (`address`, `pin`, `file`).

use std::path::{Path, PathBuf};

use ob_admin::Way;

use super::words;

/// The file's name in Studio's settings folder.
pub const FILE: &str = "live-servers.toml";
/// The longest server name kept.
pub const NAME_MAX: usize = 40;

/// How a server is reached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum How {
    /// The server's admin socket on this machine; empty: the default one.
    Socket(String),
    /// Through `ssh -L`: `USER@HOST` and the server's socket there (empty: the service's default).
    Ssh { target: String, socket: String },
    /// With an operator key over the game's own port (`admin-remote` on the server): its address, the certificate's
    /// fingerprint it must show and the key file.
    Key { address: String, pin: String, file: String },
}

/// One saved server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub name: String,
    pub how: How,
}

impl Server {
    /// How it is reached, as the header says it.
    pub fn way_words(&self) -> String {
        match &self.how {
            How::Socket(_) => "this machine".into(),
            How::Ssh { target, .. } => format!("through ssh {target}"),
            How::Key { file, .. } => {
                let f = Path::new(file).file_name().map_or_else(|| file.clone(), |n| n.to_string_lossy().into_owned());
                format!("with key {f}")
            }
        }
    }

    /// The client's way in, or why this one cannot connect yet.
    pub fn way(&self) -> Result<Way, String> {
        match &self.how {
            How::Socket(p) => Ok(Way::Socket(if p.trim().is_empty() { default_socket() } else { PathBuf::from(p.trim()) })),
            How::Ssh { target, socket } => {
                let mut w = ob_admin::ssh::SshWay::new(target.trim());
                if !socket.trim().is_empty() {
                    w.remote_socket = socket.trim().to_string();
                }
                Ok(Way::Ssh(w))
            }
            How::Key { address, pin, file } => {
                let pin = ob_admin::client::parse_pin(pin).map_err(|e| e.to_string())?;
                Ok(Way::Remote(ob_admin::RemoteWay { addr: address.trim().to_string(), pin, key: PathBuf::from(file.trim()) }))
            }
        }
    }
}

/// This machine's own admin socket: the user's runtime folder when a server runs from it, else the service's.
pub fn default_socket() -> PathBuf {
    let mine = std::env::var_os("XDG_RUNTIME_DIR")
        .filter(|v| !v.is_empty())
        .map(|d| PathBuf::from(d).join("ob-server-27020").join("admin.sock"));
    match mine {
        Some(p) if p.exists() => p,
        _ => PathBuf::from(ob_admin::ssh::DEFAULT_REMOTE_SOCKET),
    }
}

/// Why a server of this name and way cannot be saved, or None.
pub fn problem(name: &str, how: &How, others: &[Server]) -> Option<String> {
    let n = name.trim();
    if n.is_empty() {
        return Some(words::t(words::LIVE_TYPE_A_NAME).into());
    }
    if others.iter().any(|s| s.name.eq_ignore_ascii_case(n)) {
        return Some(words::t(words::LIVE_NAME_TAKEN).into());
    }
    match how {
        How::Socket(p) if !p.trim().is_empty() && !Path::new(p.trim()).is_absolute() => {
            Some(words::t(words::LIVE_SOCKET_NOT_ABSOLUTE).into())
        }
        How::Ssh { target, socket } => {
            if target.trim().is_empty() {
                return Some(words::t(words::LIVE_TYPE_SSH).into());
            }
            if let Some(why) = ob_admin::ssh::dest_problem(target.trim()) {
                return Some(words::live_ssh_problem(target.trim(), why));
            }
            (!socket.trim().is_empty() && !socket.trim().starts_with('/')).then(|| words::t(words::LIVE_SOCKET_NOT_ABSOLUTE).into())
        }
        How::Key { address, pin, file } => {
            if address.trim().is_empty() {
                Some(words::t(words::LIVE_TYPE_ADDRESS).into())
            } else if let Err(e) = ob_admin::client::parse_pin(pin) {
                Some(e)
            } else if file.trim().is_empty() {
                Some(words::t(words::LIVE_TYPE_KEY_FILE).into())
            } else {
                None
            }
        }
        _ => None,
    }
}

/// The saved servers and where they are kept.
#[derive(Clone, Debug, Default)]
pub struct Store {
    file: Option<PathBuf>,
    pub servers: Vec<Server>,
}

impl Store {
    /// Studio's own file (`live-servers.toml` in the settings folder), read now.
    pub fn standard() -> Store {
        Store::open(ob_core::platform::dirs::config().join(FILE))
    }

    /// A file, read now (a file that is not there or does not read is an empty list).
    pub fn open(file: PathBuf) -> Store {
        let servers = std::fs::read_to_string(&file).map(|t| from_text(&t)).unwrap_or_default();
        Store { file: Some(file), servers }
    }

    /// A list that is kept nowhere (a picture, a test).
    pub fn in_memory(servers: Vec<Server>) -> Store {
        Store { file: None, servers }
    }

    /// Where the standard list is kept, for the dialog's line.
    pub fn standard_path_words() -> String {
        ob_core::platform::dirs::config().join(FILE).display().to_string()
    }

    pub fn file(&self) -> Option<&Path> {
        self.file.as_deref()
    }

    /// Adds a server and keeps the list. The error says why it was not added or not kept.
    pub fn add(&mut self, s: Server) -> Result<(), String> {
        if let Some(why) = problem(&s.name, &s.how, &self.servers) {
            return Err(why);
        }
        self.servers.push(Server { name: s.name.trim().to_string(), how: s.how });
        self.keep()
    }

    /// Takes a server off the list and keeps it.
    pub fn remove(&mut self, i: usize) -> Result<(), String> {
        if i < self.servers.len() {
            self.servers.remove(i);
        }
        self.keep()
    }

    fn keep(&self) -> Result<(), String> {
        let Some(f) = &self.file else { return Ok(()) };
        if let Some(d) = f.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        let tmp = f.with_extension("toml.tmp");
        std::fs::write(&tmp, to_text(&self.servers)).map_err(|e| format!("{}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, f).map_err(|e| format!("{}: {e}", f.display()))
    }
}

fn q(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

/// The list as the settings file's text.
pub fn to_text(servers: &[Server]) -> String {
    let mut out = String::new();
    for s in servers {
        out.push_str("[[server]]\n");
        out.push_str(&format!("name = {}\n", q(&s.name)));
        match &s.how {
            How::Socket(p) => out.push_str(&format!("way = \"socket\"\nsocket = {}\n", q(p))),
            How::Ssh { target, socket } => out.push_str(&format!("way = \"ssh\"\ntarget = {}\nsocket = {}\n", q(target), q(socket))),
            How::Key { address, pin, file } => {
                out.push_str(&format!("way = \"key\"\naddress = {}\npin = {}\nfile = {}\n", q(address), q(pin), q(file)))
            }
        }
        out.push('\n');
    }
    out
}

/// The servers a file's text lists (an entry that does not read is left out).
pub fn from_text(text: &str) -> Vec<Server> {
    let Ok(t) = text.parse::<toml::Table>() else { return vec![] };
    let Some(list) = t.get("server").and_then(toml::Value::as_array) else { return vec![] };
    let mut out = vec![];
    for v in list {
        let Some(e) = v.as_table() else { continue };
        let get = |k: &str| e.get(k).and_then(toml::Value::as_str).unwrap_or("").to_string();
        let name = get("name");
        if name.trim().is_empty() || name.chars().count() > NAME_MAX {
            continue;
        }
        let how = match get("way").as_str() {
            "socket" => How::Socket(get("socket")),
            "ssh" => How::Ssh { target: get("target"), socket: get("socket") },
            "key" => How::Key { address: get("address"), pin: get("pin"), file: get("file") },
            _ => continue,
        };
        if out.iter().any(|s: &Server| s.name.eq_ignore_ascii_case(&name)) {
            continue;
        }
        out.push(Server { name, how });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Server> {
        vec![
            Server { name: "Home".into(), how: How::Socket(String::new()) },
            Server { name: "Lakeside \"lobby\"".into(), how: How::Ssh { target: "op@lakeside".into(), socket: "/data/admin.sock".into() } },
            Server {
                name: "By key".into(),
                how: How::Key { address: "lobby.example:27020".into(), pin: "ab12-cd34".into(), file: "/home/x/.config/overbright/operator-keys/op.key".into() },
            },
        ]
    }

    #[test]
    fn the_list_reads_back_as_written() {
        let text = to_text(&all());
        assert_eq!(from_text(&text), all());
        assert!(!text.contains("PRIVATE"), "never a key's bytes");
    }

    #[test]
    fn a_broken_entry_is_left_out_and_the_rest_stays() {
        let t = "[[server]]\nname = \"A\"\nway = \"socket\"\nsocket = \"\"\n[[server]]\nname = \"\"\nway = \"ssh\"\n[[server]]\nname = \"B\"\nway = \"carrier pigeon\"\n[[server]]\nname = \"a\"\nway = \"socket\"\n";
        let v = from_text(t);
        assert_eq!(v.len(), 1, "{v:?}");
        assert_eq!(from_text("not toml ["), vec![]);
    }

    #[test]
    fn what_cannot_be_saved_says_why() {
        let none: &[Server] = &[];
        assert!(problem("", &How::Socket(String::new()), none).is_some());
        assert!(problem("x", &How::Socket("run/x.sock".into()), none).unwrap().contains("root"));
        assert!(problem("x", &How::Socket("/run/x.sock".into()), none).is_none());
        assert!(problem("x", &How::Ssh { target: String::new(), socket: String::new() }, none).is_some());
        assert!(problem("x", &How::Ssh { target: "-oProxyCommand=x".into(), socket: String::new() }, none).is_some());
        assert!(problem("x", &How::Ssh { target: "op@host".into(), socket: String::new() }, none).is_none());
        assert!(problem("home", &How::Socket(String::new()), &all()).unwrap().contains("already"));
        let key = |a: &str, p: &str, f: &str| How::Key { address: a.into(), pin: p.into(), file: f.into() };
        let pin = "00112233445566778899aabbccddeeff";
        assert!(problem("k", &key("", pin, "/k.key"), none).unwrap().contains("address"));
        assert!(problem("k", &key("x:1", "12", "/k.key"), none).unwrap().contains("fingerprint"));
        assert!(problem("k", &key("x:1", pin, ""), none).unwrap().contains("key"));
        assert!(problem("k", &key("x:1", "0011-2233-4455-6677-8899-aabb-ccdd-eeff", "/k.key"), none).is_none());
    }

    #[test]
    fn the_ways_in_become_the_clients_ways() {
        assert!(matches!(all()[0].way(), Ok(Way::Socket(_))));
        match all()[1].way() {
            Ok(Way::Ssh(w)) => assert_eq!((w.dest.as_str(), w.remote_socket.as_str()), ("op@lakeside", "/data/admin.sock")),
            other => panic!("{other:?}"),
        }
        // The key way: a pin that does not read is said; a good one makes the client's remote way.
        assert!(all()[2].way().is_err(), "the sample pin is not hex");
        let k = Server { name: "K".into(), how: How::Key { address: "lobby.example:27020".into(), pin: "0011-2233-4455-6677-8899-aabb-ccdd-eeff".into(), file: "/k.key".into() } };
        match k.way() {
            Ok(Way::Remote(r)) => assert_eq!((r.addr.as_str(), r.pin.len(), r.key.to_str()), ("lobby.example:27020", 16, Some("/k.key"))),
            other => panic!("{other:?}"),
        }
        assert_eq!(all()[1].way_words(), "through ssh op@lakeside");
    }

    #[test]
    fn the_file_is_written_whole_and_read_again() {
        let dir = std::env::temp_dir().join(format!("ob-live-servers-{}", std::process::id()));
        let file = dir.join("sub").join(FILE);
        let mut s = Store::open(file.clone());
        assert!(s.servers.is_empty());
        s.add(all().remove(0)).unwrap();
        s.add(all().remove(1)).unwrap();
        assert!(s.add(all().remove(0)).is_err(), "the same name twice");
        assert_eq!(Store::open(file.clone()).servers, all()[..2].to_vec());
        s.remove(0).unwrap();
        assert_eq!(Store::open(file.clone()).servers, all()[1..2].to_vec());
        assert!(!file.with_extension("toml.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
