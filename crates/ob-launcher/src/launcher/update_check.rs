//! Checking for a newer release (docs/launcher.md "Updates"). Everything that asks where releases are published,
//! compares versions or tells the player about a newer one belongs in this module and nowhere else in the launcher.
//!
//! What is sent, and only when the player allowed it (`Prefs::updates`, asked once): one HTTPS GET of the public
//! release list of the project's GitHub repository, with the User-Agent `overbright-launcher/<version>`. No cookies, no
//! account, no identifier, no body. A download (the player pressed "Download and install") is a GET of the release's
//! archive and of its `SHA256SUMS`. The network sits behind [`Http`], so the tests count and fake every request.
//!
//! [`update_swap`](super::update_swap) installs; this module only finds out and judges.

use std::path::Path;
use std::time::Duration;

use semver::Version;
use sha2::{Digest, Sha256};

/// The project's repository (the only place the launcher ever asks).
pub const REPO: &str = "InfinityMP/overbright";
/// The release list: the newest ten (drafts are not listed for the public).
pub const RELEASES_URL: &str = "https://api.github.com/repos/InfinityMP/overbright/releases?per_page=10";
/// Every URL the launcher follows starts with one of these (the release's pages and its files).
const TRUSTED: [&str; 1] = ["https://github.com/InfinityMP/overbright/"];
/// The checksum file of a release.
pub const SUMS_NAME: &str = "SHA256SUMS";
/// A package-manager install says so with this file beside the program (docs/launcher.md "For packagers").
pub const PACKAGED_MARKER: &str = "packaged";
/// How long the check waits for GitHub (the launcher never waits for it: it runs in the background).
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(10);
/// The most bytes a release list or checksum file may have.
pub const LIST_LIMIT: usize = 4 << 20;
/// The most bytes a release archive may have.
pub const ARCHIVE_LIMIT: u64 = 4 << 30;

/// The words the update check and the update screens use (one place, docs/STYLE.md).
pub mod words {
    pub const ASK_TITLE: &str = "Check for new versions?";
    pub const ASK_TEXT: &str = "Check for new versions when Overbright starts? The launcher then asks GitHub for the \
        list of releases (nothing else is sent). You can change this any time in Settings › Advanced.";
    pub const YES: &str = "Yes, check";
    pub const NO: &str = "No";
    pub const ROW: &str = "New versions";
    pub const ROW_ON: &str = "Check at start";
    pub const ROW_OFF: &str = "Do not check";
    pub const NOTES: &str = "Release notes";
    pub const INSTALL: &str = "Download and install";
    pub const START_NEW: &str = "Start the new version";
    pub const NO_ROOTS: &str = "Couldn't check for new versions: no trusted certificates on this system";
    pub const PACKAGE_NOTE: &str = "Your package manager updates Overbright.";
    pub const ROW_NOTE: &str = "Asks GitHub for the release list at each start. Nothing else is sent.";
    pub const CHECKING: &str = "Checking…";
    pub const UP_TO_DATE: &str = "Checked just now: this is the newest version.";
    pub const CHECK_FAILED: &str = "Couldn't ask GitHub for new versions. Check the internet connection; Overbright \
        asks again at its next start.";
    /// What the last check found, beside the setting (None: nothing asked).
    pub fn row_state(s: &super::UpdateState) -> Option<String> {
        use super::UpdateState as S;
        match s {
            S::Idle => None,
            S::Checking => Some(CHECKING.into()),
            S::UpToDate => Some(UP_TO_DATE.into()),
            S::CheckFailed => Some(CHECK_FAILED.into()),
            S::NoRoots => Some(format!("{NO_ROOTS}.")),
            S::Available(r) | S::Installing(r) | S::Failed(r, _) => Some(format!("{}: see the Game page.", available(&r.version.to_string()))),
            S::Installed(s) => Some(format!("Overbright {} is ready to start: see the Game page.", s.version)),
        }
    }
    pub fn available(v: &str) -> String {
        format!("Overbright {v} is available")
    }
    pub fn installed(v: &str) -> String {
        format!("Overbright {v} is downloaded and checked. Starting it replaces this version's files in this folder")
    }
    pub fn go_back(v: &str) -> String {
        format!("Go back to Overbright {v}")
    }
}

/// A file of a release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
}

/// A published release.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub tag: String,
    /// The release page (its notes).
    pub page: String,
    pub assets: Vec<Asset>,
}

impl Release {
    pub fn asset(&self, name: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.name == name)
    }
    /// The archive for this platform, when the release has one.
    pub fn archive(&self) -> Option<&Asset> {
        archive_name(&self.version.to_string()).and_then(|n| self.asset(&n))
    }
}

/// The archive's name on this platform (`package.sh`: `overbright-<version>-<os>-x86_64.<ext>`); None where the
/// project publishes no archive (the player gets the news and the release page only).
pub fn archive_name(version: &str) -> Option<String> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some(format!("overbright-{version}-linux-x86_64.tar.gz"))
    } else if cfg!(all(windows, target_arch = "x86_64")) {
        Some(format!("overbright-{version}-windows-x86_64.zip"))
    } else {
        None
    }
}

/// The version in a tag (`v0.7.0` or `0.7.0`).
pub fn tag_version(tag: &str) -> Option<Version> {
    Version::parse(tag.trim().trim_start_matches('v')).ok()
}

/// Whether `candidate` is newer than `current` (both as printed; a pre-release is never offered, so it is compared
/// only as far as the semver order goes).
pub fn is_newer(current: &str, candidate: &Version) -> bool {
    Version::parse(current.trim().trim_start_matches('v')).is_ok_and(|c| *candidate > c)
}

fn trusted(url: &str) -> bool {
    (TRUSTED.iter().any(|t| url.starts_with(t)) || loopback_test(url)) && !url.contains("..")
}

/// The developer harness's test server: a plain-HTTP address on this computer's loopback, nothing else. Built only
/// with the `dev-harness` feature (never in a shipped launcher), so no environment variable or file can steer the
/// shipping launcher to another place than [`RELEASES_URL`]. `scripts/checks/wine_smoke.sh` serves a fake release there.
#[cfg(feature = "dev-harness")]
pub(super) fn loopback_test(url: &str) -> bool {
    // `http://127.0.0.1:<port>` and then a path or nothing: not `http://127.0.0.1:80@elsewhere/`, not another host.
    let Some(rest) = url.strip_prefix("http://127.0.0.1:") else { return false };
    let port = rest.split(['/', '?', '#']).next().unwrap_or("");
    !port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit())
}
#[cfg(not(feature = "dev-harness"))]
pub(super) fn loopback_test(_: &str) -> bool {
    false
}

/// Where the release list is asked for: [`RELEASES_URL`]; in a developer-harness build, `OVERBRIGHT_UPDATE_TEST_URL`
/// when it names a loopback address ([`loopback_test`]).
fn releases_url() -> String {
    releases_url_from(std::env::var("OVERBRIGHT_UPDATE_TEST_URL").ok())
}

/// [`releases_url`] for a given value of the variable (the shipping launcher ignores it).
pub(super) fn releases_url_from(test_url: Option<String>) -> String {
    #[cfg(feature = "dev-harness")]
    if let Some(u) = test_url.filter(|u| loopback_test(u)) {
        return u;
    }
    #[cfg(not(feature = "dev-harness"))]
    let _ = test_url;
    RELEASES_URL.to_string()
}

/// The newest published release in a release list (the GitHub API's JSON): drafts and pre-releases are ignored, so
/// is any release whose tag is no version or whose links lead elsewhere than the project's repository.
pub fn parse_releases(json: &[u8]) -> Result<Option<Release>, String> {
    let v: serde_json::Value = serde_json::from_slice(json).map_err(|e| format!("the release list is not JSON ({e})"))?;
    let list = v.as_array().ok_or("the release list is not a list")?;
    let mut best: Option<Release> = None;
    for r in list {
        let flag = |k: &str| r.get(k).and_then(serde_json::Value::as_bool).unwrap_or(false);
        if flag("draft") || flag("prerelease") {
            continue;
        }
        let text = |k: &str| r.get(k).and_then(serde_json::Value::as_str).unwrap_or("");
        let Some(version) = tag_version(text("tag_name")).filter(|v| v.pre.is_empty()) else { continue };
        let page = text("html_url");
        if !trusted(page) {
            continue;
        }
        let assets = r
            .get("assets")
            .and_then(serde_json::Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|a| {
                        let name = a.get("name")?.as_str()?;
                        let url = a.get("browser_download_url")?.as_str()?;
                        (trusted(url) && !name.contains(['/', '\\'])).then(|| Asset { name: name.into(), url: url.into() })
                    })
                    .collect()
            })
            .unwrap_or_default();
        if best.as_ref().is_none_or(|b| version > b.version) {
            best = Some(Release { version, tag: text("tag_name").into(), page: page.into(), assets });
        }
    }
    Ok(best)
}

/// The network, behind one seam: the launcher's [`UreqHttp`], and the tests' counting fakes.
pub trait Http: Send + Sync {
    /// The body of `url` (at most `limit` bytes).
    fn get(&self, url: &str, limit: usize) -> Result<Vec<u8>, String>;
    /// `url` into the file `to` (at most `limit` bytes).
    fn download(&self, url: &str, to: &Path, limit: u64) -> Result<(), String>;
}

/// The User-Agent: the program and its version, nothing about the player or the computer.
pub fn user_agent() -> String {
    format!("overbright-launcher/{}", env!("CARGO_PKG_VERSION"))
}

/// HTTPS through ureq (rustls with ring, trusting the operating system's certificates): HTTPS only, no cookies,
/// redirects followed within it.
pub struct UreqHttp;

/// What a certificate failure is reported as (the system has no certificate the server's chain ends in).
pub const NO_ROOTS: &str = "no trusted certificates on this system";

impl UreqHttp {
    fn agent(global: Option<Duration>, https_only: bool) -> ureq::Agent {
        use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .root_certs(RootCerts::PlatformVerifier)
            .unversioned_rustls_crypto_provider(std::sync::Arc::new(rustls::crypto::ring::default_provider()))
            .build();
        ureq::Agent::config_builder()
            .tls_config(tls)
            .user_agent(user_agent())
            .https_only(https_only)
            .max_redirects(5)
            .timeout_connect(Some(CHECK_TIMEOUT))
            .timeout_global(global)
            .build()
            .into()
    }
}

impl Http for UreqHttp {
    fn get(&self, url: &str, limit: usize) -> Result<Vec<u8>, String> {
        let mut r = Self::agent(Some(CHECK_TIMEOUT), !loopback_test(url))
            .get(url)
            .header("Accept", "application/vnd.github+json")
            .call()
            .map_err(tls_words)?;
        r.body_mut().with_config().limit(limit as u64).read_to_vec().map_err(|e| e.to_string())
    }

    fn download(&self, url: &str, to: &Path, limit: u64) -> Result<(), String> {
        let mut r = Self::agent(Some(Duration::from_secs(3 * 3600)), !loopback_test(url)).get(url).call().map_err(tls_words)?;
        let mut f = std::fs::File::create(to).map_err(|e| format!("{}: {e}", to.display()))?;
        let mut body = r.body_mut().with_config().limit(limit).reader();
        std::io::copy(&mut body, &mut f).map_err(|e| e.to_string())?;
        Ok(())
    }
}

/// An error's words; a certificate the system does not trust (or no certificates at all) is [`NO_ROOTS`].
fn tls_words(e: ureq::Error) -> String {
    let t = e.to_string();
    let l = t.to_ascii_lowercase();
    if l.contains("certificate") || l.contains("unknownissuer") || l.contains("native root") || l.contains("platform verifier") {
        NO_ROOTS.into()
    } else {
        t
    }
}

/// What the check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// This version is the newest published.
    UpToDate,
    Newer(Release),
}

/// One check: asks for the release list and compares with `current`.
pub fn check(http: &dyn Http, current: &str) -> Result<Found, String> {
    let body = http.get(&releases_url(), LIST_LIMIT)?;
    Ok(match parse_releases(&body)? {
        Some(r) if is_newer(current, &r.version) => Found::Newer(r),
        _ => Found::UpToDate,
    })
}

/// How this program was installed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallKind {
    /// Unpacked from the release archive: the launcher may update it.
    Portable,
    /// Put there by a package manager: only told, never replaced.
    Packaged,
}

/// `exe`'s install kind: a `packaged` file beside the program, or (Linux) a program under /usr/ or /opt/.
pub fn install_kind(exe: &Path) -> InstallKind {
    let beside = exe.parent().is_some_and(|d| d.join(PACKAGED_MARKER).exists());
    let system = cfg!(all(unix, not(target_os = "macos"))) && (exe.starts_with("/usr/") || exe.starts_with("/opt/"));
    if beside || system { InstallKind::Packaged } else { InstallKind::Portable }
}

/// The checksum of `name` in a `SHA256SUMS` text (`<hex>  <name>` or `<hex> *<name>` per line).
pub fn sum_of(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|l| {
        let (h, n) = l.trim().split_once(char::is_whitespace)?;
        let n = n.trim().trim_start_matches('*');
        (n == name && h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit())).then(|| h.to_ascii_lowercase())
    })
}

/// Checks the file against its published checksum; the error is the sentence the player reads.
pub fn verify_file(path: &Path, sums: &str, name: &str) -> Result<(), String> {
    let want = sum_of(sums, name).ok_or_else(|| format!("The release's checksum list has no entry for {name}. Nothing was installed."))?;
    let mut f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut h = Sha256::new();
    std::io::copy(&mut f, &mut h).map_err(|e| format!("{}: {e}", path.display()))?;
    let got: String = h.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got == want {
        Ok(())
    } else {
        Err(format!("The download does not match the release's checksum ({name}). Nothing was installed."))
    }
}

/// Where the update check and install are, for the screens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateState {
    /// Nothing to show (not asked, or off).
    #[default]
    Idle,
    /// Asked: this version is the newest. Said beside the setting only.
    UpToDate,
    /// The check got no answer. Said beside the setting only (the reason is in the log).
    CheckFailed,
    Checking,
    Available(Release),
    /// Downloading and unpacking this release.
    Installing(Release),
    /// The system has no certificates to trust: the check could not be made.
    NoRoots,
    /// Unpacked inside this install, ready to swap in.
    Installed(super::update_swap::Staged),
    /// The install stopped (the message is the sentence the player reads); the release stays offered.
    Failed(Release, String),
}

/// What the screens know of the update feature.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateModel {
    pub state: UpdateState,
    /// How this program was installed (None: not looked at yet).
    pub kind: Option<InstallKind>,
    /// The question is due (the player was not asked yet; it opens on the main page).
    pub question_due: bool,
    /// This version's first start did not finish: the folder and version of the one before.
    pub rollback: Option<(std::path::PathBuf, String)>,
}

impl UpdateModel {
    /// The launcher may replace files of this install (not a package manager's).
    pub fn can_install(&self) -> bool {
        self.kind == Some(InstallKind::Portable)
    }
}

/// The rollback the start found ([`housekeeping`]), for the model.
static ROLLBACK: std::sync::Mutex<Option<(std::path::PathBuf, String)>> = std::sync::Mutex::new(None);

/// The rollback offer found at this start.
pub fn pending_rollback() -> Option<(std::path::PathBuf, String)> {
    ROLLBACK.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

/// At the start: finishes what a swap left (removes the backup once the new version has started a game, undoes a
/// swap that was cut short) or notes the offer to go back. The work runs on a worker; a failure is logged and tried
/// again at the next start. Reads and writes only the files [`super::update_swap`] describes, inside the install.
pub fn housekeeping(start_unfinished: bool) {
    use super::update_swap::{Plan, finish_recover, finish_remove_backup, plan, tidy};
    let Some(own) = std::env::current_exe().ok().and_then(|e| e.parent().map(std::path::Path::to_path_buf)) else { return };
    match plan(&own, start_unfinished) {
        Plan::Nothing => {
            std::thread::spawn(move || tidy(&own));
        }
        Plan::OfferRollback { old_version } => {
            *ROLLBACK.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some((own, old_version));
        }
        Plan::RemoveBackup => {
            std::thread::spawn(move || {
                match finish_remove_backup(&own) {
                    Ok(()) => log::info!("update: the replaced files were removed"),
                    Err(e) => log::warn!("update: the replaced files stay for now ({e})"),
                }
                tidy(&own);
            });
        }
        Plan::Recover => {
            std::thread::spawn(move || match finish_recover(&own) {
                Ok(()) => log::warn!("update: an update that was cut short was undone"),
                Err(e) => log::warn!("update: an update that was cut short could not be undone yet ({e})"),
            });
        }
    }
}

/// A release for the renders and tests: `version`'s page and its archive and checksum files.
#[doc(hidden)]
pub fn fake_release(version: &str) -> Release {
    let base = format!("https://github.com/{REPO}/releases/download/v{version}");
    let mut assets = vec![Asset { name: SUMS_NAME.into(), url: format!("{base}/{SUMS_NAME}") }];
    for n in ["linux-x86_64.tar.gz", "windows-x86_64.zip"] {
        let name = format!("overbright-{version}-{n}");
        assets.push(Asset { url: format!("{base}/{name}"), name });
    }
    Release {
        version: Version::parse(version).expect("a version"),
        tag: format!("v{version}"),
        page: format!("https://github.com/{REPO}/releases/tag/v{version}"),
        assets,
    }
}
