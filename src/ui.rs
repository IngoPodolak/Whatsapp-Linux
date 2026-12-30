//! The installer window. Its states, buttons and texts follow the decompiled
//! StoreInstaller.ViewModels.InstallViewModel (see MECHANICS.md, section 5):
//! SetViewState (RVA 65020), UpdateProgressText (RVA 68360), FormatDownloadDetails (RVA 69664),
//! HandleCompletedInstall (RVA 69744), HandleActionButtonClickAsync (RVA 67856),
//! get_ShowCloseConfirmation (RVA 68123), LaunchProductAsync (d__169), IncompatibilityReason.

use crate::installer::{self, InstallError, Step};
use crate::payload;
use crate::store::{self, StoreError, StoreInfo, Version};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

pub const WIDTH: f32 = 512.0;
pub const HEIGHT: f32 = 296.0;
const TITLE_BAR: f32 = 43.0;
const PAD_X: f32 = 21.0;
const PAD_Y: f32 = 22.0;
const BUTTON_W: f32 = 160.0;
const BUTTON_H: f32 = 32.0;
const LOGO: f32 = 64.0;

// ---- localized strings (de-DE block of StringResources.bin)
const S_RETRIEVING: &str = "Abrufen von Informationen aus dem Microsoft Store…";
const S_STARTING: &str = "Download wird gestartet…";
const S_DOWNLOADING: &str = "Wird heruntergeladen… ({0} %)";
const S_DOWNLOAD_DETAILS: &str = "{0} MB von {1} MB heruntergeladen";
const S_IN_PROGRESS: &str = "Wird installiert…";
const S_UP_TO_DATE: &str = "Die aktuelle Version ist installiert.";
const S_OPENING: &str = "{0} wird geöffnet...";
const S_OPENING_DETAILS: &str = "Wenn die App nicht automatisch geöffnet wird, wechseln Sie zum Startmenü, um sie zu öffnen.";
const S_CANNOT_OPEN: &str = "Die App konnte nicht geöffnet werden";
const S_OPEN_FROM_START: &str = "Wechseln Sie zum Startmenü, um es zu öffnen.";
const S_CLOSE_CONFIRM: &str = "Möchten Sie die Installation abbrechen?";
const B_INSTALL: &str = "Installieren";
const B_UPDATE: &str = "Aktualisieren";
const B_OPEN: &str = "Öffnen";
const B_INSTALLED: &str = "Installiert";
const B_RETRY: &str = "Erneut versuchen";
const B_CANCEL: &str = "Abbrechen";
const B_YES: &str = "Ja";
const B_NO: &str = "Nein";

/// InstallViewState, same order as the original enum (values 0..9).
/// RedirectToStore is kept for the rules; Linux has no Store to redirect to.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ViewState {
    Loading,
    ReadyToInstall,
    UpdateAvailable,
    Starting,
    InProgress,
    Installed,
    Incompatible,
    RedirectToStore,
    LaunchingApp,
    FailedToLaunch,
}

#[derive(Clone, Copy, PartialEq)]
enum Secondary {
    NetworkSettings,
}

/// IncompatibilityReason (.cctor): status, details, secondary action, retry allowed.
#[derive(Clone)]
struct Reason {
    status: &'static str,
    details: String,
    secondary: Option<(Secondary, &'static str)>,
    retry: bool,
}

impl Reason {
    fn none() -> Self {
        Reason { status: "", details: String::new(), secondary: None, retry: false }
    }
    fn device_offline() -> Self {
        Reason {
            status: "Sie scheinen offline zu sein",
            details: "Überprüfen Sie die Verbindung, und wiederholen Sie den Vorgang.".into(),
            secondary: Some((Secondary::NetworkSettings, "Netzwerkeinstellungen")),
            retry: true,
        }
    }
    fn generic_error(details: String) -> Self {
        Reason {
            status: "Da hat etwas nicht geklappt, und wir müssen es noch mal versuchen",
            details,
            secondary: None,
            retry: false,
        }
    }
    /// ErrorWpmInstallerError / Details; retry allowed (estimated for the Linux install path).
    fn install_failed() -> Self {
        Reason {
            status: "Die Installation konnte nicht abgeschlossen werden.",
            details: "Warten Sie einen Moment, und versuchen Sie es dann erneut.".into(),
            secondary: None,
            retry: true,
        }
    }
    /// ArchitectureNotSupported: this build only installs on Linux.
    fn not_supported() -> Self {
        Reason {
            status: "Diese App ist möglicherweise nicht mit Ihrem Gerät kompatibel",
            details: "Diese Version installiert WhatsApp unter Linux (RaidPool OS).".into(),
            secondary: None,
            retry: false,
        }
    }
}

enum Msg {
    Store(Result<StoreInfo, StoreError>),
    Step(Step),
    Done(Result<(), InstallError>),
}

struct Theme {
    bg: Color32,
    title_bar: Color32,
    text: Color32,
    text2: Color32,
    accent: Color32,
    on_accent: Color32,
    button: Color32,
    button_hover: Color32,
    border: Color32,
    track: Color32,
    shimmer_a: Color32,
    shimmer_b: Color32,
    close_hover: Color32,
}

impl Theme {
    fn light() -> Self {
        Self {
            bg: Color32::from_rgb(0xF3, 0xF3, 0xF3),
            title_bar: Color32::from_rgb(0xEE, 0xEE, 0xEE),
            text: Color32::from_rgb(0x1A, 0x1A, 0x1A),
            text2: Color32::from_rgb(0x61, 0x61, 0x61),
            accent: Color32::from_rgb(0x00, 0x5F, 0xB8),
            on_accent: Color32::WHITE,
            button: Color32::from_rgb(0xFB, 0xFB, 0xFB),
            button_hover: Color32::from_rgb(0xF6, 0xF6, 0xF6),
            border: Color32::from_rgb(0xE0, 0xE0, 0xE0),
            track: Color32::from_rgb(0x8A, 0x8A, 0x8A),
            shimmer_a: Color32::from_rgb(0xE6, 0xE6, 0xE6),
            shimmer_b: Color32::from_rgb(0xF9, 0xF9, 0xF9),
            close_hover: Color32::from_rgb(0xC4, 0x2B, 0x1C),
        }
    }
    fn dark() -> Self {
        Self {
            bg: Color32::from_rgb(0x20, 0x20, 0x20),
            title_bar: Color32::from_rgb(0x1C, 0x1C, 0x1C),
            text: Color32::WHITE,
            text2: Color32::from_rgb(0xC8, 0xC8, 0xC8),
            accent: Color32::from_rgb(0x60, 0xCD, 0xFF),
            on_accent: Color32::BLACK,
            button: Color32::from_rgb(0x2D, 0x2D, 0x2D),
            button_hover: Color32::from_rgb(0x32, 0x32, 0x32),
            border: Color32::from_rgb(0x3A, 0x3A, 0x3A),
            track: Color32::from_rgb(0x9A, 0x9A, 0x9A),
            shimmer_a: Color32::from_rgb(0x2E, 0x2E, 0x2E),
            shimmer_b: Color32::from_rgb(0x3C, 0x3C, 0x3C),
            close_hover: Color32::from_rgb(0xC4, 0x2B, 0x1C),
        }
    }
}

pub struct InstallerApp {
    state: ViewState,
    status: String,
    details: String,
    /// ProgressBar value, 0..1 (the original sets 1.0 for Installed and for the install phase).
    progress: f32,
    indeterminate: bool,
    reason: Reason,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    store: Option<StoreInfo>,
    pending_store: Option<Result<StoreInfo, StoreError>>,
    loading_since: Instant,
    installed: Option<Version>,
    auto_install: bool,
    cancel: Arc<AtomicBool>,
    confirm_close: bool,
    close_after_cancel: bool,
    started: Instant,
    screenshot: Option<PathBuf>,
    frames: u32,
    shot_requested: bool,
}

impl InstallerApp {
    pub fn new(screenshot: Option<PathBuf>) -> Self {
        let (tx, rx) = channel();
        let mut app = Self {
            state: ViewState::Loading,
            status: S_RETRIEVING.into(),
            details: String::new(),
            progress: 0.0,
            indeterminate: false,
            reason: Reason::none(),
            tx,
            rx,
            store: None,
            pending_store: None,
            loading_since: Instant::now(),
            installed: installer::read_inventory().and_then(|i| i.version()),
            // ExtendedInitAsync sets _autoInstall unless the age-rating check fails; Linux has no
            // such check, so the install starts by itself – but only where it can actually run.
            auto_install: cfg!(target_os = "linux"),
            cancel: Arc::new(AtomicBool::new(false)),
            confirm_close: false,
            close_after_cancel: false,
            started: Instant::now(),
            screenshot,
            frames: 0,
            shot_requested: false,
        };
        app.begin_loading();
        app
    }

    /// SetViewState: returns false when the state doesn't change; resets progress like the original
    /// (1.0 for Installed, else 0) and makes Starting/InProgress indeterminate.
    fn set_view_state(&mut self, state: ViewState, status: &str, details: &str) -> bool {
        if self.state == state {
            return false;
        }
        self.state = state;
        self.indeterminate = matches!(state, ViewState::Starting | ViewState::InProgress);
        self.progress = if state == ViewState::Installed { 1.0 } else { 0.0 };
        self.status = status.to_string();
        self.details = details.to_string();
        true
    }

    fn incompatible(&mut self, reason: Reason) {
        let (s, d) = (reason.status, reason.details.clone());
        self.reason = reason;
        self.state = ViewState::Loading; // force a change so texts always refresh
        self.set_view_state(ViewState::Incompatible, s, &d);
    }

    fn begin_loading(&mut self) {
        self.state = ViewState::Loading;
        self.status = S_RETRIEVING.into();
        self.details.clear();
        self.reason = Reason::none();
        self.loading_since = Instant::now();
        self.pending_store = None;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Store(store::fetch_latest()));
        });
    }

    /// After loading (at least MIN_LOADING_MS): installed + newer = UpdateAvailable, installed = Installed,
    /// otherwise ReadyToInstall (and start right away when autoInstall is set).
    fn finish_loading(&mut self, res: Result<StoreInfo, StoreError>) {
        match res {
            Ok(info) => {
                installer::record_check();
                let newer = self.installed.map(|v| info.version > v);
                let store_v = info.version;
                self.store = Some(info);
                match newer {
                    Some(true) => {
                        let d = format!("{} → {} (Version der Windows-App)", ver(self.installed), store_v);
                        self.set_view_state(ViewState::UpdateAvailable, "", &d);
                    }
                    Some(false) => {
                        let d = format!("Version {}", ver(self.installed));
                        self.set_view_state(ViewState::Installed, S_UP_TO_DATE, &d);
                    }
                    None => {
                        let d = format!("Aktuelle Windows-Version: {store_v}");
                        self.set_view_state(ViewState::ReadyToInstall, "", &d);
                        if self.auto_install {
                            self.start_install();
                        }
                    }
                }
            }
            Err(StoreError::Offline(_)) => self.incompatible(Reason::device_offline()),
            Err(StoreError::Other(e)) => self.incompatible(Reason::generic_error(e)),
        }
    }

    fn start_install(&mut self) {
        let Some(info) = self.store.clone() else {
            self.begin_loading();
            return;
        };
        if !cfg!(target_os = "linux") {
            self.incompatible(Reason::not_supported());
            return;
        }
        self.cancel.store(false, Ordering::SeqCst);
        self.set_view_state(ViewState::Starting, S_STARTING, "");
        let tx = self.tx.clone();
        let cancel = self.cancel.clone();
        std::thread::spawn(move || {
            let tx2 = tx.clone();
            let res = installer::install(
                &info,
                move |s| {
                    let _ = tx2.send(Msg::Step(s));
                },
                move || cancel.load(Ordering::SeqCst),
            );
            let _ = tx.send(Msg::Done(res));
        });
    }

    /// get_IsInstalling: Starting or InProgress.
    fn is_installing(&self) -> bool {
        matches!(self.state, ViewState::Starting | ViewState::InProgress)
    }

    /// UpdateProgressText: only while InProgress.
    fn update_progress_text(&mut self, step: Step) {
        if self.state == ViewState::Starting {
            self.set_view_state(ViewState::InProgress, S_STARTING, "");
        }
        if self.state != ViewState::InProgress {
            return;
        }
        let (status, details, progress, indeterminate) = match step {
            Step::Starting => (S_STARTING.to_string(), String::new(), self.progress, true),
            Step::Downloading { percent_complete, done, total } => {
                if percent_complete == 0.0 {
                    (S_STARTING.to_string(), String::new(), self.progress, true)
                } else {
                    let (frac, d) = download_progress(done, total);
                    let pct = (100.0 * frac).round() as i32;
                    (S_DOWNLOADING.replace("{0}", &pct.to_string()), d, frac as f32, false)
                }
            }
            Step::Installing => (S_IN_PROGRESS.to_string(), String::new(), 1.0, true),
        };
        self.status = status;
        self.details = details;
        self.progress = progress;
        self.indeterminate = indeterminate;
    }

    fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Store(res) => self.pending_store = Some(res),
                Msg::Step(s) => self.update_progress_text(s),
                Msg::Done(Ok(())) => self.handle_completed_install(ctx),
                Msg::Done(Err(InstallError::Cancelled)) => {
                    // cancelled: back to ReadyToInstall with empty texts
                    let ready = if self.installed.is_some() { ViewState::UpdateAvailable } else { ViewState::ReadyToInstall };
                    self.set_view_state(ready, "", "");
                    if self.close_after_cancel {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                Msg::Done(Err(InstallError::Offline(_))) => self.incompatible(Reason::device_offline()),
                Msg::Done(Err(InstallError::NotLinux)) => self.incompatible(Reason::not_supported()),
                Msg::Done(Err(InstallError::Failed(_))) => self.incompatible(Reason::install_failed()),
            }
        }
        if self.state == ViewState::Loading
            && self.loading_since.elapsed() >= Duration::from_millis(payload::MIN_LOADING_MS)
        {
            if let Some(res) = self.pending_store.take() {
                self.finish_loading(res);
            }
        }
    }

    /// HandleCompletedInstall: LaunchingApp ("… wird geöffnet...") and then LaunchProductAsync.
    fn handle_completed_install(&mut self, ctx: &egui::Context) {
        self.installed = self.store.as_ref().map(|s| s.version);
        let title = self.store.as_ref().map(|s| s.title.clone()).unwrap_or_else(|| payload::TITLE.into());
        self.set_view_state(ViewState::LaunchingApp, &S_OPENING.replace("{0}", &title), S_OPENING_DETAILS);
        self.launch_product(ctx);
    }

    /// LaunchProductAsync: success closes the window (exit 0); failure = FailedToLaunch.
    fn launch_product(&mut self, ctx: &egui::Context) {
        if installer::launch() {
            if self.screenshot.is_none() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        } else {
            self.state = ViewState::Loading;
            self.set_view_state(ViewState::FailedToLaunch, S_CANNOT_OPEN, S_OPEN_FROM_START);
        }
    }

    /// HandleActionButtonClickAsync.
    fn action_click(&mut self, ctx: &egui::Context) {
        match self.state {
            ViewState::ReadyToInstall | ViewState::UpdateAvailable => self.start_install(),
            ViewState::Starting | ViewState::InProgress => self.cancel.store(true, Ordering::SeqCst),
            ViewState::Installed => {
                let title = self.store.as_ref().map(|s| s.title.clone()).unwrap_or_else(|| payload::TITLE.into());
                self.set_view_state(ViewState::LaunchingApp, &S_OPENING.replace("{0}", &title), S_OPENING_DETAILS);
                self.launch_product(ctx);
            }
            ViewState::Incompatible => {
                if self.store.is_some() && self.reason.status == Reason::install_failed().status {
                    self.start_install()
                } else {
                    self.begin_loading()
                }
            }
            _ => {}
        }
    }

    /// The action button per state: (visible, text, primary appearance, enabled).
    fn action_button(&self) -> (bool, &'static str, bool, bool) {
        use ViewState::*;
        let hidden = matches!(self.state, Loading | RedirectToStore | LaunchingApp)
            || (self.state == Incompatible && !self.reason.retry)
            || (self.state == Installed && payload::PAYLOAD_AUTO_UPDATE);
        let text = match self.state {
            ReadyToInstall => B_INSTALL,
            UpdateAvailable => B_UPDATE,
            Installed => B_OPEN,
            Incompatible => B_RETRY,
            FailedToLaunch => B_INSTALLED,
            _ => B_CANCEL,
        };
        let primary = matches!(self.state, ReadyToInstall | UpdateAvailable | Installed | Incompatible);
        (!hidden, text, primary, self.state != FailedToLaunch)
    }
}

/// UpdateProgressText's download formula with FormatDownloadDetails:
/// fraction = bytes / size, text "{bytes/1 MiB:0.0} MB von {size/1 MiB:0.0} MB heruntergeladen".
/// The original also sets bytes to 1 when bytes + 1 == size and size > 1.
fn download_progress(done: u64, total: u64) -> (f64, String) {
    let mut bytes = done;
    if bytes + 1 == total && total > 1 {
        bytes = 1;
    }
    let frac = if total > 0 { bytes as f64 / total as f64 } else { 0.0 };
    let details = S_DOWNLOAD_DETAILS.replace("{0}", &mb(bytes)).replace("{1}", &mb(total));
    (frac, details)
}

fn ver(v: Option<Version>) -> String {
    v.map(|v| v.to_string()).unwrap_or_else(|| "–".into())
}

/// "0.0" with the German decimal comma.
fn mb(bytes: u64) -> String {
    format!("{:.1}", bytes as f64 / 1_048_576.0).replace('.', ",")
}

fn strong_text(p: &egui::Painter, pos: Pos2, text: &str, size: f32, color: Color32) -> Rect {
    let r = p.text(pos, Align2::LEFT_TOP, text, FontId::proportional(size), color);
    p.text(pos + Vec2::new(0.45, 0.0), Align2::LEFT_TOP, text, FontId::proportional(size), color);
    r
}

impl eframe::App for InstallerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let now = self.started.elapsed().as_secs_f64();
        self.poll(ctx);
        let t = if ctx.style().visuals.dark_mode { Theme::dark() } else { Theme::light() };

        // get_ShowCloseConfirmation: installing and not silent
        if ctx.input(|i| i.viewport().close_requested()) && self.is_installing() && !self.close_after_cancel {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm_close = true;
        }

        let mut action = false;
        let mut secondary: Option<Secondary> = None;
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(t.bg)).show(ctx, |ui| {
            let full = ui.max_rect();
            let p = ui.painter().clone();
            let o = full.min;

            // ---- title bar (CaptionHeight 43)
            let tb = Rect::from_min_size(o, Vec2::new(full.width(), TITLE_BAR));
            p.rect_filled(tb, CornerRadius::ZERO, t.title_bar);
            let drag = ui.interact(tb, ui.id().with("drag"), Sense::click_and_drag());
            if drag.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            draw_logo(&p, Rect::from_min_size(o + Vec2::new(PAD_X, 13.0), Vec2::splat(16.0)));
            p.text(
                o + Vec2::new(PAD_X + 16.0 + 12.0, TITLE_BAR / 2.0),
                Align2::LEFT_CENTER,
                "WhatsApp-Installer für Linux",
                FontId::proportional(12.0),
                t.text,
            );
            let close_r = Rect::from_min_size(Pos2::new(full.max.x - 46.0, o.y), Vec2::new(46.0, 32.0));
            let min_r = close_r.translate(Vec2::new(-46.0, 0.0));
            let cr = ui.interact(close_r, ui.id().with("close"), Sense::click());
            if cr.hovered() {
                p.rect_filled(close_r, CornerRadius::ZERO, t.close_hover);
            }
            let cc = if cr.hovered() { Color32::WHITE } else { t.text };
            let c = close_r.center();
            p.line_segment([c + Vec2::new(-5.0, -5.0), c + Vec2::new(5.0, 5.0)], Stroke::new(1.0_f32, cc));
            p.line_segment([c + Vec2::new(-5.0, 5.0), c + Vec2::new(5.0, -5.0)], Stroke::new(1.0_f32, cc));
            if cr.clicked() {
                if self.is_installing() {
                    self.confirm_close = true;
                } else {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            let mr = ui.interact(min_r, ui.id().with("min"), Sense::click());
            if mr.hovered() {
                p.rect_filled(min_r, CornerRadius::ZERO, t.button_hover);
            }
            let m = min_r.center();
            p.line_segment([m + Vec2::new(-5.0, 0.0), m + Vec2::new(5.0, 0.0)], Stroke::new(1.0_f32, t.text));
            if mr.clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }

            // ---- content (padding 21,22)
            let top = o.y + TITLE_BAR + PAD_Y;
            let logo_r = Rect::from_min_size(Pos2::new(o.x + PAD_X, top), Vec2::splat(LOGO));
            let tx = logo_r.max.x + 16.0;
            let text_w = full.max.x - PAD_X - tx;

            if self.state == ViewState::Loading {
                // LoadingAnimation: shimmer bars, 1 s cycle
                let phase = ((now % 1.0) as f32 * std::f32::consts::TAU).sin() * 0.5 + 0.5;
                let col = lerp(t.shimmer_a, t.shimmer_b, phase);
                p.rect_filled(logo_r, CornerRadius::same(6), col);
                for (w, y) in [(180.0, 4.0), (120.0, 34.0), (140.0, 58.0)] {
                    p.rect_filled(Rect::from_min_size(Pos2::new(tx, top + y), Vec2::new(w, 16.0)), CornerRadius::same(2), col);
                }
                p.rect_filled(Rect::from_min_size(Pos2::new(tx, top + 86.0), Vec2::new(220.0, 12.0)), CornerRadius::same(2), col);
                p.text(Pos2::new(tx, top + 110.0), Align2::LEFT_TOP, &self.status, FontId::proportional(12.0), t.text2);
                ctx.request_repaint();
            } else {
                draw_logo(&p, logo_r);
                let title = self.store.as_ref().map(|s| s.title.clone()).unwrap_or_else(|| payload::TITLE.into());
                let publisher = self.store.as_ref().map(|s| s.publisher.clone()).unwrap_or_else(|| payload::PUBLISHER.into());
                strong_text(&p, Pos2::new(tx, top - 2.0), &title, 20.0, t.text);
                p.text(Pos2::new(tx, top + 28.0), Align2::LEFT_TOP, &publisher, FontId::proportional(14.0), t.text2);
                let mut y = top + 60.0;
                if !self.status.is_empty() {
                    let g = ui.fonts(|f| f.layout(self.status.clone(), FontId::proportional(14.0), t.text, text_w));
                    let h = g.size().y;
                    p.galley(Pos2::new(tx, y), g.clone(), t.text);
                    p.galley(Pos2::new(tx + 0.45, y), g, t.text);
                    y += h + 8.0;
                }
                // ProgressVisibility: only Starting / InProgress
                if self.is_installing() {
                    let bar = Rect::from_min_size(Pos2::new(tx, y + 1.0), Vec2::new(text_w, 3.0));
                    if self.indeterminate {
                        draw_indeterminate(&p, bar, now, &t);
                        ctx.request_repaint();
                    } else {
                        p.rect_filled(Rect::from_center_size(bar.center(), Vec2::new(bar.width(), 1.0)), CornerRadius::ZERO, t.track);
                        let fill = Rect::from_min_size(bar.min, Vec2::new(bar.width() * self.progress.clamp(0.0, 1.0), 3.0));
                        p.rect_filled(fill, CornerRadius::same(2), t.accent);
                    }
                    y += 12.0;
                }
                if !self.details.is_empty() {
                    let g = ui.fonts(|f| f.layout(self.details.clone(), FontId::proportional(12.0), t.text2, text_w));
                    p.galley(Pos2::new(tx, y), g, t.text2);
                }
            }

            // ---- command area: age rating left, secondary + action button (160 wide) right
            let by = full.max.y - PAD_Y - BUTTON_H;
            let badge = Rect::from_min_size(Pos2::new(o.x + PAD_X, by + 4.0), Vec2::new(24.0, 24.0));
            p.rect_filled(badge, CornerRadius::same(3), Color32::from_rgb(0x1F, 0x8F, 0xD6));
            p.text(badge.center(), Align2::CENTER_CENTER, "12", FontId::proportional(12.0), Color32::WHITE);
            p.text(Pos2::new(badge.max.x + 8.0, badge.center().y), Align2::LEFT_CENTER, payload::AGE_RATING, FontId::proportional(12.0), t.text2);

            let mut x = full.max.x - PAD_X - BUTTON_W;
            let (visible, label, primary, enabled) = self.action_button();
            if visible {
                let r = Rect::from_min_size(Pos2::new(x, by), Vec2::new(BUTTON_W, BUTTON_H));
                if button(ui, &p, r, label, primary, enabled, &t) && !self.confirm_close {
                    action = true;
                }
            }
            x -= BUTTON_W + 16.0;
            // SecondaryActionVisibility: only Incompatible with a secondary action
            if self.state == ViewState::Incompatible {
                if let Some((kind, label)) = self.reason.secondary {
                    let r = Rect::from_min_size(Pos2::new(x, by), Vec2::new(BUTTON_W, BUTTON_H));
                    if button(ui, &p, r, label, false, true, &t) && !self.confirm_close {
                        secondary = Some(kind);
                    }
                }
            }

            // ---- "Möchten Sie die Installation abbrechen?"
            if self.confirm_close {
                p.rect_filled(full, CornerRadius::ZERO, Color32::from_black_alpha(110));
                let d = Rect::from_center_size(full.center(), Vec2::new(380.0, 150.0));
                p.rect(d, CornerRadius::same(8), t.bg, Stroke::new(1.0_f32, t.border), egui::StrokeKind::Inside);
                strong_text(&p, d.min + Vec2::new(24.0, 24.0), S_CLOSE_CONFIRM, 14.0, t.text);
                let yes = Rect::from_min_size(Pos2::new(d.min.x + 24.0, d.max.y - 24.0 - BUTTON_H), Vec2::new(158.0, BUTTON_H));
                let no = yes.translate(Vec2::new(158.0 + 16.0, 0.0));
                if button(ui, &p, yes, B_YES, true, true, &t) {
                    self.confirm_close = false;
                    self.close_after_cancel = true;
                    self.cancel.store(true, Ordering::SeqCst);
                    if !self.is_installing() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                if button(ui, &p, no, B_NO, false, true, &t) {
                    self.confirm_close = false;
                }
            }
        });

        if action {
            self.action_click(ctx);
        }
        if let Some(Secondary::NetworkSettings) = secondary {
            installer::open_network_settings();
        }
        if self.state == ViewState::Loading || self.is_installing() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }

        // --screenshot: draw ~120 frames, save the picture, exit
        if let Some(path) = self.screenshot.clone() {
            self.frames += 1;
            ctx.request_repaint();
            let shot = ctx.input(|i| {
                i.raw.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(img) = shot {
                save_png(&img, &path);
                std::process::exit(0);
            }
            if self.frames >= 120 && !self.shot_requested {
                self.shot_requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
            if self.frames > 600 {
                eprintln!("Bildschirmfoto kam nicht an");
                std::process::exit(1);
            }
        }
    }
}

fn save_png(img: &egui::ColorImage, path: &PathBuf) {
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let [w, h] = img.size;
    let mut buf = image::RgbaImage::new(w as u32, h as u32);
    for (i, px) in img.pixels.iter().enumerate() {
        let [r, g, b, a] = px.to_srgba_unmultiplied();
        buf.put_pixel((i % w) as u32, (i / w) as u32, image::Rgba([r, g, b, a]));
    }
    if let Err(e) = buf.save_with_format(path, image::ImageFormat::Png) {
        eprintln!("PNG konnte nicht gespeichert werden: {e}");
    }
}

fn lerp(a: Color32, b: Color32, f: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

fn draw_indeterminate(p: &egui::Painter, bar: Rect, now: f64, t: &Theme) {
    let seg = bar.width() * 0.35;
    let pos = ((now % 1.6) / 1.6) as f32 * (bar.width() + seg) - seg;
    let x0 = (bar.min.x + pos).max(bar.min.x);
    let x1 = (bar.min.x + pos + seg).min(bar.max.x);
    if x1 > x0 {
        p.rect_filled(Rect::from_min_max(Pos2::new(x0, bar.min.y), Pos2::new(x1, bar.max.y)), CornerRadius::same(2), t.accent);
    }
}

/// Neutral placeholder logo: green rounded tile with a white speech bubble.
fn draw_logo(p: &egui::Painter, r: Rect) {
    let s = r.width();
    p.rect_filled(r, CornerRadius::same((s * 0.18) as u8), Color32::from_rgb(0x25, 0xD3, 0x66));
    let c = r.center() + Vec2::new(0.0, -s * 0.03);
    let rad = s * 0.27;
    p.circle_stroke(c, rad, Stroke::new((s * 0.07).max(1.2), Color32::WHITE));
    let tail = vec![
        c + Vec2::new(-rad * 0.75, rad * 0.55),
        c + Vec2::new(-rad * 1.05, rad * 1.15),
        c + Vec2::new(-rad * 0.2, rad * 0.95),
    ];
    p.add(egui::Shape::convex_polygon(tail, Color32::WHITE, Stroke::NONE));
}

#[allow(clippy::too_many_arguments)]
fn button(ui: &mut egui::Ui, p: &egui::Painter, r: Rect, label: &str, accent: bool, enabled: bool, t: &Theme) -> bool {
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let resp = ui.interact(r, ui.id().with(("btn", label)), sense);
    let hover = enabled && resp.hovered();
    let (fill, text, stroke) = if accent {
        let f = if hover { t.accent.gamma_multiply(0.9) } else { t.accent };
        (f, t.on_accent, Stroke::NONE)
    } else {
        let f = if hover { t.button_hover } else { t.button };
        (f, t.text, Stroke::new(1.0_f32, t.border))
    };
    let text = if enabled { text } else { t.text2.gamma_multiply(0.6) };
    p.rect(r, CornerRadius::same(4), fill, stroke, egui::StrokeKind::Inside);
    p.text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(14.0), text);
    if hover {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    enabled && resp.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn download_text_matches_original_formula() {
        let (f, d) = download_progress(5 * 1_048_576, 10 * 1_048_576);
        assert_eq!(f, 0.5);
        assert_eq!(d, "5,0 MB von 10,0 MB heruntergeladen");
        // the original's edge case: one byte short of the end shows 1 byte
        let (f2, _) = download_progress(99, 100);
        assert_eq!(f2, 0.01);
    }
}
