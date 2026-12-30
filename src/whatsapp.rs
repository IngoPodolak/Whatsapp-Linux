//! WhatsApp für Linux – the app itself.
//!
//! Its own window that shows the WhatsApp client directly (the same web client the current
//! Windows app shows), without a browser: WebKitGTK on Linux, WebView2 on Windows.
//! Login, chats and settings stay in its own data folder; links open in the normal browser;
//! downloads go to the Downloads folder; the window title shows unread chats, e.g. "(3) WhatsApp".

#![cfg_attr(windows, windows_subsystem = "windows")]

#[path = "icon.rs"]
mod icon;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Icon, WindowBuilder};
use wry::{NewWindowResponse, PermissionKind, PermissionResponse, WebContext, WebViewBuilder};

const URL: &str = "https://web.whatsapp.com";
/// WhatsApp Web only accepts current Chromium-family browsers; the web view presents itself as one (estimated version).
const USER_AGENT: &str =
    "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36";
const WINDOW_W: f64 = 1100.0;
const WINDOW_H: f64 = 760.0;

enum UserEvent {
    Title(String),
    Diagnosis(String),
}

/// Command line: `--diagnose <file.json>` loads WhatsApp, waits, writes what the page sees
/// (user agent, platform, Mac/Windows download banner, QR code) and exits – used by the Linux test run.
/// `--site-quirks on` turns WebKit's site-specific quirks back on (only for comparing in that test).
struct Options {
    diagnose: Option<PathBuf>,
    site_quirks: bool,
}

impl Options {
    fn parse() -> Self {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let value = |flag: &str| {
            args.iter().position(|a| a.eq_ignore_ascii_case(flag)).and_then(|i| args.get(i + 1)).cloned()
        };
        Options {
            diagnose: value("--diagnose").map(PathBuf::from),
            site_quirks: value("--site-quirks").is_some_and(|v| v.eq_ignore_ascii_case("on")),
        }
    }
}

/// Seconds the diagnosis waits for WhatsApp Web to render before reading the page.
const DIAGNOSE_AFTER_S: u64 = 25;

const DIAGNOSE_JS: &str = r#"(() => {
  const text = document.body ? document.body.innerText : '';
  return {
    userAgent: navigator.userAgent,
    platform: navigator.platform,
    vendor: navigator.vendor,
    title: document.title,
    macBanner: /(for|für) mac/i.test(text),
    windowsBanner: /(for|für) windows/i.test(text),
    hiddenBanners: document.querySelectorAll('[data-wa-linux-hidden]').length,
    qrCode: !!document.querySelector('canvas, [data-ref]'),
    unsupportedBrowser: /update (google )?chrome|browser.*(not supported|nicht unterst)/i.test(text),
    text: text.slice(0, 800)
  };
})()"#;

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn data_dir() -> PathBuf {
    let base = match std::env::var_os("XDG_DATA_HOME") {
        Some(v) if !v.is_empty() => PathBuf::from(v),
        _ if cfg!(windows) => std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(home),
        _ => home().join(".local/share"),
    };
    base.join("whatsapp-linux").join("webview")
}

fn downloads_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("XDG_DOWNLOAD_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(d);
    }
    // xdg-user-dir knows the localized name ("Downloads" / "Download" / …)
    if let Ok(out) = Command::new("xdg-user-dir").arg("DOWNLOAD").output() {
        let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !p.is_empty() && Path::new(&p).is_dir() {
            return PathBuf::from(p);
        }
    }
    home().join("Downloads")
}

/// Pages that stay inside the app; everything else opens in the normal browser.
fn is_internal(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("blob:") || lower.starts_with("data:") || lower.starts_with("about:") {
        return true;
    }
    let Some(rest) = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://")) else {
        return false;
    };
    let host = rest.split(['/', '?', '#', ':']).next().unwrap_or("");
    ["whatsapp.com", "whatsapp.net", "fbcdn.net"]
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

fn open_external(url: &str) {
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:")) {
        return;
    }
    let mut cmd = if cfg!(windows) {
        let mut c = Command::new("explorer");
        c.arg(url);
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(url);
        c
    };
    let _ = cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
}

/// Where a download goes: Downloads folder, same file name, never overwriting an existing file.
fn download_target(url: &str, proposed: &Path) -> PathBuf {
    let name = proposed
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.is_empty())
        .or_else(|| url.rsplit('/').next().map(|s| s.split(['?', '#']).next().unwrap_or("").to_string()))
        .filter(|n| !n.is_empty() && !n.contains(".."))
        .unwrap_or_else(|| "whatsapp-download".into());
    let dir = downloads_dir();
    let _ = std::fs::create_dir_all(&dir);
    let mut target = dir.join(&name);
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s.to_string(), format!(".{e}")),
        _ => (name.clone(), String::new()),
    };
    let mut i = 1;
    while target.exists() {
        target = dir.join(format!("{stem} ({i}){ext}"));
        i += 1;
    }
    target
}

/// Only one WhatsApp window at a time (a second start just ends).
fn single_instance() -> Option<std::fs::File> {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(dir.join("whatsapp-linux-app.lock"))
        .ok()?;
    match file.try_lock() {
        Ok(()) => Some(file),
        Err(std::fs::TryLockError::WouldBlock) => None,
        Err(std::fs::TryLockError::Error(_)) => Some(file),
    }
}

fn window_icon() -> Option<Icon> {
    let img = image::imageops::resize(&icon::fallback_icon(), 64, 64, image::imageops::FilterType::Triangle);
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).ok()
}

fn main() {
    let opts = Options::parse();
    let Some(_lock) = single_instance() else { return };
    if let Err(e) = run(opts) {
        eprintln!("WhatsApp konnte nicht gestartet werden: {e}");
        std::process::exit(1);
    }
}

fn run(opts: Options) -> wry::Result<()> {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let diag_proxy = event_loop.create_proxy();
    let window = WindowBuilder::new()
        .with_title("WhatsApp")
        .with_inner_size(LogicalSize::new(WINDOW_W, WINDOW_H))
        .with_min_inner_size(LogicalSize::new(640.0, 480.0))
        .with_window_icon(window_icon())
        .build(&event_loop)
        .map_err(|e| wry::Error::Io(std::io::Error::other(e.to_string())))?;

    let data = data_dir();
    let _ = std::fs::create_dir_all(&data);
    let mut context = WebContext::new(Some(data));
    // No URL yet: WebKit's settings have to be set before WhatsApp's first request (see below).
    let builder = WebViewBuilder::new_with_web_context(&mut context)
        .with_user_agent(USER_AGENT)
        .with_navigation_handler(|url| {
            if is_internal(&url) {
                true
            } else {
                open_external(&url);
                false
            }
        })
        .with_new_window_req_handler(|url, _features| {
            if is_internal(&url) && !url.contains("web.whatsapp.com") {
                // files from WhatsApp's servers: let the download handler take them
                return NewWindowResponse::Allow;
            }
            open_external(&url);
            NewWindowResponse::Deny
        })
        .with_download_started_handler(|url, path| {
            *path = download_target(&url, path);
            true
        })
        .with_document_title_changed_handler(move |title| {
            let _ = proxy.send_event(UserEvent::Title(title));
        })
        // notifications, voice messages and calls need these; location stays off
        .with_permission_handler(|kind| match kind {
            PermissionKind::Notifications | PermissionKind::Microphone | PermissionKind::Camera => {
                PermissionResponse::Allow
            }
            _ => PermissionResponse::Default,
        });

    #[cfg(target_os = "linux")]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        let vbox = window.default_vbox().expect("GTK-Fensterbereich fehlt");
        builder.build_gtk(vbox)?
    };
    #[cfg(not(target_os = "linux"))]
    let webview = builder.build(&window)?;

    // WebKitGTK has built-in site-specific quirks; for whatsapp.com one of them presents the browser
    // as a Mac, so WhatsApp Web shows "WhatsApp für Mac herunterladen". With quirks off, the page
    // sees the Chrome-on-Linux user agent set above.
    #[cfg(target_os = "linux")]
    {
        use webkit2gtk::{SettingsExt, WebViewExt};
        use wry::WebViewExtUnix;
        if let Some(settings) = WebViewExt::settings(&webview.webview()) {
            settings.set_enable_site_specific_quirks(opts.site_quirks);
        }
    }
    #[cfg(not(target_os = "linux"))]
    let _ = opts.site_quirks;
    webview.load_url(URL)?;

    let started = std::time::Instant::now();
    let diagnose = opts.diagnose;
    let site_quirks = opts.site_quirks;
    let mut diagnosis_requested = false;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        let _keep_alive = (&webview, &context);

        if let Some(path) = &diagnose {
            let now = std::time::Instant::now();
            *control_flow = ControlFlow::WaitUntil(now + std::time::Duration::from_millis(500));
            if !diagnosis_requested && started.elapsed().as_secs() >= DIAGNOSE_AFTER_S {
                diagnosis_requested = true;
                let p = diag_proxy.clone();
                let _ = webview.evaluate_script_with_callback(DIAGNOSE_JS, move |res| {
                    let _ = p.send_event(UserEvent::Diagnosis(res));
                });
            }
            if started.elapsed().as_secs() >= DIAGNOSE_AFTER_S + 30 {
                let _ = std::fs::write(path, format!("{{\"siteQuirks\":{site_quirks},\"error\":\"no result\"}}"));
                *control_flow = ControlFlow::Exit;
            }
        }

        match event {
            Event::UserEvent(UserEvent::Title(t)) => {
                let t = t.trim();
                window.set_title(if t.is_empty() { "WhatsApp" } else { t });
            }
            Event::UserEvent(UserEvent::Diagnosis(res)) => {
                if let Some(path) = &diagnose {
                    let _ = std::fs::write(path, format!("{{\"siteQuirks\":{site_quirks},\"page\":{res}}}"));
                }
                *control_flow = ControlFlow::Exit;
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *control_flow = ControlFlow::Exit,
            _ => {}
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_whatsapp_inside() {
        assert!(is_internal("https://web.whatsapp.com/"));
        assert!(is_internal("https://mmg.whatsapp.net/v/t62/abc"));
        assert!(is_internal("blob:https://web.whatsapp.com/123"));
        assert!(!is_internal("https://example.org/whatsapp.com"));
        assert!(!is_internal("https://evilwhatsapp.com/"));
    }
}
