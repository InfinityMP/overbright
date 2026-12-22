//! Where a running server's admin socket is on this machine, when nobody named it: one rule for `ob-server admin` and
//! for Studio's *This machine*.

use std::path::{Path, PathBuf};

/// The port a server uses when none is given.
pub const DEFAULT_PORT: u16 = 27020;

/// The admin socket of the server on this machine: under your user (`$XDG_RUNTIME_DIR/ob-server-PORT/admin.sock`),
/// else the service's (`/run/ob-server/admin.sock`). `port`: only that server's; None: the default port's first, else
/// the one other server that runs under your user. The error says where it looked, or which servers there are.
pub fn socket(port: Option<u16>) -> Result<PathBuf, String> {
    let xdg = std::env::var_os("XDG_RUNTIME_DIR").filter(|v| !v.is_empty()).map(PathBuf::from);
    socket_in(xdg.as_deref(), Path::new(crate::ssh::DEFAULT_REMOTE_SOCKET), port)
}

/// Whether something is at the path. A folder that may not be looked into counts: the connection then says so.
fn there(p: &Path) -> bool {
    match std::fs::symlink_metadata(p) {
        Ok(_) => true,
        Err(e) => e.kind() == std::io::ErrorKind::PermissionDenied,
    }
}

fn socket_in(xdg: Option<&Path>, service: &Path, port: Option<u16>) -> Result<PathBuf, String> {
    let of = |d: &Path, p: u16| d.join(format!("ob-server-{p}")).join("admin.sock");
    if let Some(p) = xdg.map(|d| of(d, port.unwrap_or(DEFAULT_PORT))).filter(|p| there(p)) {
        return Ok(p);
    }
    if port.is_none()
        && let Some(d) = xdg
    {
        let mut ports: Vec<u16> = std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .filter_map(|e| e.file_name().to_str()?.strip_prefix("ob-server-")?.parse().ok())
            .filter(|p| there(&of(d, *p)))
            .collect();
        ports.sort_unstable();
        match ports.as_slice() {
            [] => {}
            [one] => return Ok(of(d, *one)),
            many => {
                let all: Vec<String> = many.iter().map(|p| of(d, *p).display().to_string()).collect();
                return Err(format!("More than one server is here; name the socket you mean: {}.", all.join(", ")));
            }
        }
    }
    if there(service) {
        return Ok(service.to_path_buf());
    }
    let mine = match (xdg, port) {
        (None, _) => "(XDG_RUNTIME_DIR is not set)".to_string(),
        (Some(d), Some(p)) => of(d, p).display().to_string(),
        (Some(d), None) => d.join("ob-server-*").join("admin.sock").display().to_string(),
    };
    Err(format!(
        "No server's admin socket is on this machine: looked for {mine} and {}. A server in a container or with an \
         admin-socket of its own has it elsewhere.",
        service.display()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_on_any_port_is_found_and_the_words_name_the_places() {
        let d = std::env::temp_dir().join(format!("ob-admin-find-{}", std::process::id()));
        let service = d.join("run").join("admin.sock");
        let put = |p: &Path| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, "").unwrap();
        };
        std::fs::create_dir_all(&d).unwrap();
        let e = socket_in(Some(&d), &service, None).unwrap_err();
        assert!(e.contains("ob-server-*") && e.contains("run/admin.sock"), "{e}");
        put(&service);
        assert_eq!(socket_in(Some(&d), &service, None), Ok(service.clone()));
        let at = |p: u16| d.join(format!("ob-server-{p}")).join("admin.sock");
        put(&at(27431));
        assert_eq!(socket_in(Some(&d), &service, None), Ok(at(27431)));
        assert_eq!(socket_in(Some(&d), &service, Some(27020)), Ok(service.clone()), "that port's, or the service's");
        put(&at(27500));
        let e = socket_in(Some(&d), &service, None).unwrap_err();
        assert!(e.contains("27431") && e.contains("27500"), "{e}");
        assert_eq!(socket_in(Some(&d), &service, Some(27500)), Ok(at(27500)));
        put(&at(27020));
        assert_eq!(socket_in(Some(&d), &service, None), Ok(at(27020)), "the default port's first");
        let _ = std::fs::remove_dir_all(&d);
    }
}
