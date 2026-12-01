//! In-app updates from the latest CAN Bench GitHub release.
//!
//! How an update is installed depends on how CAN Bench was installed:
//! - Windows installer (an `unins000.exe` next to the program): run the new setup silently; it
//!   closes CAN Bench, installs and starts it again.
//! - Windows zip / Linux tarball: the program file is replaced in place, then restarted.
//! - Arch / CachyOS package (program under /usr): the new `.pkg.tar.zst` is installed with
//!   `pkexec pacman -U`.
//! - macOS: the whole `CAN Bench.app` bundle is replaced.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::OnceLock;

pub const REPO: &str = "clawntl/can-bench";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

static EXE: OnceLock<PathBuf> = OnceLock::new();

/// HTTP client for GitHub. Uses the operating system's certificate store, so it also works behind
/// company proxies that inspect HTTPS with their own certificate.
pub fn http() -> ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT
        .get_or_init(|| {
            let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
            ureq::Agent::config_builder()
                .tls_config(tls)
                .user_agent(concat!("can-bench/", env!("CARGO_PKG_VERSION")))
                .timeout_connect(Some(std::time::Duration::from_secs(15)))
                .build()
                .new_agent()
        })
        .clone()
}

/// Remembers where the program was started from (on Linux /proc/self/exe changes once the file is
/// replaced) and removes what a previous update left behind. Call first thing in main().
pub fn init() {
    let Ok(exe) = std::env::current_exe() else { return };
    let exe = exe.canonicalize().unwrap_or(exe);
    let _ = std::fs::remove_file(sibling(&exe, ".old"));
    if let Some(app) = mac_bundle(&exe) {
        let _ = std::fs::remove_dir_all(sibling(&app, ".old"));
    }
    let _ = EXE.set(exe);
}

fn exe() -> Result<PathBuf, String> {
    EXE.get().cloned().or_else(|| std::env::current_exe().ok()).ok_or_else(|| "Cannot find the program file".to_string())
}

/// `path` with `suffix` appended to its file name.
fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut s = path.as_os_str().to_owned();
    s.push(suffix);
    PathBuf::from(s)
}

/// `…/CAN Bench.app` when running from a macOS bundle.
fn mac_bundle(exe: &Path) -> Option<PathBuf> {
    let app = exe.parent()?.parent()?.parent()?;
    (cfg!(target_os = "macos") && app.extension().is_some_and(|e| e == "app")).then(|| app.to_path_buf())
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Install {
    WindowsSetup,
    WindowsPortable,
    Pacman,
    LinuxPortable,
    MacApp,
    MacBare,
}

pub fn install_kind() -> Install {
    let exe = exe().unwrap_or_default();
    if cfg!(windows) {
        if exe.parent().is_some_and(|d| d.join("unins000.exe").exists()) { Install::WindowsSetup } else { Install::WindowsPortable }
    } else if cfg!(target_os = "macos") {
        if mac_bundle(&exe).is_some() { Install::MacApp } else { Install::MacBare }
    } else if exe.starts_with("/usr") {
        Install::Pacman
    } else {
        Install::LinuxPortable
    }
}

impl Install {
    /// End of the release asset's file name for this kind of installation.
    fn asset_suffix(self) -> &'static str {
        match self {
            Install::WindowsSetup => "-windows-x64-setup.exe",
            Install::WindowsPortable => "-windows-x64.zip",
            Install::Pacman => "-x86_64.pkg.tar.zst",
            Install::LinuxPortable => "-linux-x64.tar.gz",
            Install::MacApp | Install::MacBare => {
                if cfg!(target_arch = "aarch64") { "-macos-arm64.zip" } else { "-macos-x64.zip" }
            }
        }
    }
    pub fn describe(self) -> &'static str {
        match self {
            Install::WindowsSetup => "installed with the Windows installer",
            Install::WindowsPortable => "portable (zip)",
            Install::Pacman => "Arch Linux package (pacman)",
            Install::LinuxPortable => "portable (tar.gz)",
            Install::MacApp => "macOS app",
            Install::MacBare => "plain binary",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub tag: String,
    pub notes: String,
    pub page: String,
    pub assets: Vec<(String, String)>,
}

impl Release {
    pub fn newer(&self) -> bool {
        newer(&self.version, VERSION)
    }
    /// (name, URL) of the download for this installation.
    pub fn asset(&self, kind: Install) -> Option<&(String, String)> {
        self.assets.iter().find(|(n, _)| n.ends_with(kind.asset_suffix()))
    }
}

fn parse_ver(v: &str) -> Vec<u64> {
    let v = v.trim().trim_start_matches(['v', 'V']);
    let core = v.split(['-', '+']).next().unwrap_or("");
    core.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

/// `a` is a later version than `b` (numeric, missing parts are 0).
pub fn newer(a: &str, b: &str) -> bool {
    let (mut a, mut b) = (parse_ver(a), parse_ver(b));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

pub fn latest() -> Result<Release, String> {
    let body = http()
        .get(&format!("https://api.github.com/repos/{REPO}/releases/latest"))
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| match e {
            ureq::Error::StatusCode(404) => "No release has been published yet.".to_string(),
            e => format!("GitHub request failed: {e}"),
        })?
        .body_mut()
        .read_to_string()
        .map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    let tag = v["tag_name"].as_str().ok_or("Unexpected answer from GitHub")?.to_string();
    let assets = v["assets"]
        .as_array()
        .map(|a| a.as_slice())
        .unwrap_or_default()
        .iter()
        .filter_map(|a| Some((a["name"].as_str()?.to_string(), a["browser_download_url"].as_str()?.to_string())))
        .collect();
    Ok(Release {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        tag,
        notes: v["body"].as_str().unwrap_or("").to_string(),
        page: v["html_url"].as_str().unwrap_or("").to_string(),
        assets,
    })
}

pub enum Ev {
    Checked(Result<Release, String>),
    Progress(f32, String),
    /// Installed: restart to use it.
    Installed,
    /// The installer is running and will restart CAN Bench: quit now.
    QuitForInstaller,
    Failed(String),
}

/// Runs `f` on a worker thread and returns the receiving end of its events.
fn spawn(wake: impl Fn() + Send + 'static, f: impl FnOnce(&dyn Fn(Ev)) + Send + 'static) -> Receiver<Ev> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let send = |e: Ev| {
            let _ = tx.send(e);
            wake();
        };
        f(&send);
    });
    rx
}

pub fn check(wake: impl Fn() + Send + 'static) -> Receiver<Ev> {
    spawn(wake, |send| send(Ev::Checked(latest())))
}

pub fn install(rel: Release, wake: impl Fn() + Send + 'static) -> Receiver<Ev> {
    spawn(wake, move |send| match install_now(&rel, send) {
        Ok(ev) => send(ev),
        Err(e) => send(Ev::Failed(e)),
    })
}

fn download(name: &str, url: &str, send: &dyn Fn(Ev)) -> Result<Vec<u8>, String> {
    let mut resp = http().get(url).call().map_err(|e| format!("Download of {name} failed: {e}"))?;
    let total: Option<u64> = resp.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok());
    let mut reader = resp.body_mut().with_config().limit(512 * 1024 * 1024).reader();
    let mut out = Vec::new();
    let mut buf = [0u8; 64 * 1024];
    let mut last = 0;
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("Download of {name} failed: {e}"))?;
        if n == 0 {
            break;
        }
        out.extend_from_slice(&buf[..n]);
        if out.len() - last > 256 * 1024 {
            last = out.len();
            let mb = out.len() as f32 / 1048576.0;
            match total {
                Some(t) if t > 0 => send(Ev::Progress(out.len() as f32 / t as f32, format!("Downloading {name}  {mb:.1} / {:.1} MB", t as f32 / 1048576.0))),
                _ => send(Ev::Progress(0.5, format!("Downloading {name}  {mb:.1} MB"))),
            }
        }
    }
    if total.is_some_and(|t| t != out.len() as u64) {
        return Err(format!("Download of {name} was cut off"));
    }
    Ok(out)
}

fn install_now(rel: &Release, send: &dyn Fn(Ev)) -> Result<Ev, String> {
    let kind = install_kind();
    let (name, url) = rel
        .asset(kind)
        .ok_or_else(|| format!("Release {} has no download for this installation ({}, *{}).", rel.tag, kind.describe(), kind.asset_suffix()))?
        .clone();
    let data = download(&name, &url, send)?;
    send(Ev::Progress(1.0, "Installing…".into()));
    let exe = exe()?;
    match kind {
        Install::WindowsSetup => {
            let path = std::env::temp_dir().join(&name);
            std::fs::write(&path, &data).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
            // the same install mode as before: per user, or for everyone (then Windows asks)
            let per_user = exe.parent().is_some_and(writable_dir);
            // a log, for when it goes wrong: %TEMP%\can-bench-setup.log
            let log = std::env::temp_dir().join("can-bench-setup.log");
            std::process::Command::new(&path)
                .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", if per_user { "/CURRENTUSER" } else { "/ALLUSERS" }])
                .arg(format!("/LOG={}", log.display()))
                .spawn()
                .map_err(|e| format!("Cannot start the installer: {e}"))?;
            Ok(Ev::QuitForInstaller)
        }
        Install::WindowsPortable => {
            let new = extract_zip_file(&data, "can-bench.exe")?;
            replace_exe(&exe, &new)?;
            Ok(Ev::Installed)
        }
        Install::LinuxPortable => {
            let new = extract_tar_file(&data, "can-bench")?;
            replace_exe(&exe, &new)?;
            Ok(Ev::Installed)
        }
        Install::Pacman => {
            let path = std::env::temp_dir().join(&name);
            std::fs::write(&path, &data).map_err(|e| format!("Cannot write {}: {e}", path.display()))?;
            let st = std::process::Command::new("pkexec").args(["pacman", "-U", "--noconfirm"]).arg(&path).status();
            match st {
                Ok(s) if s.success() => Ok(Ev::Installed),
                Ok(_) => Err(format!("pacman did not install the package. Install it from a terminal:  sudo pacman -U \"{}\"", path.display())),
                Err(e) => Err(format!("Cannot run pkexec ({e}). Install the package from a terminal:  sudo pacman -U \"{}\"", path.display())),
            }
        }
        Install::MacApp => {
            replace_mac_bundle(&mac_bundle(&exe).unwrap(), &data)?;
            Ok(Ev::Installed)
        }
        Install::MacBare => {
            let new = extract_zip_file(&data, "Contents/MacOS/can-bench")?;
            replace_exe(&exe, &new)?;
            Ok(Ev::Installed)
        }
    }
}

/// Whether this user can create files in `dir` (an all-users install in Program Files: no).
fn writable_dir(dir: &Path) -> bool {
    let probe = dir.join(format!(".can-bench-write-test-{}", std::process::id()));
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// The file whose path inside the zip ends with `suffix`.
fn extract_zip_file(data: &[u8], suffix: &str) -> Result<Vec<u8>, String> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|e| format!("Bad zip file: {e}"))?;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        if f.is_file() && f.name().is_ok_and(|n| n.ends_with(suffix)) {
            let mut out = Vec::new();
            f.read_to_end(&mut out).map_err(|e| e.to_string())?;
            return Ok(out);
        }
    }
    Err(format!("{suffix} is missing in the download"))
}

/// The file called `file_name` in a .tar.gz.
fn extract_tar_file(data: &[u8], file_name: &str) -> Result<Vec<u8>, String> {
    let mut ar = tar::Archive::new(flate2::read::GzDecoder::new(data));
    for e in ar.entries().map_err(|e| format!("Bad tar.gz file: {e}"))? {
        let mut e = e.map_err(|e| e.to_string())?;
        let path = e.path().map_err(|e| e.to_string())?.into_owned();
        if e.header().entry_type().is_file() && path.file_name().is_some_and(|n| n == file_name) {
            let mut out = Vec::new();
            e.read_to_end(&mut out).map_err(|e| e.to_string())?;
            return Ok(out);
        }
    }
    Err(format!("{file_name} is missing in the download"))
}

/// Writes `new` next to the running program and swaps it in. A running .exe cannot be overwritten
/// on Windows but it can be renamed, so the old one is moved to `*.old` (removed at the next start).
fn replace_exe(exe: &Path, new: &[u8]) -> Result<(), String> {
    let tmp = sibling(exe, ".new");
    let denied = |e: std::io::Error| {
        if e.kind() == std::io::ErrorKind::PermissionDenied {
            format!("No permission to write to {}. Download the new version from the release page instead.", exe.parent().unwrap_or(exe).display())
        } else {
            format!("Cannot replace {}: {e}", exe.display())
        }
    };
    std::fs::write(&tmp, new).map_err(denied)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
    }
    if cfg!(windows) {
        let old = sibling(exe, ".old");
        let _ = std::fs::remove_file(&old);
        std::fs::rename(exe, &old).map_err(denied)?;
        if let Err(e) = std::fs::rename(&tmp, exe) {
            let _ = std::fs::rename(&old, exe);
            return Err(denied(e));
        }
    } else {
        std::fs::rename(&tmp, exe).map_err(denied)?;
    }
    Ok(())
}

/// Unpacks the release zip next to the bundle and swaps the `.app` folders.
fn replace_mac_bundle(app: &Path, data: &[u8]) -> Result<(), String> {
    let parent = app.parent().ok_or("Bad app path")?;
    let tmp = parent.join(".can-bench-update");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| format!("Cannot write to {}: {e}", parent.display()))?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|e| format!("Bad zip file: {e}"))?;
    let mut new_app = None;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = f.enclosed_name() else { continue };
        // the bundle is the first path component that ends in .app
        let mut root = PathBuf::new();
        for c in rel.components() {
            root.push(c);
            if root.extension().is_some_and(|e| e == "app") {
                new_app.get_or_insert_with(|| tmp.join(&root));
                break;
            }
        }
        let out = tmp.join(&rel);
        if f.is_dir() {
            std::fs::create_dir_all(&out).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(d) = out.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        let mut bytes = Vec::new();
        f.read_to_end(&mut bytes).map_err(|e| e.to_string())?;
        std::fs::write(&out, bytes).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        if let Some(mode) = f.unix_mode() {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&out, std::fs::Permissions::from_mode(mode & 0o7777));
        }
    }
    let new_app = new_app.ok_or("The download contains no .app bundle")?;
    let old = sibling(app, ".old");
    let _ = std::fs::remove_dir_all(&old);
    std::fs::rename(app, &old).map_err(|e| format!("Cannot replace {}: {e}", app.display()))?;
    if let Err(e) = std::fs::rename(&new_app, app) {
        let _ = std::fs::rename(&old, app);
        return Err(format!("Cannot replace {}: {e}", app.display()));
    }
    let _ = std::fs::remove_dir_all(&tmp);
    Ok(())
}

/// Starts the (updated) program again; the caller then closes the window.
pub fn restart() -> Result<(), String> {
    let exe = exe()?;
    let r = if let Some(app) = mac_bundle(&exe) {
        std::process::Command::new("open").arg("-n").arg(app).spawn()
    } else {
        std::process::Command::new(&exe).spawn()
    };
    r.map(|_| ()).map_err(|e| format!("Cannot restart {}: {e}", exe.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(newer("0.2.0", "0.1.9"));
        assert!(newer("v1.0", "0.9.9"));
        assert!(newer("0.10.0", "0.9.0"));
        assert!(!newer("0.1.0", "0.1.0"));
        assert!(!newer("v0.1", "0.1.0"));
        assert!(!newer("0.1.0", "0.2.0"));
        assert!(newer("0.2.0-rc1", "0.1.0"));
    }

    #[test]
    fn asset_choice() {
        let rel = Release {
            version: "0.2.0".into(),
            tag: "v0.2.0".into(),
            notes: String::new(),
            page: String::new(),
            assets: [
                "can-bench-0.2.0-windows-x64.zip",
                "can-bench-0.2.0-windows-x64-setup.exe",
                "can-bench-0.2.0-linux-x64.tar.gz",
                "can-bench-0.2.0-1-x86_64.pkg.tar.zst",
                "can-bench-0.2.0-macos-arm64.zip",
                "can-bench-0.2.0-macos-x64.zip",
                "SHA256SUMS.txt",
            ]
            .iter()
            .map(|n| (n.to_string(), format!("https://example.invalid/{n}")))
            .collect(),
        };
        assert_eq!(rel.asset(Install::WindowsSetup).unwrap().0, "can-bench-0.2.0-windows-x64-setup.exe");
        assert_eq!(rel.asset(Install::WindowsPortable).unwrap().0, "can-bench-0.2.0-windows-x64.zip");
        assert_eq!(rel.asset(Install::Pacman).unwrap().0, "can-bench-0.2.0-1-x86_64.pkg.tar.zst");
        assert_eq!(rel.asset(Install::LinuxPortable).unwrap().0, "can-bench-0.2.0-linux-x64.tar.gz");
        assert!(rel.asset(Install::MacApp).is_some());
    }

    #[test]
    fn tarball_extract() {
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        {
            let mut b = tar::Builder::new(&mut gz);
            for (p, d) in [("can-bench-0.2.0-linux-x64/README.md", &b"readme"[..]), ("can-bench-0.2.0-linux-x64/can-bench", &b"ELF"[..])] {
                let mut h = tar::Header::new_gnu();
                h.set_size(d.len() as u64);
                h.set_mode(0o755);
                h.set_cksum();
                b.append_data(&mut h, p, d).unwrap();
            }
            b.finish().unwrap();
        }
        let data = gz.finish().unwrap();
        assert_eq!(extract_tar_file(&data, "can-bench").unwrap(), b"ELF");
        assert!(extract_tar_file(&data, "nope").is_err());
    }

    #[test]
    fn exe_swap() {
        let dir = std::env::temp_dir().join(format!("can-bench-swap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("can-bench");
        std::fs::write(&exe, b"old").unwrap();
        replace_exe(&exe, b"new").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod net_tests {
    #[test]
    #[ignore = "needs network"]
    fn download_and_unpack_latest() {
        let rel = super::latest().unwrap();
        let (n, u) = rel.asset(super::Install::LinuxPortable).unwrap().clone();
        let data = super::download(&n, &u, &|_| {}).unwrap();
        let exe = super::extract_tar_file(&data, "can-bench").unwrap();
        assert_eq!(&exe[..4], b"\x7fELF");
        let (n, u) = rel.asset(super::Install::WindowsPortable).unwrap().clone();
        let data = super::download(&n, &u, &|_| {}).unwrap();
        let exe = super::extract_zip_file(&data, "can-bench.exe").unwrap();
        assert_eq!(&exe[..2], b"MZ");
    }
}
