//! Asking the home router to forward the host's UDP port (UPnP IGD and NAT-PMP).
//!
//! Only the hosting game calls this, and only with online play on and the port-mapping setting on
//! (`OVERBRIGHT_ONLINE_PORTMAP`, see `online_net.rs`). Nothing here runs otherwise. Every socket it opens (UDP to
//! the router, TCP to its description and control URLs) is counted by [`crate::network_attempts`].
//!
//! - NAT-PMP (RFC 6886): one UDP datagram to the default gateway, port 5351.
//! - UPnP IGD: an SSDP search (UDP 1900, multicast and straight to the gateway), the device description over HTTP,
//!   then SOAP calls `GetExternalIPAddress`, `AddPortMapping` and `DeletePortMapping` on the WAN connection service.
//!   The few XML bits it needs are read with plain string searches, so no XML crate is pulled in.
//!
//! [`PortMapping::open`] blocks until the first answer (bounded by the protocols' own timeouts, a few seconds), keeps
//! the lease alive from a thread of its own and removes the mapping when it is dropped. PCP and IPv6 pinholes are not
//! part of it (#616).

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Which protocol to try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    /// NAT-PMP first, then UPnP.
    Auto,
    Upnp,
    NatPmp,
}

impl Protocol {
    pub fn parse(s: &str) -> Option<Protocol> {
        match s.trim().to_ascii_lowercase().as_str() {
            "auto" | "on" | "1" | "yes" | "true" => Some(Protocol::Auto),
            "upnp" => Some(Protocol::Upnp),
            "natpmp" | "nat-pmp" => Some(Protocol::NatPmp),
            _ => None,
        }
    }
}

/// What the request asks for.
#[derive(Clone, Debug)]
pub struct PortMapOptions {
    /// The UDP port the game listens on (also asked for as the public port).
    pub port: u16,
    pub protocol: Protocol,
    /// The lease asked for, seconds; renewed at half of what the router grants.
    pub lease_secs: u32,
    /// The router's address (default: the machine's default gateway; tests set it).
    pub gateway: Option<Ipv4Addr>,
    /// Tests: where NAT-PMP requests go (default `gateway:5351`) and where SSDP searches go besides the multicast
    /// group (default `gateway:1900`).
    pub natpmp_target: Option<SocketAddr>,
    pub ssdp_target: Option<SocketAddr>,
    /// Tests: skip the multicast search (a unicast one to the gateway is always sent).
    pub no_multicast: bool,
    /// Treat a private address the router reports as a public one (the container test network has no public
    /// addresses; nothing else sets it).
    pub allow_private: bool,
    /// How long one network step waits.
    pub step_timeout: Duration,
}

impl PortMapOptions {
    pub fn new(port: u16, protocol: Protocol) -> PortMapOptions {
        PortMapOptions {
            port,
            protocol,
            lease_secs: 3600,
            gateway: None,
            natpmp_target: None,
            ssdp_target: None,
            no_multicast: false,
            allow_private: false,
            step_timeout: Duration::from_millis(1500),
        }
    }
}

/// The result of asking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortMapStatus {
    /// The router forwards `external` (its public address and port) to this game.
    Mapped { protocol: &'static str, external: SocketAddr },
    /// The router reports an address that is not public (a provider's shared address, 100.64.0.0/10, or a private
    /// one behind another router): a forwarded port cannot be reached from the internet.
    NotPublic { protocol: &'static str, address: Ipv4Addr, shared_provider: bool },
    /// Nothing opened; the text says why.
    Failed(String),
}

impl PortMapStatus {
    /// One line for the player.
    pub fn message(&self) -> String {
        match self {
            PortMapStatus::Mapped { protocol, external } => {
                format!("port opened automatically ({protocol}); others use {external}")
            }
            PortMapStatus::NotPublic { address, shared_provider: true, .. } => format!(
                "the router reports {address}, an address your provider shares among customers (carrier-grade NAT); \
                 forwarding a port cannot work, use a rendezvous"
            ),
            PortMapStatus::NotPublic { address, .. } => format!(
                "the router reports {address}, a private address: another router sits in front of it, so a forwarded port \
                 cannot be reached from the internet"
            ),
            PortMapStatus::Failed(why) => format!("port not opened automatically: {why}"),
        }
    }

    /// The public address the router reported, when it is a public one.
    pub fn public_address(&self) -> Option<IpAddr> {
        match self {
            PortMapStatus::Mapped { external, .. } => Some(external.ip()),
            _ => None,
        }
    }
}

/// True for 100.64.0.0/10 (carrier-grade NAT, RFC 6598).
pub fn is_shared_address(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 100 && (o[1] & 0xc0) == 64
}

fn is_public(ip: Ipv4Addr) -> bool {
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || is_shared_address(ip))
}

/// A live mapping: held while the game hosts, removed on drop.
pub struct PortMapping {
    status: Arc<Mutex<PortMapStatus>>,
    stop: Option<Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl PortMapping {
    /// Asks the router and waits for its first answer. Never fails: a refusal is a [`PortMapStatus::Failed`].
    pub fn open(opts: PortMapOptions) -> PortMapping {
        crate::note_attempt();
        let status = Arc::new(Mutex::new(PortMapStatus::Failed("not asked yet".into())));
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let (first_tx, first_rx) = mpsc::channel::<()>();
        let st = status.clone();
        let thread =
            std::thread::Builder::new().name("portmap".into()).spawn(move || run(opts, st, stop_rx, first_tx)).ok();
        if thread.is_some() {
            let _ = first_rx.recv_timeout(Duration::from_secs(30));
        }
        PortMapping { status, stop: Some(stop_tx), thread }
    }

    pub fn status(&self) -> PortMapStatus {
        self.status.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Removes the mapping now (also done on drop).
    pub fn close(&mut self) {
        if let Some(tx) = self.stop.take() {
            let _ = tx.send(());
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for PortMapping {
    fn drop(&mut self) {
        self.close();
    }
}

/// What is held at the router, to renew and remove.
enum Held {
    NatPmp { gateway: SocketAddr, port: u16, external_port: u16 },
    Upnp { control: Control, port: u16, external_port: u16 },
}

fn run(opts: PortMapOptions, status: Arc<Mutex<PortMapStatus>>, stop: mpsc::Receiver<()>, first: Sender<()>) {
    let set = |s: PortMapStatus| *status.lock().unwrap_or_else(|e| e.into_inner()) = s;
    let (mut held, st, lease) = match acquire(&opts) {
        Ok(v) => v,
        Err(why) => {
            set(PortMapStatus::Failed(why));
            let _ = first.send(());
            return;
        }
    };
    set(st);
    let _ = first.send(());
    // Keep it alive: renew at half the lease until told to stop, then remove it.
    let mut lease = lease.max(60);
    loop {
        match stop.recv_timeout(Duration::from_secs(u64::from(lease / 2))) {
            Err(RecvTimeoutError::Timeout) => match renew(&opts, &mut held) {
                Ok(l) => lease = l.max(60),
                Err(why) => {
                    log::warn!("port mapping: renewal failed: {why}");
                    set(PortMapStatus::Failed(format!("the router dropped the mapping: {why}")));
                    return;
                }
            },
            _ => break,
        }
    }
    release(&opts, &held);
}

/// Tries the protocols in order; returns the held mapping, the status and the granted lease.
fn acquire(opts: &PortMapOptions) -> Result<(Held, PortMapStatus, u32), String> {
    let gateway = opts.gateway.or_else(default_gateway);
    let mut why = Vec::new();
    if matches!(opts.protocol, Protocol::Auto | Protocol::NatPmp) {
        match gateway {
            None if opts.natpmp_target.is_none() => why.push("NAT-PMP: no default gateway found".to_string()),
            _ => {
                let target = opts.natpmp_target.unwrap_or_else(|| SocketAddr::new(gateway.unwrap().into(), 5351));
                match natpmp_map(opts, target) {
                    Ok((ext_ip, ext_port, lease)) => {
                        let held = Held::NatPmp { gateway: target, port: opts.port, external_port: ext_port };
                        return Ok((held, classify("NAT-PMP", ext_ip, ext_port, opts.allow_private), lease));
                    }
                    Err(e) => why.push(format!("NAT-PMP: {e}")),
                }
            }
        }
    }
    if matches!(opts.protocol, Protocol::Auto | Protocol::Upnp) {
        match upnp_map(opts, gateway) {
            Ok((control, ext_ip, ext_port, lease)) => {
                let held = Held::Upnp { control, port: opts.port, external_port: ext_port };
                return Ok((held, classify("UPnP", ext_ip, ext_port, opts.allow_private), lease));
            }
            Err(e) => why.push(format!("UPnP: {e}")),
        }
    }
    Err(format!("the router did not answer (or refused): {}", why.join("; ")))
}

fn classify(protocol: &'static str, ip: Ipv4Addr, port: u16, allow_private: bool) -> PortMapStatus {
    if is_public(ip) || (allow_private && ip.is_private()) {
        PortMapStatus::Mapped { protocol, external: SocketAddr::new(ip.into(), port) }
    } else {
        PortMapStatus::NotPublic { protocol, address: ip, shared_provider: is_shared_address(ip) }
    }
}

fn renew(opts: &PortMapOptions, held: &mut Held) -> Result<u32, String> {
    match held {
        Held::NatPmp { gateway, port, external_port } => {
            let (_, p, lease) = natpmp_request(opts, *gateway, *port, *external_port, opts.lease_secs)?;
            *external_port = p;
            Ok(lease)
        }
        Held::Upnp { control, port, external_port } => {
            let lease = upnp_add(opts, control, *port, *external_port)?;
            Ok(lease)
        }
    }
}

fn release(opts: &PortMapOptions, held: &Held) {
    match held {
        Held::NatPmp { gateway, port, .. } => {
            let _ = natpmp_request(opts, *gateway, *port, 0, 0);
        }
        Held::Upnp { control, external_port, .. } => {
            let body = format!(
                "<u:DeletePortMapping xmlns:u=\"{}\"><NewRemoteHost></NewRemoteHost><NewExternalPort>{}</NewExternalPort>\
                 <NewProtocol>UDP</NewProtocol></u:DeletePortMapping>",
                control.service, external_port
            );
            let _ = soap(opts, control, "DeletePortMapping", &body);
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// NAT-PMP

fn udp_socket() -> Result<UdpSocket, String> {
    crate::note_attempt();
    UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("no socket: {e}"))
}

/// Sends `req` and waits for a datagram of at least `min` bytes from `target`, retrying with doubling waits.
fn natpmp_exchange(opts: &PortMapOptions, target: SocketAddr, req: &[u8], min: usize) -> Result<Vec<u8>, String> {
    let s = udp_socket()?;
    let mut wait = (opts.step_timeout / 6).max(Duration::from_millis(50));
    for _ in 0..3 {
        s.send_to(req, target).map_err(|e| e.to_string())?;
        let _ = s.set_read_timeout(Some(wait));
        let mut buf = [0u8; 64];
        let end = std::time::Instant::now() + wait;
        while std::time::Instant::now() < end {
            match s.recv_from(&mut buf) {
                Ok((n, from)) if from.ip() == target.ip() && n >= min => return Ok(buf[..n].to_vec()),
                Ok(_) => {}
                Err(_) => break,
            }
        }
        wait *= 2;
    }
    Err("no answer".into())
}

/// A mapping request for `port` (external `ext`, 0 = the router chooses); lifetime 0 removes it. Returns the router's
/// public address (when asked for one), the mapped external port and the lease.
fn natpmp_request(
    opts: &PortMapOptions,
    target: SocketAddr,
    port: u16,
    ext: u16,
    lifetime: u32,
) -> Result<(Option<Ipv4Addr>, u16, u32), String> {
    let mut req = vec![0u8, 1, 0, 0];
    req.extend(port.to_be_bytes());
    req.extend(ext.to_be_bytes());
    req.extend(lifetime.to_be_bytes());
    let r = natpmp_exchange(opts, target, &req, 16)?;
    if r[0] != 0 || r[1] != 129 {
        return Err("not a NAT-PMP answer".into());
    }
    let code = u16::from_be_bytes([r[2], r[3]]);
    if code != 0 {
        return Err(natpmp_error(code));
    }
    Ok((None, u16::from_be_bytes([r[10], r[11]]), u32::from_be_bytes([r[12], r[13], r[14], r[15]])))
}

fn natpmp_error(code: u16) -> String {
    match code {
        1 => "unsupported version".into(),
        2 => "the router has port mapping switched off".into(),
        3 => "the router has no network".into(),
        4 => "the router is out of resources".into(),
        5 => "the router does not support UDP mapping".into(),
        c => format!("result code {c}"),
    }
}

fn natpmp_map(opts: &PortMapOptions, target: SocketAddr) -> Result<(Ipv4Addr, u16, u32), String> {
    let r = natpmp_exchange(opts, target, &[0, 0], 12)?;
    if r[0] != 0 || r[1] != 128 {
        return Err("not a NAT-PMP answer".into());
    }
    let code = u16::from_be_bytes([r[2], r[3]]);
    if code != 0 {
        return Err(natpmp_error(code));
    }
    let ip = Ipv4Addr::new(r[8], r[9], r[10], r[11]);
    let (_, ext, lease) = natpmp_request(opts, target, opts.port, opts.port, opts.lease_secs)?;
    Ok((ip, ext, lease))
}

// ---------------------------------------------------------------------------------------------------------------
// UPnP IGD

#[derive(Clone, Debug)]
pub(crate) struct Control {
    host: SocketAddr,
    path: String,
    service: String,
    /// This machine's address as the router sees it.
    local: Ipv4Addr,
}

fn upnp_map(opts: &PortMapOptions, gateway: Option<Ipv4Addr>) -> Result<(Control, Ipv4Addr, u16, u32), String> {
    let location = ssdp_search(opts, gateway)?;
    let mut control = describe(opts, &location)?;
    let ip = upnp_external_ip(opts, &control)?;
    let mut port = opts.port;
    let mut last = String::new();
    for _ in 0..4 {
        match upnp_add(opts, &mut control, port, port) {
            Ok(lease) => return Ok((control, ip, port, lease)),
            Err(e) if e.contains("718") => {
                last = e;
                port = port.wrapping_add(1).max(1024);
            }
            Err(e) => return Err(e),
        }
    }
    Err(last)
}

fn ssdp_search(opts: &PortMapOptions, gateway: Option<Ipv4Addr>) -> Result<String, String> {
    let s = udp_socket()?;
    let mut targets: Vec<SocketAddr> = Vec::new();
    if !opts.no_multicast {
        targets.push(SocketAddr::new(Ipv4Addr::new(239, 255, 255, 250).into(), 1900));
    }
    if let Some(t) = opts.ssdp_target {
        targets.push(t);
    } else if let Some(g) = gateway {
        targets.push(SocketAddr::new(g.into(), 1900));
    }
    let sts = [
        "urn:schemas-upnp-org:device:InternetGatewayDevice:1",
        "urn:schemas-upnp-org:device:InternetGatewayDevice:2",
        "urn:schemas-upnp-org:service:WANIPConnection:1",
    ];
    let mut wait = (opts.step_timeout / 2).max(Duration::from_millis(100));
    for _ in 0..2 {
        for t in &targets {
            for st in sts {
                let msg = format!(
                    "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: {st}\r\n\r\n"
                );
                let _ = s.send_to(msg.as_bytes(), t);
            }
        }
        let _ = s.set_read_timeout(Some(wait));
        let end = std::time::Instant::now() + wait;
        let mut buf = [0u8; 2048];
        while std::time::Instant::now() < end {
            match s.recv_from(&mut buf) {
                Ok((n, _)) => {
                    let text = String::from_utf8_lossy(&buf[..n]);
                    if let Some(loc) = header(&text, "location") {
                        return Ok(loc);
                    }
                }
                Err(_) => break,
            }
        }
        wait *= 2;
    }
    Err("no router answered the search".into())
}

fn header(text: &str, name: &str) -> Option<String> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case(name).then(|| v.trim().to_string())
    })
}

/// `http://host:port/path` into an address and a path.
fn split_url(url: &str) -> Result<(SocketAddr, String), String> {
    let rest = url.strip_prefix("http://").ok_or("not an http address")?;
    let (hostport, path) = match rest.find('/') {
        Some(i) => (&rest[..i], rest[i..].to_string()),
        None => (rest, "/".to_string()),
    };
    let hp = if hostport.contains(':') { hostport.to_string() } else { format!("{hostport}:80") };
    let addr = hp.to_socket_addrs().map_err(|e| e.to_string())?.find(|a| a.is_ipv4()).ok_or("no address")?;
    Ok((addr, path))
}

fn http(
    opts: &PortMapOptions,
    host: SocketAddr,
    method: &str,
    path: &str,
    extra: &str,
    body: &str,
) -> Result<(u16, String), String> {
    crate::note_attempt();
    let mut s = TcpStream::connect_timeout(&host, opts.step_timeout).map_err(|e| format!("{host}: {e}"))?;
    let _ = s.set_read_timeout(Some(opts.step_timeout * 2));
    let _ = s.set_write_timeout(Some(opts.step_timeout));
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nUser-Agent: overbright\r\n{extra}Content-Length: {}\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    let _ = s.take(256 * 1024).read_to_end(&mut out);
    let text = String::from_utf8_lossy(&out).to_string();
    let status = text.split_whitespace().nth(1).and_then(|c| c.parse::<u16>().ok()).ok_or("no HTTP answer")?;
    let body = text.split_once("\r\n\r\n").map_or(String::new(), |(_, b)| b.to_string());
    Ok((status, body))
}

/// The text between `<name>` and `</name>` (first one).
fn tag<'a>(s: &'a str, name: &str) -> Option<&'a str> {
    let open = format!("<{name}>");
    let i = s.find(&open)? + open.len();
    let j = s[i..].find(&format!("</{name}>"))?;
    Some(s[i..i + j].trim())
}

fn describe(opts: &PortMapOptions, location: &str) -> Result<Control, String> {
    let (host, path) = split_url(location)?;
    let (code, body) = http(opts, host, "GET", &path, "", "")?;
    if code != 200 {
        return Err(format!("the router's description answered HTTP {code}"));
    }
    let base = tag(&body, "URLBase").map(str::to_string);
    for chunk in body.split("<service>").skip(1) {
        let ty = tag(chunk, "serviceType").unwrap_or("");
        if ty.contains(":WANIPConnection:") || ty.contains(":WANPPPConnection:") {
            let ctl = tag(chunk, "controlURL").ok_or("a WAN service without a control address")?;
            let (h, p) = if ctl.starts_with("http://") {
                split_url(ctl)?
            } else if let Some(b) = base.as_deref().filter(|b| b.starts_with("http://")) {
                let (h, _) = split_url(b)?;
                (h, if ctl.starts_with('/') { ctl.to_string() } else { format!("/{ctl}") })
            } else {
                (host, if ctl.starts_with('/') { ctl.to_string() } else { format!("/{ctl}") })
            };
            // This machine's address toward the router.
            crate::note_attempt();
            let probe = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
            probe.connect(h).map_err(|e| e.to_string())?;
            let local = match probe.local_addr().map_err(|e| e.to_string())?.ip() {
                IpAddr::V4(v) => v,
                _ => return Err("no IPv4 address toward the router".into()),
            };
            return Ok(Control { host: h, path: p, service: ty.to_string(), local });
        }
    }
    Err("the router's description has no WAN connection service".into())
}

fn soap(opts: &PortMapOptions, c: &Control, action: &str, inner: &str) -> Result<String, String> {
    let env = format!(
        "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
         s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body>{inner}</s:Body></s:Envelope>"
    );
    let hdr = format!("Content-Type: text/xml; charset=\"utf-8\"\r\nSOAPAction: \"{}#{action}\"\r\n", c.service);
    let (code, body) = http(opts, c.host, "POST", &c.path, &hdr, &env)?;
    if code == 200 {
        return Ok(body);
    }
    let err = tag(&body, "errorCode").unwrap_or("?");
    let desc = tag(&body, "errorDescription").unwrap_or("");
    Err(format!("{action} refused (HTTP {code}, UPnP error {err} {desc})").trim().to_string())
}

fn upnp_external_ip(opts: &PortMapOptions, c: &Control) -> Result<Ipv4Addr, String> {
    let body = soap(
        opts,
        c,
        "GetExternalIPAddress",
        &format!("<u:GetExternalIPAddress xmlns:u=\"{}\"></u:GetExternalIPAddress>", c.service),
    )?;
    tag(&body, "NewExternalIPAddress")
        .and_then(|s| s.parse::<Ipv4Addr>().ok())
        .ok_or_else(|| "the router reports no external address (not connected?)".to_string())
}

/// AddPortMapping; returns the lease. A router that only takes permanent mappings (error 725) gets lease 0.
fn upnp_add(opts: &PortMapOptions, c: &Control, port: u16, ext: u16) -> Result<u32, String> {
    let mut lease = opts.lease_secs;
    for _ in 0..2 {
        let inner = format!(
            "<u:AddPortMapping xmlns:u=\"{}\"><NewRemoteHost></NewRemoteHost><NewExternalPort>{ext}</NewExternalPort>\
             <NewProtocol>UDP</NewProtocol><NewInternalPort>{port}</NewInternalPort>\
             <NewInternalClient>{}</NewInternalClient><NewEnabled>1</NewEnabled>\
             <NewPortMappingDescription>Overbright</NewPortMappingDescription>\
             <NewLeaseDuration>{lease}</NewLeaseDuration></u:AddPortMapping>",
            c.service, c.local
        );
        match soap(opts, c, "AddPortMapping", &inner) {
            Ok(_) => return Ok(if lease == 0 { 3600 } else { lease }),
            Err(e) if e.contains("725") && lease != 0 => lease = 0,
            Err(e) => return Err(e),
        }
    }
    Err("AddPortMapping refused".into())
}

// ---------------------------------------------------------------------------------------------------------------

/// The default gateway (Linux: the routing table; elsewhere `None`, UPnP still finds the router by search).
pub fn default_gateway() -> Option<Ipv4Addr> {
    let t = std::fs::read_to_string("/proc/net/route").ok()?;
    t.lines().skip(1).find_map(|l| {
        let f: Vec<&str> = l.split_whitespace().collect();
        let (dest, gw, flags) = (f.get(1)?, f.get(2)?, u32::from_str_radix(f.get(3)?, 16).ok()?);
        (*dest == "00000000" && flags & 2 != 0)
            .then(|| u32::from_str_radix(gw, 16).ok().map(|v| Ipv4Addr::from(v.swap_bytes())))
            .flatten()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn quick(port: u16, p: Protocol) -> PortMapOptions {
        let mut o = PortMapOptions::new(port, p);
        o.step_timeout = Duration::from_millis(600);
        o.no_multicast = true;
        o.gateway = Some(Ipv4Addr::LOCALHOST);
        o
    }

    /// A NAT-PMP router on loopback: answers the address and mapping requests, counts mappings held.
    fn fake_natpmp(ext_ip: [u8; 4]) -> (SocketAddr, Arc<Mutex<Vec<(u16, u32)>>>) {
        let s = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = s.local_addr().unwrap();
        let log = Arc::new(Mutex::new(Vec::new()));
        let l = log.clone();
        std::thread::spawn(move || {
            let mut b = [0u8; 64];
            while let Ok((n, from)) = s.recv_from(&mut b) {
                if n == 2 && b[1] == 0 {
                    let mut r = vec![0, 128, 0, 0, 0, 0, 0, 1];
                    r.extend(ext_ip);
                    let _ = s.send_to(&r, from);
                } else if n == 12 && b[1] == 1 {
                    let int = u16::from_be_bytes([b[4], b[5]]);
                    let life = u32::from_be_bytes([b[8], b[9], b[10], b[11]]);
                    let mut l = l.lock().unwrap();
                    l.retain(|(p, _)| *p != int);
                    if life > 0 {
                        l.push((int, life));
                    }
                    let mut r = vec![0, 129, 0, 0, 0, 0, 0, 1];
                    r.extend(int.to_be_bytes());
                    r.extend(int.to_be_bytes());
                    r.extend(life.to_be_bytes());
                    let _ = s.send_to(&r, from);
                }
            }
        });
        (addr, log)
    }

    #[test]
    fn natpmp_maps_and_removes() {
        let (addr, log) = fake_natpmp([203, 0, 113, 7]);
        let mut o = quick(27020, Protocol::NatPmp);
        o.natpmp_target = Some(addr);
        let before = crate::network_attempts_here();
        let m = PortMapping::open(o);
        assert!(crate::network_attempts_here() > before, "the mapping is counted on the thread that opened it");
        // 203.0.113.0/24 is documentation space, not private: reported as public.
        assert_eq!(
            m.status(),
            PortMapStatus::Mapped { protocol: "NAT-PMP", external: "203.0.113.7:27020".parse().unwrap() }
        );
        assert_eq!(log.lock().unwrap().len(), 1);
        drop(m);
        assert!(log.lock().unwrap().is_empty(), "the mapping is removed on drop");
    }

    #[test]
    fn a_shared_provider_address_says_forwarding_cannot_work() {
        let (addr, _) = fake_natpmp([100, 72, 1, 9]);
        let mut o = quick(27020, Protocol::NatPmp);
        o.natpmp_target = Some(addr);
        let m = PortMapping::open(o);
        let st = m.status();
        assert!(matches!(st, PortMapStatus::NotPublic { shared_provider: true, .. }), "{st:?}");
        assert!(st.message().contains("carrier-grade"));
        assert!(st.public_address().is_none());
        assert!(
            is_shared_address("100.64.0.1".parse().unwrap()) && is_shared_address("100.127.255.254".parse().unwrap())
        );
        assert!(
            !is_shared_address("100.63.255.255".parse().unwrap()) && !is_shared_address("100.128.0.0".parse().unwrap())
        );
    }

    #[test]
    fn a_silent_router_fails_with_a_reason() {
        let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
        let mut o = quick(27020, Protocol::NatPmp);
        o.natpmp_target = Some(silent.local_addr().unwrap());
        let m = PortMapping::open(o);
        match m.status() {
            PortMapStatus::Failed(w) => assert!(w.contains("NAT-PMP") && w.contains("no answer"), "{w}"),
            s => panic!("{s:?}"),
        }
    }

    /// An IGD on loopback: SSDP over UDP pointing to its description over TCP, SOAP actions kept in a list.
    fn fake_igd(only_permanent: bool) -> (SocketAddr, Arc<Mutex<Vec<String>>>) {
        let tcp = TcpListener::bind("127.0.0.1:0").unwrap();
        let http_addr = tcp.local_addr().unwrap();
        let udp = UdpSocket::bind("127.0.0.1:0").unwrap();
        let ssdp = udp.local_addr().unwrap();
        let mapped = Arc::new(Mutex::new(Vec::<String>::new()));
        std::thread::spawn(move || {
            let mut b = [0u8; 1024];
            while let Ok((_, from)) = udp.recv_from(&mut b) {
                let r = format!("HTTP/1.1 200 OK\r\nLOCATION: http://{http_addr}/rootDesc.xml\r\nST: x\r\n\r\n");
                let _ = udp.send_to(r.as_bytes(), from);
            }
        });
        let m = mapped.clone();
        let calls = Arc::new(AtomicU32::new(0));
        std::thread::spawn(move || {
            for conn in tcp.incoming() {
                let Ok(mut c) = conn else { break };
                let mut data = Vec::new();
                let mut buf = [0u8; 4096];
                loop {
                    let n = c.read(&mut buf).unwrap_or(0);
                    data.extend_from_slice(&buf[..n]);
                    let t = String::from_utf8_lossy(&data).to_string();
                    if n == 0 {
                        break;
                    }
                    if let Some((h, body)) = t.split_once("\r\n\r\n") {
                        let want = h
                            .lines()
                            .find_map(|l| {
                                l.to_ascii_lowercase()
                                    .strip_prefix("content-length:")
                                    .and_then(|v| v.trim().parse::<usize>().ok())
                            })
                            .unwrap_or(0);
                        if body.len() >= want {
                            break;
                        }
                    }
                }
                let t = String::from_utf8_lossy(&data).to_string();
                let reply = if t.starts_with("GET /rootDesc.xml") {
                    let x = "<root><URLBase>http://127.0.0.1/</URLBase><device><serviceList><service>\
                        <serviceType>urn:schemas-upnp-org:service:WANIPConnection:1</serviceType>\
                        <controlURL>/ctl/IPConn</controlURL></service></serviceList></device></root>"
                        .replace("http://127.0.0.1/", &format!("http://{http_addr}/"));
                    format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{x}", x.len())
                } else if t.contains("#GetExternalIPAddress") {
                    let x = "<s:Envelope><s:Body><u:R><NewExternalIPAddress>198.51.100.4</NewExternalIPAddress></u:R></s:Body></s:Envelope>";
                    format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{x}", x.len())
                } else if t.contains("#AddPortMapping") {
                    let permanent = t.contains("<NewLeaseDuration>0<");
                    calls.fetch_add(1, Ordering::Relaxed);
                    if only_permanent && !permanent {
                        let x = "<e><errorCode>725</errorCode><errorDescription>OnlyPermanentLeasesSupported</errorDescription></e>";
                        format!("HTTP/1.1 500 Internal Server Error\r\nContent-Length: {}\r\n\r\n{x}", x.len())
                    } else {
                        let port = tag(&t, "NewExternalPort").unwrap_or("").to_string();
                        assert_eq!(tag(&t, "NewProtocol"), Some("UDP"));
                        m.lock().unwrap().push(port);
                        "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_string()
                    }
                } else if t.contains("#DeletePortMapping") {
                    let port = tag(&t, "NewExternalPort").unwrap_or("").to_string();
                    m.lock().unwrap().retain(|p| *p != port);
                    "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n".to_string()
                } else {
                    "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n".to_string()
                };
                let _ = c.write_all(reply.as_bytes());
            }
        });
        (ssdp, mapped)
    }

    #[test]
    fn upnp_finds_the_router_maps_and_removes() {
        let (ssdp, mapped) = fake_igd(false);
        let mut o = quick(27020, Protocol::Upnp);
        o.ssdp_target = Some(ssdp);
        let m = PortMapping::open(o);
        assert_eq!(
            m.status(),
            PortMapStatus::Mapped { protocol: "UPnP", external: "198.51.100.4:27020".parse().unwrap() }
        );
        assert_eq!(*mapped.lock().unwrap(), vec!["27020".to_string()]);
        drop(m);
        assert!(mapped.lock().unwrap().is_empty(), "the mapping is removed on drop");
    }

    #[test]
    fn upnp_falls_back_to_a_permanent_lease_when_the_router_wants_one() {
        let (ssdp, mapped) = fake_igd(true);
        let mut o = quick(27021, Protocol::Auto);
        o.ssdp_target = Some(ssdp);
        // NAT-PMP aimed at a silent port first (auto tries it), then UPnP.
        let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
        o.natpmp_target = Some(silent.local_addr().unwrap());
        o.step_timeout = Duration::from_millis(300);
        let m = PortMapping::open(o);
        assert!(matches!(m.status(), PortMapStatus::Mapped { protocol: "UPnP", .. }), "{:?}", m.status());
        assert_eq!(*mapped.lock().unwrap(), vec!["27021".to_string()]);
    }

    #[test]
    fn protocol_names() {
        assert_eq!(Protocol::parse("upnp"), Some(Protocol::Upnp));
        assert_eq!(Protocol::parse("NAT-PMP"), Some(Protocol::NatPmp));
        assert_eq!(Protocol::parse("on"), Some(Protocol::Auto));
        assert_eq!(Protocol::parse("off"), None);
    }

    #[test]
    fn xml_pieces() {
        assert_eq!(tag("<a><b> x </b></a>", "b"), Some("x"));
        assert_eq!(
            header("HTTP/1.1 200\r\nLocation: http://1.2.3.4/d\r\n", "LOCATION").as_deref(),
            Some("http://1.2.3.4/d")
        );
        let (a, p) = split_url("http://192.168.1.1:5000/rootDesc.xml").unwrap();
        assert_eq!((a.to_string(), p.as_str()), ("192.168.1.1:5000".to_string(), "/rootDesc.xml"));
    }
}
