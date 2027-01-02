//! Installs, updates, opens and removes WhatsApp on Linux.
//!
//! WhatsApp has no native Linux package, and the Windows app itself shows the WhatsApp web
//! client. So on Linux the installer sets up that client as its own app window with a
//! start-menu entry, and keeps a version record that follows the Windows app's version in
//! the Microsoft Store, the same way the Windows installer records it (MECHANICS.md, 3).

use crate::payload;
use crate::progress::ProgressAggregator;
use crate::store::{self, StoreInfo, Version};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

pub const DESKTOP_ID: &str = "whatsapp-linux.desktop";
const TIMER_NAME: &str = "whatsapp-installer-update";
/// Quiet checks started from the launcher run at most this often (estimated).
const LAUNCHER_CHECK_INTERVAL: Duration = Duration::from_secs(6 * 3600);

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Inventory {
    pub product_id: String,
    pub pfn: String,
    pub status: i32,
    pub version: String,
    pub last_updated_utc: String,
    #[serde(default)]
    pub last_checked_utc: Option<String>,
    #[serde(default)]
    pub last_checked_unix: Option<u64>,
}

impl Inventory {
    pub fn version(&self) -> Option<Version> {
        Version::parse(&self.version)
    }
}

/// What the install reports, shaped like the original's InstallStatus
/// (InstallState + PercentComplete + BytesDownloaded + DownloadSizeInBytes).
#[derive(Clone, Debug)]
pub enum Step {
    Starting,
    /// `percent_complete` is the size-weighted overall value from ProgressAggregator (0..100).
    Downloading { percent_complete: f64, done: u64, total: u64 },
    Installing,
}

#[derive(Debug)]
pub enum InstallError {
    NotLinux,
    Offline(String),
    Failed(String),
    Cancelled,
}

impl std::fmt::Display for InstallError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            InstallError::NotLinux => f.write_str("Diese Version installiert WhatsApp nur unter Linux."),
            InstallError::Offline(s) | InstallError::Failed(s) => f.write_str(s),
            InstallError::Cancelled => f.write_str("abgebrochen"),
        }
    }
}

fn home() -> PathBuf {
    std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

fn xdg(var: &str, fallback: &str) -> PathBuf {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ => home().join(fallback),
    }
}

pub fn data_home() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share")
}
pub fn config_home() -> PathBuf {
    xdg("XDG_CONFIG_HOME", ".config")
}
pub fn app_dir() -> PathBuf {
    data_home().join("whatsapp-linux")
}
fn inventory_path() -> PathBuf {
    app_dir().join("inventory.json")
}
fn launcher_path() -> PathBuf {
    app_dir().join("whatsapp")
}
fn installed_installer_path() -> PathBuf {
    app_dir().join("bin").join("whatsapp-installer")
}
/// WhatsApp itself (own window with the WhatsApp client).
fn installed_app_path() -> PathBuf {
    app_dir().join("bin").join("whatsapp")
}
fn desktop_path() -> PathBuf {
    data_home().join("applications").join(DESKTOP_ID)
}
/// Same file name as the .deb's entry in /etc/xdg/autostart, so there is only ever one.
fn background_start_path() -> PathBuf {
    config_home().join("autostart").join(DESKTOP_ID)
}
fn autostart_path() -> PathBuf {
    config_home().join("autostart").join(format!("{TIMER_NAME}.desktop"))
}
fn systemd_dir() -> PathBuf {
    config_home().join("systemd").join("user")
}

pub fn read_inventory() -> Option<Inventory> {
    let text = std::fs::read_to_string(inventory_path()).ok()?;
    let inv: Inventory = serde_json::from_str(&text).ok()?;
    (inv.pfn == payload::PACKAGE_FAMILY_NAME).then_some(inv)
}

fn write_inventory(inv: &Inventory) -> std::io::Result<()> {
    std::fs::create_dir_all(app_dir())?;
    let tmp = inventory_path().with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(inv).unwrap_or_default())?;
    std::fs::rename(tmp, inventory_path())
}

fn now_unix() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
fn now_utc() -> String {
    humantime::format_rfc3339_seconds(SystemTime::now()).to_string()
}

/// Same rule as the Windows RegistryWriter: 0 and 3010 (reboot required) both count as success.
fn status_for(exit_code: i32) -> i32 {
    if exit_code == 0 || exit_code == payload::EXIT_REBOOT_REQUIRED {
        0
    } else {
        exit_code
    }
}

pub fn record_check() {
    if let Some(mut inv) = read_inventory() {
        inv.last_checked_utc = Some(now_utc());
        inv.last_checked_unix = Some(now_unix());
        let _ = write_inventory(&inv);
    }
}

pub fn check_due() -> bool {
    match read_inventory().and_then(|i| i.last_checked_unix) {
        Some(t) => now_unix().saturating_sub(t) >= LAUNCHER_CHECK_INTERVAL.as_secs(),
        None => true,
    }
}

/// Install or update. `report` gets each step; `cancelled` is polled between steps.
pub fn install(
    info: &StoreInfo,
    mut report: impl FnMut(Step),
    cancelled: impl Fn() -> bool,
) -> Result<(), InstallError> {
    if !cfg!(target_os = "linux") {
        return Err(InstallError::NotLinux);
    }
    report(Step::Starting);
    let dir = app_dir();
    std::fs::create_dir_all(dir.join("bin")).map_err(io_fail)?;
    std::fs::create_dir_all(dir.join("profile")).map_err(io_fail)?;

    // Part 0: the icon from the Store (real download). Part 1: writing the app files.
    let mut agg = ProgressAggregator::new(&[256 * 1024, 64 * 1024]);
    let icon = match download_icon(&mut agg, &mut report, &cancelled) {
        Ok(bytes) => bytes,
        Err(InstallError::Cancelled) => return Err(InstallError::Cancelled),
        Err(InstallError::Offline(e)) => return Err(InstallError::Offline(e)),
        Err(_) => Vec::new(),
    };
    if cancelled() {
        return Err(InstallError::Cancelled);
    }

    // "InProgress" in the original: fixed progress 1.0, indeterminate (UpdateProgressText)
    report(Step::Installing);
    agg.report(1, 0.0);
    write_icon(&icon).map_err(io_fail)?;
    agg.report(1, 25.0);
    copy_self().map_err(io_fail)?;
    write_launcher().map_err(io_fail)?;
    agg.report(1, 50.0);
    write_desktop_entry().map_err(io_fail)?;
    write_background_start().map_err(io_fail)?;
    let _ = Command::new("update-desktop-database")
        .arg(data_home().join("applications"))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    agg.report(1, 75.0);
    if cancelled() {
        return Err(InstallError::Cancelled);
    }

    if payload::BACKGROUND_UPDATES {
        schedule_updates().map_err(io_fail)?;
    }
    write_inventory(&Inventory {
        product_id: payload::PRODUCT_ID.into(),
        pfn: payload::PACKAGE_FAMILY_NAME.into(),
        status: status_for(0),
        version: info.version.to_string(),
        last_updated_utc: now_utc(),
        last_checked_utc: Some(now_utc()),
        last_checked_unix: Some(now_unix()),
    })
    .map_err(io_fail)?;
    agg.complete(1);
    Ok(())
}

fn io_fail(e: std::io::Error) -> InstallError {
    InstallError::Failed(e.to_string())
}

fn download_icon(
    agg: &mut ProgressAggregator,
    report: &mut impl FnMut(Step),
    cancelled: &impl Fn() -> bool,
) -> Result<Vec<u8>, InstallError> {
    let url = format!("{}?w={}", payload::LOGO_URL, payload::LOGO_WIDTH);
    let resp = store::agent().get(&url).call().map_err(|e| match e {
        ureq::Error::Transport(t) => InstallError::Offline(t.to_string()),
        other => InstallError::Failed(other.to_string()),
    })?;
    let total: u64 = resp.header("Content-Length").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut reader = resp.into_reader();
    let mut buf = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        if cancelled() {
            return Err(InstallError::Cancelled);
        }
        let n = reader.read(&mut chunk).map_err(|e| InstallError::Offline(e.to_string()))?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        let part = if total > 0 { buf.len() as f64 / total as f64 * 100.0 } else { 50.0 };
        let p = agg.report(0, part);
        report(Step::Downloading {
            percent_complete: p,
            done: buf.len() as u64,
            total: total.max(buf.len() as u64),
        });
    }
    let p = agg.complete(0);
    report(Step::Downloading { percent_complete: p, done: buf.len() as u64, total: buf.len() as u64 });
    Ok(buf)
}

fn write_icon(bytes: &[u8]) -> std::io::Result<()> {
    let path = app_dir().join("icon.png");
    let img = image::load_from_memory(bytes)
        .map(|i| i.resize(256, 256, image::imageops::FilterType::Lanczos3).to_rgba8())
        .unwrap_or_else(|_| fallback_icon());
    img.save_with_format(&path, image::ImageFormat::Png).map_err(std::io::Error::other)
}

pub use crate::icon::fallback_icon;

/// Copy a file next to its target and rename it into place, so a running copy is never overwritten.
fn install_file(src: &Path, target: &Path) -> std::io::Result<()> {
    if std::fs::canonicalize(src).ok() == std::fs::canonicalize(target).ok() {
        return Ok(());
    }
    let tmp = target.with_extension("new");
    std::fs::copy(src, &tmp)?;
    set_executable(&tmp)?;
    std::fs::rename(tmp, target)
}

/// The installer itself (for the background updates) and the WhatsApp app that sits next to it.
fn copy_self() -> std::io::Result<()> {
    let me = std::env::current_exe()?;
    install_file(&me, &installed_installer_path())?;
    let app = me.with_file_name(format!("whatsapp{}", std::env::consts::EXE_SUFFIX));
    if app.exists() {
        install_file(&app, &installed_app_path())?;
    }
    Ok(())
}

#[cfg(unix)]
fn set_executable(p: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755))
}
#[cfg(not(unix))]
fn set_executable(_p: &Path) -> std::io::Result<()> {
    Ok(())
}

fn sh_quote(p: &Path) -> String {
    format!("'{}'", p.to_string_lossy().replace('\'', "'\\''"))
}

fn desktop_quote(p: &Path) -> String {
    let s = p.to_string_lossy();
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('`', "\\`").replace('$', "\\$"))
}

fn write_launcher() -> std::io::Result<()> {
    let script = format!(
        r#"#!/bin/sh
# WhatsApp für Linux – angelegt vom WhatsApp-Installer.
APP_DIR={app}
URL="{url}"
PROFILE="$APP_DIR/profile"

# Leise nach Updates der Windows-Version suchen (höchstens alle 6 Stunden).
"$APP_DIR/bin/whatsapp-installer" --silent --update --if-due >/dev/null 2>&1 &

# Die eigene WhatsApp-App (ohne Browser). Startet sie nicht (z. B. fehlt WebKitGTK),
# geht es mit einem Browser-Fenster weiter.
if [ -x "$APP_DIR/bin/whatsapp" ]; then
  "$APP_DIR/bin/whatsapp" "$@" && exit 0
fi

for b in chromium chromium-browser google-chrome-stable google-chrome brave-browser brave microsoft-edge-stable microsoft-edge vivaldi-stable vivaldi; do
  if command -v "$b" >/dev/null 2>&1; then
    exec "$b" --app="$URL" --class=WhatsApp --name=WhatsApp --user-data-dir="$PROFILE" "$@"
  fi
done
if command -v flatpak >/dev/null 2>&1; then
  for f in org.chromium.Chromium com.google.Chrome com.brave.Browser com.microsoft.Edge; do
    if flatpak info "$f" >/dev/null 2>&1; then
      exec flatpak run "$f" --app="$URL" --class=WhatsApp --name=WhatsApp "$@"
    fi
  done
fi
if command -v firefox >/dev/null 2>&1; then
  exec firefox --new-window "$URL"
fi
exec xdg-open "$URL"
"#,
        app = sh_quote(&app_dir()),
        url = payload::WEB_APP_URL
    );
    let path = launcher_path();
    std::fs::write(&path, script)?;
    set_executable(&path)
}

fn write_desktop_entry() -> std::io::Result<()> {
    let path = desktop_path();
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName={title}\nGenericName=Messenger\nComment=WhatsApp für Linux\nExec={exec} %U\nIcon={icon}\nTerminal=false\nCategories=Network;InstantMessaging;Chat;\nStartupWMClass=whatsapp\nKeywords=whatsapp;chat;messenger;\nX-WhatsApp-Version={ver}\nActions=quit;\n\n[Desktop Action quit]\nName=WhatsApp beenden\nExec={exec} --quit\n",
        title = payload::TITLE,
        exec = desktop_quote(&launcher_path()),
        icon = app_dir().join("icon.png").to_string_lossy(),
        ver = read_inventory().map(|i| i.version).unwrap_or_default(),
    );
    std::fs::write(&path, entry)?;
    set_executable(&path)
}

/// Starts WhatsApp hidden after the login. An entry that is already there stays: it may have been switched off.
fn write_background_start() -> std::io::Result<()> {
    let path = background_start_path();
    if path.exists() {
        return Ok(());
    }
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
    std::fs::write(
        path,
        format!(
            "[Desktop Entry]\nType=Application\nName=WhatsApp\nExec={} --background\nIcon=whatsapp-linux\nTerminal=false\nX-GNOME-Autostart-Delay=5\n",
            desktop_quote(&app_dir().join("bin").join("whatsapp"))
        ),
    )
}

/// Daily background check: a systemd user timer, or an autostart entry without systemd.
fn schedule_updates() -> std::io::Result<()> {
    let exe = installed_installer_path();
    let dir = systemd_dir();
    let have_systemd = Command::new("systemctl")
        .args(["--user", "--version"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if have_systemd {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(
            dir.join(format!("{TIMER_NAME}.service")),
            format!(
                "[Unit]\nDescription=WhatsApp: nach Updates der Windows-Version suchen\nAfter=network-online.target\n\n[Service]\nType=oneshot\nExecStart={} --silent --update\n",
                desktop_quote(&exe)
            ),
        )?;
        std::fs::write(
            dir.join(format!("{TIMER_NAME}.timer")),
            "[Unit]\nDescription=WhatsApp täglich aktualisieren\n\n[Timer]\nOnStartupSec=5min\nOnUnitActiveSec=24h\nPersistent=true\n\n[Install]\nWantedBy=timers.target\n",
        )?;
        let _ = Command::new("systemctl").args(["--user", "daemon-reload"]).status();
        let ok = Command::new("systemctl")
            .args(["--user", "enable", "--now", &format!("{TIMER_NAME}.timer")])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            let _ = std::fs::remove_file(autostart_path());
            return Ok(());
        }
    }
    let path = autostart_path();
    std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")))?;
    std::fs::write(
        path,
        format!(
            "[Desktop Entry]\nType=Application\nName=WhatsApp-Updates\nExec={} --silent --update\nNoDisplay=true\nX-GNOME-Autostart-Delay=300\n",
            desktop_quote(&exe)
        ),
    )
}

/// Opens WhatsApp. Returns false when it could not be started.
pub fn launch() -> bool {
    if !cfg!(target_os = "linux") {
        return false;
    }
    Command::new(launcher_path())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .is_ok()
}

/// Removes everything this installer created (the Windows original treats --uninstall as a no-op).
pub fn uninstall() -> std::io::Result<()> {
    if !cfg!(target_os = "linux") {
        return Ok(());
    }
    let _ = Command::new("systemctl")
        .args(["--user", "disable", "--now", &format!("{TIMER_NAME}.timer")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    for f in [
        systemd_dir().join(format!("{TIMER_NAME}.timer")),
        systemd_dir().join(format!("{TIMER_NAME}.service")),
        autostart_path(),
        background_start_path(),
        desktop_path(),
    ] {
        let _ = std::fs::remove_file(f);
    }
    let dir = app_dir();
    if dir.ends_with("whatsapp-linux") && dir.exists() {
        std::fs::remove_dir_all(dir)?;
    }
    Ok(())
}

/// Exit code of a finished silent run, by the original's rules
/// (success 0, cancelled 1603, anything that ends in Incompatible/RedirectToStore 1612).
fn exit_code_for(res: &Result<(), InstallError>) -> i32 {
    match res {
        Ok(()) => payload::EXIT_SUCCESS,
        Err(InstallError::Cancelled) => payload::EXIT_CANCELLED,
        Err(_) => payload::EXIT_NOT_INSTALLED,
    }
}

/// `--silent --update`: compare with the Store and update quietly. Returns the exit code.
/// Same decision as the window: installed + newer Store version = UpdateAvailable.
pub fn silent_update(only_if_due: bool) -> i32 {
    let Some(inv) = read_inventory() else { return payload::EXIT_SUCCESS };
    if only_if_due && !check_due() {
        return payload::EXIT_SUCCESS;
    }
    let info = match store::fetch_latest() {
        Ok(i) => i,
        Err(e) => {
            eprintln!("Update-Prüfung fehlgeschlagen: {e}");
            return payload::EXIT_NOT_INSTALLED;
        }
    };
    record_check();
    let installed = inv.version().unwrap_or_default();
    if info.version <= installed && launcher_path().exists() {
        println!("WhatsApp ist aktuell ({installed}).");
        return payload::EXIT_SUCCESS;
    }
    println!("WhatsApp wird aktualisiert: {installed} -> {}", info.version);
    let res = install(&info, |_| {}, || false);
    if let Err(e) = &res {
        eprintln!("Aktualisierung fehlgeschlagen: {e}");
    }
    exit_code_for(&res)
}

/// `--silent` without `--update`: install quietly (silent mode sets autoInstall in ExtendedInitAsync).
pub fn silent_install() -> i32 {
    match store::fetch_latest() {
        Ok(info) => {
            let res = install(&info, |_| {}, || false);
            if let Err(e) = &res {
                eprintln!("Silent install failed: {e}");
            }
            exit_code_for(&res)
        }
        Err(e) => {
            eprintln!("Store nicht erreichbar: {e}");
            payload::EXIT_NOT_INSTALLED
        }
    }
}

/// One installer per product at a time, like the original's named mutex
/// `Global\{f6bec8ba-…}-<PRODUCTID>` taken with WaitOne(0). Returns None when another one runs.
pub fn single_instance() -> Option<std::fs::File> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let name = format!("{}-{}.lock", payload::MUTEX_GUID, payload::PRODUCT_ID.to_uppercase());
    let file = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(dir.join(name)).ok()?;
    match file.try_lock() {
        Ok(()) => Some(file),
        Err(std::fs::TryLockError::WouldBlock) => None,
        // the lock could not be checked at all: let it run (the mutex code also lets an abandoned mutex through)
        Err(std::fs::TryLockError::Error(_)) => Some(file),
    }
}

/// "Netzwerkeinstellungen" (DeviceOffline secondary action, ms-settings:network on Windows).
pub fn open_network_settings() -> bool {
    let candidates: [&[&str]; 4] = [
        &["gnome-control-center", "network"],
        &["systemsettings", "kcm_networkmanagement"],
        &["nm-connection-editor"],
        &["xdg-open", "settings://network"],
    ];
    candidates.iter().any(|c| {
        Command::new(c[0]).args(&c[1..]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok()
    })
}
