#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

// Discord Phoenix Launcher - classic cyberpunk control surface for switching between the
// Phoenix and Legacy Discord clients. All detection and file operations run
// on one background worker; the UI only shows the active version, actionable
// notices, and the activity log.

mod backend;
mod platform;

use std::f32::consts::TAU;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};

use gpui_kit::base::{Scrollbar, ScrollbarMode};
use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, IconName, Sizable};
use gpui_kit::prelude::*;
use gpui_kit::*;

use backend::{Env, Gate, OpOutcome, PluginTarget, Status, UpdateEvent};

#[cfg(target_os = "windows")]
use windows_sys::core::BOOL;
#[cfg(target_os = "windows")]
use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
#[cfg(target_os = "windows")]
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
#[cfg(target_os = "windows")]
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, EnumWindows, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, HICON, ICON_BIG, ICON_SMALL, IsWindowVisible, SendMessageW,
    WM_SETICON,
};

// ---------------------------------------------------------------------------
// Palette
// ---------------------------------------------------------------------------
const BG: u32 = 0x07090D;
const PANEL: u32 = 0x0D1219;
const LINE: u32 = 0x1E2A38;
const CARD_2: u32 = 0x141C26;
const TRACK: u32 = 0x0A0F15;
const BORDER: u32 = 0x1E2A38;
const TEXT: u32 = 0xE8EEF4;
const MUTED: u32 = 0x9DAEBF;
const DIM: u32 = 0x66788C;
const ACCENT: u32 = 0xFFA13D;
const ACCENT_HOT: u32 = 0xFFBE73;
const ACCENT_DARK: u32 = 0xC26A12;
const OK: u32 = 0x3FD68C;
const WARN: u32 = 0xFFB454;
const ERR: u32 = 0xFF5A73;
const WHITE: u32 = 0xFFFFFF;

// Credit shown in the footer of the main page.
const DEV_NAME: &str = "GHOST";
const DEV_URL: &str = "https://github.com/punisher-303";

// Startup splash timing, in seconds from app start.
const SPLASH_MIN: f64 = 0.85;
const SPLASH_FADE: f64 = 0.42;

// GHOST mark: a ghost silhouette in a 100x110 design box, centered on the
// origin box center. The two eyes are cut out in the surface color.
const GHOST_EYES: [(f32, f32); 2] = [(35.0, 46.0), (65.0, 46.0)];

// ---------------------------------------------------------------------------
// Color helpers
// ---------------------------------------------------------------------------
fn c(hex: u32) -> Rgba {
    rgb(hex)
}

fn ca(hex: u32, a: u8) -> Rgba {
    Rgba {
        a: a as f32 / 255.0,
        ..rgb(hex)
    }
}

/// Scale an existing color's alpha, for fade-in/out overlays.
fn fade(color: Rgba, mul: f32) -> Rgba {
    Rgba {
        a: (color.a * mul).clamp(0.0, 1.0),
        ..color
    }
}

fn smoothstep(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp_rgba(a: Rgba, b: Rgba, t: f32) -> Rgba {
    let t = t.clamp(0.0, 1.0);
    Rgba {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn lerp_color(a: u32, b: u32, t: f32) -> Rgba {
    lerp_rgba(c(a), c(b), t)
}

fn configure_theme(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        theme.background = c(BG).into();
        theme.foreground = c(TEXT).into();
        theme.border = c(BORDER).into();
        theme.primary = c(ACCENT).into();
        theme.primary_foreground = c(WHITE).into();
        theme.primary_hover = c(ACCENT_HOT).into();
        theme.primary_active = c(ACCENT_DARK).into();
        theme.muted = c(CARD_2).into();
        theme.muted_foreground = c(DIM).into();
        theme.input = c(BORDER).into();
        theme.accent = c(ACCENT).into();
        theme.accent_foreground = c(WHITE).into();
        theme.secondary_foreground = c(TEXT).into();
        theme.button_primary = c(ACCENT).into();
        theme.button_primary_hover = c(ACCENT_HOT).into();
        theme.button_primary_active = c(ACCENT_DARK).into();
        theme.button_primary_foreground = c(WHITE).into();
        theme.danger = c(ACCENT).into();
        theme.ring = c(ACCENT).into();
        theme.title_bar = c(BG).into();
        theme.title_bar_border = c(BORDER).into();
        theme.window_border = c(BORDER).into();
        theme.radius = px(12.);
        theme.radius_lg = px(16.);
        theme.shadow = false;
        theme.focus_ring = false;
        theme.font_family = platform::UI_FONT.into();
        theme.mono_font_family = platform::MONO_FONT.into();
    });
}

// ---------------------------------------------------------------------------
// Worker protocol
// ---------------------------------------------------------------------------
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Legacy,
    Phoenix,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NoticeLevel {
    Err,
    Warn,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tone {
    Ok,
    Info,
    Warn,
    Err,
    Busy,
}

fn tone_color(tone: Tone) -> u32 {
    match tone {
        Tone::Ok | Tone::Info | Tone::Busy => 0xE8EEF4,
        Tone::Warn => 0xFFD08A,
        Tone::Err => 0xFF9AA8,
    }
}

fn tone_dot(tone: Tone) -> u32 {
    match tone {
        Tone::Ok => OK,
        Tone::Info => 0x6D8296,
        Tone::Warn => WARN,
        Tone::Err => ERR,
        Tone::Busy => ACCENT,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LogTag {
    Info,
    Action,
    Ok,
    Warn,
    Err,
}

impl LogTag {
    fn color(self) -> u32 {
        match self {
            LogTag::Info => 0x5C7389,
            LogTag::Action => 0x9DAEBF,
            LogTag::Ok => OK,
            LogTag::Warn => WARN,
            LogTag::Err => ERR,
        }
    }

    fn text_color(self) -> u32 {
        match self {
            LogTag::Info => 0xD3DDE8,
            LogTag::Action => 0xF0F4F8,
            LogTag::Ok => 0x93E6BF,
            LogTag::Warn => 0xFFD49A,
            LogTag::Err => 0xFFA3AF,
        }
    }
}

enum Cmd {
    Launch(Mode),
    InstallEquicord(Mode),
}

enum Event {
    Status(Status),
    Log(LogTag, String),
    Progress { fraction: f32, text: String },
    Done,
    Notice { text: String, level: NoticeLevel },
    Update(UpdateEvent),
}

fn running_pids(status: &Status, mode: Mode) -> Vec<u32> {
    let list = match mode {
        Mode::Phoenix => &status.session.phoenix,
        Mode::Legacy => &status.session.legacy,
    };
    let mut pids: Vec<u32> = list.iter().map(|(pid, _, _)| *pid).collect();
    pids.sort_unstable();
    pids.dedup();
    pids
}

#[derive(Default)]
struct Running {
    phoenix: Vec<u32>,
    legacy: Vec<u32>,
}

impl Running {
    fn snapshot(status: &Status) -> Self {
        Self {
            phoenix: running_pids(status, Mode::Phoenix),
            legacy: running_pids(status, Mode::Legacy),
        }
    }
}

fn status_issue(status: &Status) -> Option<&'static str> {
    if !status.ok {
        return None;
    }
    match status.gate {
        Gate::Patched(1) | Gate::Native => {
            if !status.distribution_phoenix {
                Some("Launcher mismatch — Launch to repair")
            } else if status.handoff_present {
                Some("Stale handoff — Launch to repair")
            } else {
                None
            }
        }
        Gate::Patched(_) => Some("Patch incomplete — Launch to repair"),
        Gate::Original => {
            if status.distribution_phoenix {
                Some("Launcher mismatch — Launch to repair")
            } else {
                None
            }
        }
        Gate::Unknown => {
            if status.backup_present {
                Some("Unrecognized version — select Legacy and Launch to repair")
            } else {
                Some("Unrecognized client version")
            }
        }
    }
}

/// Initial switch position for the first status snapshot. After this the
/// user's own selection wins until they move it again.
fn initial_mode(status: &Status) -> Option<Mode> {
    if !status.ok {
        let missing = status
            .error
            .as_deref()
            .map(|err| err.to_ascii_lowercase().contains("no phoenix-"))
            .unwrap_or(false);
        return missing.then_some(Mode::Phoenix);
    }
    match status.gate {
        Gate::Patched(_) | Gate::Native => Some(Mode::Phoenix),
        Gate::Original => Some(Mode::Legacy),
        Gate::Unknown => Some(if status.backup_present {
            Mode::Legacy
        } else {
            Mode::Phoenix
        }),
    }
}

fn emit(ev_tx: &Sender<Event>, ev: Event) {
    let _ = ev_tx.send(ev);
}

/// Map raw backend outcome lines into user-facing activity entries. Returns
/// `None` for technical lines that should stay hidden.
fn humanize_outcome_line(line: &str) -> Option<(LogTag, String)> {
    let line = line.trim();
    if line.starts_with("[!] ") {
        let raw = line.strip_prefix("[!] ").unwrap_or(line);
        let raw = raw.strip_prefix("launcher: ").unwrap_or(raw);
        return Some((LogTag::Err, backend::friendly_error(raw)));
    }
    if let Some(rest) = line.strip_prefix("[+] installed phoenix-") {
        return Some((LogTag::Ok, format!("Phoenix {rest} installed")));
    }
    if let Some(rest) = line.strip_prefix("[+] updated phoenix-") {
        return Some((LogTag::Ok, format!("Phoenix updated · {rest}")));
    }
    if let Some(rest) = line.strip_prefix("[=] Phoenix up to date (phoenix-") {
        return Some((
            LogTag::Info,
            format!("Phoenix up to date · {}", rest.trim_end_matches(')')),
        ));
    }
    if line.starts_with("[*] backing up") {
        return Some((LogTag::Info, "Backing up original client…".to_owned()));
    }
    if line.starts_with("[*] backup complete") {
        return Some((LogTag::Ok, "Original backed up".to_owned()));
    }
    if line.starts_with("[+] patched startup check") {
        return Some((LogTag::Ok, "Client patched".to_owned()));
    }
    if line.starts_with("[+] startup check verified") {
        return Some((LogTag::Ok, "Patch verified".to_owned()));
    }
    if line.starts_with("[+] repaired Equicord") {
        return Some((LogTag::Ok, "Equicord loader repaired".to_owned()));
    }
    if let Some(rest) = line.strip_prefix("[+] native client verified on ") {
        return Some((LogTag::Ok, format!("Client verified · {rest}")));
    }
    if line.starts_with("[*] backed up ") {
        return None;
    }
    if line.starts_with("[+] new bytes:") || line.starts_with("[+] backup kept at:") {
        return None;
    }
    if line.starts_with("[+] removed stale") {
        return Some((LogTag::Ok, "Stale handoff cleared".to_owned()));
    }
    if line.contains("launcher_settings.toml -> distribution = \"phoenix\"") {
        return Some((LogTag::Ok, "Launcher set to Phoenix".to_owned()));
    }
    if line.starts_with("[+] restored ") && line.contains("launcher_settings.toml") {
        return Some((LogTag::Ok, "Launcher set to Legacy".to_owned()));
    }
    if line.contains("launcher_settings.toml -> distribution = \"app\"") {
        return Some((LogTag::Ok, "Launcher set to Legacy".to_owned()));
    }
    if line.starts_with("[*] restoring original") {
        return Some((LogTag::Info, "Restoring Legacy client…".to_owned()));
    }
    if line.starts_with("[*] restored sha256") {
        return None;
    }
    if line.starts_with("[+] original Discord.exe restored") {
        return Some((LogTag::Ok, "Legacy client restored".to_owned()));
    }
    if line.starts_with("[+] launched Phoenix") {
        return Some((LogTag::Ok, "Phoenix launched".to_owned()));
    }
    if line.starts_with("[+] launched Legacy") {
        return Some((LogTag::Ok, "Legacy launched".to_owned()));
    }
    if line.starts_with("[*] note:") || line.starts_with("[=]") {
        return None;
    }
    None
}

fn finish_outcome(ev_tx: &Sender<Event>, outcome: &OpOutcome) {
    let mut visible = 0usize;
    let mut first_error: Option<String> = None;
    for line in &outcome.lines {
        if let Some((tag, text)) = humanize_outcome_line(line) {
            if tag == LogTag::Err && first_error.is_none() {
                first_error = Some(text.clone());
            }
            emit(ev_tx, Event::Log(tag, text));
            visible += 1;
        }
    }
    if outcome.ok && visible == 0 {
        emit(ev_tx, Event::Log(LogTag::Info, "Already up to date".to_owned()));
    }
    if let Some(err) = first_error {
        let level = if err == "Close Phoenix, then try again" {
            NoticeLevel::Warn
        } else {
            NoticeLevel::Err
        };
        emit(ev_tx, Event::Notice { text: err, level });
    } else if !outcome.ok {
        emit(ev_tx, Event::Log(LogTag::Err, "Operation failed".to_owned()));
        emit(
            ev_tx,
            Event::Notice {
                text: "Operation failed".to_owned(),
                level: NoticeLevel::Err,
            },
        );
    }
}

/// Runs the Phoenix launch on the worker while streaming throttled progress
/// events to the UI. Every changed stage stays on screen for at least 130 ms;
/// same-stage updates (backup percent) are capped at one per 45 ms.
fn run_phoenix_with_progress(
    env: &Env,
    ev_tx: &Sender<Event>,
    work: fn(&Env, &mut dyn FnMut(f32, String)) -> OpOutcome,
) -> OpOutcome {
    const STAGE_MIN_SHOW: Duration = Duration::from_millis(130);
    const SAME_STAGE_INTERVAL: Duration = Duration::from_millis(45);
    let mut last_emit: Option<(String, Instant)> = None;
    let mut progress = |fraction: f32, text: String| {
        let stage = text.split('…').next().unwrap_or(&text).trim().to_owned();
        let now = Instant::now();
        if let Some((prev_stage, prev_at)) = &last_emit {
            if *prev_stage != stage {
                let shown = now.duration_since(*prev_at);
                if shown < STAGE_MIN_SHOW {
                    std::thread::sleep(STAGE_MIN_SHOW - shown);
                }
            } else if now.duration_since(*prev_at) < SAME_STAGE_INTERVAL {
                return;
            }
        }
        emit(
            ev_tx,
            Event::Progress {
                fraction: fraction.clamp(0.0, 1.0),
                text: text.clone(),
            },
        );
        last_emit = Some((stage, Instant::now()));
    };
    work(env, &mut progress)
}

fn launch_phoenix_with_progress(env: &Env, ev_tx: &Sender<Event>) -> OpOutcome {
    run_phoenix_with_progress(env, ev_tx, backend::launch_phoenix)
}

fn launch_legacy_with_progress(env: &Env, ev_tx: &Sender<Event>) -> OpOutcome {
    run_phoenix_with_progress(env, ev_tx, backend::launch_legacy)
}

fn handle_command(
    env: &Env,
    ev_tx: &Sender<Event>,
    cmd: Cmd,
    status: &mut Status,
    prev: &mut Running,
) {
    match cmd {
        Cmd::Launch(mode) => {
            emit(
                ev_tx,
                Event::Log(
                    LogTag::Action,
                    match mode {
                        Mode::Phoenix => "Launching Phoenix…".to_owned(),
                        Mode::Legacy => "Launching Legacy…".to_owned(),
                    },
                ),
            );
            let outcome = match mode {
                Mode::Phoenix => launch_phoenix_with_progress(env, ev_tx),
                Mode::Legacy => launch_legacy_with_progress(env, ev_tx),
            };
            let launched_pid = outcome.lines.iter().find_map(|line| {
                line.strip_prefix("[+] launched Phoenix detached (pid ")
                    .or_else(|| line.strip_prefix("[+] launched Legacy detached (pid "))
                    .and_then(|rest| rest.strip_suffix(')'))
                    .and_then(|num| num.parse::<u32>().ok())
            });
            finish_outcome(ev_tx, &outcome);
            let mut fresh = backend::load_status(env);
            if outcome.ok {
                if let Some(pid) = launched_pid {
                    let is_running = |st: &Status| match mode {
                        Mode::Phoenix => running_pids(st, Mode::Phoenix).contains(&pid),
                        Mode::Legacy => !st.session.legacy.is_empty(),
                    };
                    let mut running = is_running(&fresh);
                    if !running {
                        for _ in 0..6 {
                            std::thread::sleep(Duration::from_millis(120));
                            fresh = backend::load_status(env);
                            if is_running(&fresh) {
                                running = true;
                                break;
                            }
                        }
                    }
                    let already_running = match mode {
                        Mode::Phoenix => prev.phoenix.contains(&pid),
                        Mode::Legacy => !prev.legacy.is_empty(),
                    };
                    if running && !already_running {
                        match mode {
                            Mode::Phoenix => emit(
                                ev_tx,
                                Event::Log(LogTag::Ok, format!("Phoenix started · PID {pid}")),
                            ),
                            Mode::Legacy => emit(
                                ev_tx,
                                Event::Log(LogTag::Ok, "Legacy started".to_owned()),
                            ),
                        }
                    }
                }
            }
            *prev = Running::snapshot(&fresh);
            *status = fresh.clone();
            emit(ev_tx, Event::Status(fresh));
            emit(ev_tx, Event::Done);
        }
        Cmd::InstallEquicord(mode) => {
            let target = match mode {
                Mode::Phoenix => PluginTarget::Phoenix,
                Mode::Legacy => PluginTarget::Legacy,
            };
            emit(
                ev_tx,
                Event::Log(
                    LogTag::Action,
                    format!("Installing Equicord for {}…", target.display_name()),
                ),
            );
            let mut progress = |fraction: f32, text: String| {
                emit(
                    ev_tx,
                    Event::Progress {
                        fraction: fraction.clamp(0.0, 1.0),
                        text,
                    },
                );
            };
            match backend::install_equicord(env, target, &mut progress) {
                Ok(lines) => {
                    for line in lines {
                        emit(ev_tx, Event::Log(LogTag::Ok, line));
                    }
                    emit(
                        ev_tx,
                        Event::Log(
                            LogTag::Ok,
                            format!(
                                "Equicord installed for {} — start {} to load plugins",
                                target.display_name(),
                                target.display_name()
                            ),
                        ),
                    );
                }
                Err(err) => {
                    emit(
                        ev_tx,
                        Event::Log(
                            LogTag::Err,
                            format!("Equicord install failed: {err}"),
                        ),
                    );
                    emit(
                        ev_tx,
                        Event::Notice {
                            text: "Equicord install failed".to_owned(),
                            level: NoticeLevel::Err,
                        },
                    );
                }
            }
            let fresh = backend::load_status(env);
            *prev = Running::snapshot(&fresh);
            *status = fresh.clone();
            emit(ev_tx, Event::Status(fresh));
            emit(ev_tx, Event::Done);
        }
    }
}

fn worker_loop(env: Env, cmd_rx: Receiver<Cmd>, ev_tx: Sender<Event>) {
    let mut status = backend::load_status(&env);
    let mut prev = Running::snapshot(&status);
    let mut last_error_logged: Option<String> = None;

    if !status.ok {
        if let Some(err) = &status.error {
            emit(
                &ev_tx,
                Event::Log(LogTag::Err, backend::friendly_error(err)),
            );
            last_error_logged = Some(err.clone());
        }
    } else {
        let phoenix_running = !prev.phoenix.is_empty();
        let legacy_running = !prev.legacy.is_empty();
        if phoenix_running {
            for pid in &prev.phoenix {
                emit(
                    &ev_tx,
                    Event::Log(LogTag::Ok, format!("Phoenix running · PID {pid}")),
                );
            }
        }
        if legacy_running {
            emit(&ev_tx, Event::Log(LogTag::Info, "Legacy running".to_owned()));
        }
        if !phoenix_running && !legacy_running {
            match status.gate {
                Gate::Patched(1) | Gate::Native
                    if status.distribution_phoenix && !status.handoff_present =>
                {
                    emit(&ev_tx, Event::Log(LogTag::Info, "Phoenix active".to_owned()));
                }
                Gate::Original if !status.distribution_phoenix => {
                    emit(&ev_tx, Event::Log(LogTag::Info, "Legacy active".to_owned()));
                }
                _ => {}
            }
        }
    }
    let mut last_issue = status_issue(&status);
    if let Some(issue) = last_issue {
        emit(&ev_tx, Event::Log(LogTag::Warn, issue.to_owned()));
    }
    emit(&ev_tx, Event::Status(status.clone()));

    let poll_every = Duration::from_millis(800);
    let mut last_poll = Instant::now();
    loop {
        let wait = poll_every.saturating_sub(last_poll.elapsed());
        match cmd_rx.recv_timeout(wait) {
            Ok(cmd) => {
                handle_command(&env, &ev_tx, cmd, &mut status, &mut prev);
                last_poll = Instant::now();
                loop {
                    match cmd_rx.try_recv() {
                        Ok(next) => {
                            handle_command(&env, &ev_tx, next, &mut status, &mut prev);
                            last_poll = Instant::now();
                        }
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => return,
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                last_poll = Instant::now();
                let fresh = backend::load_status(&env);
                let now = Running::snapshot(&fresh);
                for pid in &now.phoenix {
                    if !prev.phoenix.contains(pid) {
                        emit(
                            &ev_tx,
                            Event::Log(LogTag::Ok, format!("Phoenix started · PID {pid}")),
                        );
                    }
                }
                if prev.phoenix.iter().any(|p| !now.phoenix.contains(p)) {
                    emit(&ev_tx, Event::Log(LogTag::Info, "Phoenix closed".to_owned()));
                }
                if prev.legacy.is_empty() && !now.legacy.is_empty() {
                    emit(&ev_tx, Event::Log(LogTag::Ok, "Legacy started".to_owned()));
                }
                if !prev.legacy.is_empty() && now.legacy.is_empty() {
                    emit(&ev_tx, Event::Log(LogTag::Info, "Legacy closed".to_owned()));
                }
                prev = now;
                if !fresh.ok {
                    if let Some(err) = &fresh.error {
                        if last_error_logged.as_deref() != Some(err.as_str()) {
                            emit(
                                &ev_tx,
                                Event::Log(LogTag::Err, backend::friendly_error(err)),
                            );
                            last_error_logged = Some(err.clone());
                        }
                    }
                } else {
                    last_error_logged = None;
                }
                let issue = status_issue(&fresh);
                if issue != last_issue {
                    if let Some(msg) = issue {
                        emit(&ev_tx, Event::Log(LogTag::Warn, msg.to_owned()));
                    }
                    last_issue = issue;
                }
                status = fresh.clone();
                emit(&ev_tx, Event::Status(fresh));
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

// ---------------------------------------------------------------------------
// Tweening / app state
// ---------------------------------------------------------------------------
#[derive(Clone, Copy, Default)]
struct Tween {
    from: f32,
    to: f32,
    start: f64,
    duration: f64,
    value: f32,
}

impl Tween {
    fn retarget(&mut self, target: f32, now: f64, duration: f64) {
        if (self.to - target).abs() > f32::EPSILON {
            self.from = self.value;
            self.to = target;
            self.start = now;
            self.duration = duration;
        }
    }

    fn snap(&mut self, target: f32) {
        self.from = target;
        self.to = target;
        self.start = 0.0;
        self.duration = 0.0;
        self.value = target;
    }

    fn update(&mut self, now: f64) {
        if self.duration <= 0.0 {
            self.value = self.to;
            return;
        }
        let k = ((now - self.start) / self.duration).clamp(0.0, 1.0) as f32;
        self.value = self.from + (self.to - self.from) * k;
        if k >= 1.0 {
            self.value = self.to;
        }
    }

    fn animating(&self, now: f64) -> bool {
        (self.to - self.from).abs() > f32::EPSILON && now < self.start + self.duration
    }
}

struct Notice {
    text: String,
    level: NoticeLevel,
    until: f64,
}

/// Launcher self-update state shown in the update strip.
#[derive(Clone, PartialEq)]
enum UpdateState {
    Idle,
    Downloading { version: String, fraction: f32 },
    Ready { version: String },
}

struct LogEntry {
    time: String,
    text: String,
    tag: LogTag,
}

struct StatusLine {
    text: String,
    tone: Tone,
    pulse: bool,
}

/// Opacity inputs for the startup splash on a given frame.
struct SplashFrame {
    bg: f32,
    content: f32,
}

struct PhoenixLauncherApp {
    env: Env,
    status: Status,
    loaded: bool,
    loaded_at: Option<f64>,
    splash_done: bool,
    log: Vec<LogEntry>,
    busy: bool,
    busy_text: Option<String>,
    busy_progress: Option<f32>,
    notice: Option<Notice>,
    cmd_tx: Sender<Cmd>,
    ev_rx: Receiver<Event>,
    ev_tx: Sender<Event>,
    start: Instant,
    launch_hovered: bool,
    launch_down: bool,
    discord_hovered: bool,
    discord_down: bool,
    patch_hovered: bool,
    patch_down: bool,
    plugin_available: bool,
    equicord_installed: bool,
    plugin_refresh_at: f64,
    update_state: UpdateState,
    preferred_mode: Option<Mode>,
    switch_hover_half: Option<Mode>,
    log_scroll: ScrollHandle,
    thumb_tween: Tween,
    vis_tween: Tween,
    launch_hover_tween: Tween,
    discord_hover_tween: Tween,
    patch_hover_tween: Tween,
    progress_tween: Tween,
    update_tween: Tween,
}

fn placeholder_status() -> Status {
    Status {
        ok: false,
        error: None,
        exe: None,
        build_name: String::new(),
        size_mb: 0.0,
        gate: Gate::Unknown,
        head_hex: String::new(),
        gate_offset: 0,
        backup_present: false,
        backup_sha: None,
        distribution_phoenix: false,
        handoff_present: false,
        session: backend::SessionInfo::default(),
    }
}

impl PhoenixLauncherApp {
    fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let env = Env::detect();
        let (cmd_tx, cmd_rx) = mpsc::channel::<Cmd>();
        let (ev_tx, ev_rx) = mpsc::channel::<Event>();
        let ui_ev_tx = ev_tx.clone();
        {
            let worker_env = env.clone();
            std::thread::spawn(move || worker_loop(worker_env, cmd_rx, ev_tx));
        }
        {
            // Check for a launcher update shortly after start, download it in
            // the background, and report progress through the event channel.
            let update_tx = ui_ev_tx.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(1200));
                let emit_update = |ev: UpdateEvent| {
                    let _ = update_tx.send(Event::Update(ev));
                };
                match backend::check_and_download_launcher_update(&emit_update) {
                    Ok(true) => {}
                    Ok(false) => {
                        let _ = update_tx.send(Event::Log(
                            LogTag::Info,
                            format!(
                                "Launcher is up to date (v{})",
                                backend::LAUNCHER_VERSION
                            ),
                        ));
                    }
                    Err(err) => {
                        let _ = update_tx.send(Event::Log(
                            LogTag::Err,
                            format!("Launcher update failed: {err}"),
                        ));
                        let _ = update_tx.send(Event::Update(UpdateEvent::Failed));
                    }
                }
            });
        }

        let mut app = Self {
            env,
            status: placeholder_status(),
            loaded: false,
            loaded_at: None,
            splash_done: false,
            log: Vec::new(),
            busy: false,
            busy_text: None,
            busy_progress: None,
            notice: None,
            cmd_tx,
            ev_rx,
            ev_tx: ui_ev_tx,
            start: Instant::now(),
            launch_hovered: false,
            launch_down: false,
            discord_hovered: false,
            discord_down: false,
            patch_hovered: false,
            patch_down: false,
            plugin_available: false,
            equicord_installed: false,
            plugin_refresh_at: 0.0,
            update_state: UpdateState::Idle,
            preferred_mode: None,
            switch_hover_half: None,
            log_scroll: ScrollHandle::new(),
            thumb_tween: Tween::default(),
            vis_tween: Tween::default(),
            launch_hover_tween: Tween::default(),
            discord_hover_tween: Tween::default(),
            patch_hover_tween: Tween::default(),
            progress_tween: Tween::default(),
            update_tween: Tween::default(),
        };
        app.refresh_plugins();

        let pump = cx.spawn(async move |this, cx| {
            loop {
                let delay = match this.update(cx, |app, cx| app.tick(cx)) {
                    Ok(delay) => delay,
                    Err(_) => break,
                };
                cx.background_executor().timer(delay).await;
            }
        });
        pump.detach();
        app
    }

    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    fn push_log(&mut self, tag: LogTag, text: String) {
        let at_bottom = self.log_scroll.offset().y <= self.log_scroll.max_offset().y + px(2.0);
        self.log.push(LogEntry {
            time: platform::local_time(),
            text,
            tag,
        });
        if self.log.len() > 200 {
            let overflow = self.log.len() - 200;
            self.log.drain(0..overflow);
        }
        if at_bottom {
            self.log_scroll.scroll_to_bottom();
        }
    }

    fn poll_events(&mut self, now: f64) -> bool {
        let mut dirty = false;
        loop {
            match self.ev_rx.try_recv() {
                Ok(ev) => {
                    dirty = true;
                    match ev {
                        Event::Status(s) => {
                            let first = !self.loaded;
                            self.status = s;
                            if first {
                                self.loaded_at = Some(now);
                            }
                            self.loaded = true;
                            self.refresh_plugins();
                            if first {
                                if self.preferred_mode.is_none() {
                                    self.preferred_mode = initial_mode(&self.status);
                                }
                                let selected = self.selected_mode();
                                self.thumb_tween
                                    .snap(if selected == Some(Mode::Phoenix) { 1.0 } else { 0.0 });
                                self.vis_tween
                                    .snap(if selected.is_some() { 1.0 } else { 0.0 });
                            }
                        }
                        Event::Log(tag, text) => self.push_log(tag, text),
                        Event::Progress { fraction, text } => {
                            self.busy_text = Some(text);
                            self.busy_progress = Some(fraction);
                            self.progress_tween.retarget(fraction, now, 0.18);
                        }
                        Event::Done => {
                            self.busy = false;
                            self.busy_text = None;
                            self.busy_progress = None;
                            self.refresh_plugins();
                        }
                        Event::Notice { text, level } => {
                            self.notice = Some(Notice {
                                text,
                                level,
                                until: now + 5.0,
                            });
                        }
                        Event::Update(ev) => match ev {
                            UpdateEvent::Downloading { version } => {
                                self.update_state = UpdateState::Downloading {
                                    version: version.clone(),
                                    fraction: 0.0,
                                };
                                self.update_tween.snap(0.0);
                                self.push_log(
                                    LogTag::Action,
                                    format!("Launcher update {version} found — downloading"),
                                );
                            }
                            UpdateEvent::Progress { fraction } => {
                                if let UpdateState::Downloading { fraction: f, .. } =
                                    &mut self.update_state
                                {
                                    *f = fraction;
                                }
                                self.update_tween.retarget(fraction, now, 0.2);
                            }
                            UpdateEvent::Ready { version } => {
                                self.update_state = UpdateState::Ready {
                                    version: version.clone(),
                                };
                                self.update_tween.retarget(1.0, now, 0.2);
                                self.push_log(
                                    LogTag::Ok,
                                    format!("Launcher update {version} ready — press Restart"),
                                );
                            }
                            UpdateEvent::Failed => {
                                self.update_state = UpdateState::Idle;
                            }
                        },
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if self.busy {
                        self.busy = false;
                        self.busy_text = None;
                        self.busy_progress = None;
                        dirty = true;
                    }
                    break;
                }
            }
        }
        dirty
    }

    /// Selection shown by the segmented switch. Clicking halves only moves
    /// this; nothing is patched or restored until Launch runs.
    fn selected_mode(&self) -> Option<Mode> {
        if !self.loaded {
            return None;
        }
        self.preferred_mode
    }

    fn phoenix_install_missing(&self) -> bool {
        if self.status.ok {
            return false;
        }
        self.status
            .error
            .as_deref()
            .map(|err| err.to_ascii_lowercase().contains("no phoenix-"))
            .unwrap_or(false)
    }

    /// Re-check what the plugin patch button can do for the selected client.
    fn refresh_plugins(&mut self) {
        let (available, installed) = match self.selected_mode() {
            Some(Mode::Phoenix) => (
                backend::find_phoenix_exe(&self.env.install_root).is_ok(),
                backend::equicord_installed(&self.env, PluginTarget::Phoenix),
            ),
            Some(Mode::Legacy) => (
                backend::find_legacy_exe(&self.env.install_root).is_ok(),
                backend::equicord_installed(&self.env, PluginTarget::Legacy),
            ),
            None => (false, false),
        };
        self.plugin_available = available;
        self.equicord_installed = installed;
    }

    fn mode_installed(&self, mode: Mode) -> bool {
        match mode {
            Mode::Phoenix => backend::find_phoenix_exe(&self.env.install_root).is_ok(),
            Mode::Legacy => backend::find_legacy_exe(&self.env.install_root).is_ok(),
        }
    }

    fn patch_enabled(&self) -> bool {
        self.loaded
            && !self.busy
            && self.plugin_available
            && self.selected_mode().is_some()
    }

    fn switch_enabled(&self) -> bool {
        !self.busy
            && self.loaded
            && (self.status.ok
                || self.phoenix_install_missing()
                || self.mode_installed(Mode::Legacy))
    }

    /// The client Launch would prepare and start right now: whatever the
    /// switch is pointing at, unless that client is already running.
    fn launch_mode(&self) -> Option<Mode> {
        if self.busy || !self.loaded {
            return None;
        }
        let mode = self.selected_mode()?;
        let s = &self.status;
        if !s.ok {
            return match mode {
                Mode::Phoenix => self.phoenix_install_missing().then_some(Mode::Phoenix),
                Mode::Legacy => (self.mode_installed(Mode::Legacy)
                    && s.session.legacy.is_empty())
                    .then_some(Mode::Legacy),
            };
        }
        let running = match mode {
            Mode::Phoenix => !s.session.phoenix.is_empty(),
            Mode::Legacy => !s.session.legacy.is_empty(),
        };
        if running {
            None
        } else {
            Some(mode)
        }
    }

    fn derive_status(&self, now: f64) -> StatusLine {
        if self.busy {
            return StatusLine {
                text: self
                    .busy_text
                    .clone()
                    .unwrap_or_else(|| "Working…".to_owned()),
                tone: Tone::Busy,
                pulse: false,
            };
        }
        if !self.loaded {
            return StatusLine {
                text: "Reading client…".to_owned(),
                tone: Tone::Info,
                pulse: false,
            };
        }
        if let Some(notice) = &self.notice {
            if now < notice.until {
                let tone = match notice.level {
                    NoticeLevel::Err => Tone::Err,
                    NoticeLevel::Warn => Tone::Warn,
                };
                return StatusLine {
                    text: notice.text.clone(),
                    tone,
                    pulse: false,
                };
            }
        }
        let s = &self.status;
        if !s.ok {
            let err = s.error.clone().unwrap_or_default().to_ascii_lowercase();
            let text = if err.contains("no phoenix-") {
                "Phoenix not installed — Launch to install"
            } else {
                "Could not read client"
            };
            return StatusLine {
                text: text.to_owned(),
                tone: Tone::Err,
                pulse: false,
            };
        }
        match s.gate {
            Gate::Patched(1) | Gate::Native => {
                if !s.distribution_phoenix {
                    StatusLine {
                        text: "Launcher mismatch — Launch to repair".to_owned(),
                        tone: Tone::Warn,
                        pulse: false,
                    }
                } else if s.handoff_present {
                    StatusLine {
                        text: "Stale handoff — Launch to repair".to_owned(),
                        tone: Tone::Warn,
                        pulse: false,
                    }
                } else {
                    self.status_after_gate_checks(s)
                }
            }
            Gate::Patched(_) => StatusLine {
                text: "Patch incomplete — Launch to repair".to_owned(),
                tone: Tone::Warn,
                pulse: false,
            },
            Gate::Original => {
                if s.distribution_phoenix {
                    StatusLine {
                        text: "Launcher mismatch — Launch to repair".to_owned(),
                        tone: Tone::Warn,
                        pulse: false,
                    }
                } else {
                    self.status_after_gate_checks(s)
                }
            }
            Gate::Unknown => {
                let text = if s.backup_present {
                    "Unrecognized version — select Legacy and Launch to repair"
                } else {
                    "Unrecognized client version"
                };
                StatusLine {
                    text: text.to_owned(),
                    tone: Tone::Warn,
                    pulse: false,
                }
            }
        }
    }

    /// Status shown once the gate-level problems are ruled out. A running
    /// client wins; otherwise the manually selected client is followed.
    fn status_after_gate_checks(&self, s: &Status) -> StatusLine {
        if let Some((pid, _, _)) = s.session.phoenix.first() {
            return StatusLine {
                text: format!("Phoenix running · PID {pid}"),
                tone: Tone::Ok,
                pulse: true,
            };
        }
        if !s.session.legacy.is_empty() {
            return StatusLine {
                text: "Legacy running".to_owned(),
                tone: Tone::Ok,
                pulse: true,
            };
        }
        if let Some(mode) = self.selected_mode() {
            return self.mode_state_status(mode);
        }
        if matches!(s.gate, Gate::Patched(1) | Gate::Native) {
            return StatusLine {
                text: "Phoenix active".to_owned(),
                tone: Tone::Ok,
                pulse: false,
            };
        }
        StatusLine {
            text: "Legacy active".to_owned(),
            tone: Tone::Info,
            pulse: false,
        }
    }

    /// Status for a manually selected client: missing client, or active.
    fn mode_state_status(&self, mode: Mode) -> StatusLine {
        let installed = match mode {
            Mode::Phoenix => backend::find_phoenix_exe(&self.env.install_root).is_ok(),
            Mode::Legacy => backend::find_legacy_exe(&self.env.install_root).is_ok(),
        };
        if !installed {
            let text = if mode == Mode::Phoenix {
                "Phoenix not installed — Launch to install".to_owned()
            } else {
                "Legacy not installed — Launch to install".to_owned()
            };
            return StatusLine {
                text,
                tone: Tone::Err,
                pulse: false,
            };
        }
        if mode == Mode::Phoenix {
            StatusLine {
                text: "Phoenix active".to_owned(),
                tone: Tone::Ok,
                pulse: false,
            }
        } else {
            StatusLine {
                text: "Legacy active".to_owned(),
                tone: Tone::Info,
                pulse: false,
            }
        }
    }

    fn splash_fade_start(&self) -> f64 {
        self.loaded_at.unwrap_or(6.0).max(SPLASH_MIN)
    }

    fn splash_frame(&self, now: f64) -> SplashFrame {
        let intro = smoothstep((now / 0.45) as f32);
        let fade_start = self.splash_fade_start();
        let k = ((now - fade_start) / SPLASH_FADE).clamp(0.0, 1.0) as f32;
        let out = smoothstep(k);
        SplashFrame {
            bg: 1.0 - out,
            content: intro * (1.0 - smoothstep((k * 1.1).min(1.0))),
        }
    }

    fn sync_tweens(&mut self, now: f64) {
        let selected = self.selected_mode();
        let thumb_target = if selected == Some(Mode::Phoenix) {
            1.0
        } else {
            0.0
        };
        self.thumb_tween.retarget(thumb_target, now, 0.22);
        let vis_target = if selected.is_some() { 1.0 } else { 0.0 };
        self.vis_tween.retarget(vis_target, now, 0.18);

        let launch_target = if self.launch_hovered && self.launch_mode().is_some() {
            1.0
        } else {
            0.0
        };
        self.launch_hover_tween
            .retarget(launch_target, now, 0.12);
        let discord_target = if self.discord_hovered { 1.0 } else { 0.0 };
        self.discord_hover_tween
            .retarget(discord_target, now, 0.14);
        let patch_target = if self.patch_hovered && self.patch_enabled() {
            1.0
        } else {
            0.0
        };
        self.patch_hover_tween
            .retarget(patch_target, now, 0.12);
    }

    fn tick(&mut self, cx: &mut Context<Self>) -> Duration {
        let now = self.now();
        let mut dirty = self.poll_events(now);

        // Live-check the Equicord plugin state so a deleted or damaged plugin
        // flips the UI from "installed" to "not installed" without a restart.
        if now - self.plugin_refresh_at >= 2.0 {
            let before = self.equicord_installed;
            self.refresh_plugins();
            self.plugin_refresh_at = now;
            if self.equicord_installed != before {
                dirty = true;
            }
        }

        if let Some(notice) = &self.notice {
            if now >= notice.until {
                self.notice = None;
                dirty = true;
            }
        }
        if self.launch_mode().is_none() {
            if self.launch_hovered {
                self.launch_hovered = false;
                dirty = true;
            }
            if self.launch_down {
                self.launch_down = false;
                dirty = true;
            }
        }
        if !self.switch_enabled() && self.switch_hover_half.is_some() {
            self.switch_hover_half = None;
            dirty = true;
        }
        if !self.patch_enabled() {
            if self.patch_hovered {
                self.patch_hovered = false;
                dirty = true;
            }
            if self.patch_down {
                self.patch_down = false;
                dirty = true;
            }
        }

        self.sync_tweens(now);
        let tweens = [
            &mut self.thumb_tween,
            &mut self.vis_tween,
            &mut self.launch_hover_tween,
            &mut self.discord_hover_tween,
            &mut self.patch_hover_tween,
            &mut self.progress_tween,
            &mut self.update_tween,
        ];
        let mut animating = false;
        for tween in tweens {
            let before = tween.value;
            tween.update(now);
            if (tween.value - before).abs() > 1e-6 {
                dirty = true;
            }
            if tween.animating(now) {
                animating = true;
            }
        }

        let line = self.derive_status(now);
        let pulsing = line.pulse && line.tone == Tone::Ok;
        let splash_animating = !self.splash_done;
        if splash_animating {
            dirty = true;
            if now >= self.splash_fade_start() + SPLASH_FADE {
                self.splash_done = true;
            }
        }
        if dirty || self.busy || pulsing {
            cx.notify();
        }

        if splash_animating || self.busy || animating {
            Duration::from_millis(16)
        } else if pulsing {
            Duration::from_millis(50)
        } else {
            Duration::from_millis(80)
        }
    }

    /// Segmented switch click: selection only. The active client is not
    /// touched here; Launch applies the selected mode (check/patch/restore)
    /// and then starts it.
    fn select_mode(&mut self, cx: &mut Context<Self>, target: Mode) {
        if self.busy || self.selected_mode() == Some(target) {
            return;
        }
        if target == Mode::Legacy && !self.mode_installed(Mode::Legacy) {
            return;
        }
        self.preferred_mode = Some(target);
        self.refresh_plugins();
        self.sync_tweens(self.now());
        cx.notify();
    }

    fn request_plugins(&mut self, cx: &mut Context<Self>) {
        if !self.patch_enabled() {
            return;
        }
        let Some(mode) = self.selected_mode() else {
            return;
        };
        self.busy = true;
        self.busy_text = Some(match mode {
            Mode::Phoenix => "Preparing Equicord for Phoenix…".to_owned(),
            Mode::Legacy => "Preparing Equicord for Legacy…".to_owned(),
        });
        self.busy_progress = Some(0.0);
        self.progress_tween.snap(0.0);
        let _ = self.cmd_tx.send(Cmd::InstallEquicord(mode));
        self.sync_tweens(self.now());
        cx.notify();
    }

    fn request_launch(&mut self, cx: &mut Context<Self>, mode: Mode) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.busy_text = Some(match mode {
            Mode::Phoenix => "Checking Phoenix files…".to_owned(),
            Mode::Legacy => "Checking Legacy files…".to_owned(),
        });
        self.busy_progress = Some(0.0);
        self.progress_tween.snap(0.0);
        let _ = self.cmd_tx.send(Cmd::Launch(mode));
        self.sync_tweens(self.now());
        cx.notify();
    }

    // -----------------------------------------------------------------------
    // Startup splash: flat terminal card with the ghost mark and a blink cursor
    // -----------------------------------------------------------------------
    fn render_splash(&self, now: f64) -> impl IntoElement {
        let frame = self.splash_frame(now);
        let alpha = frame.content.clamp(0.0, 1.0);
        let bg_alpha = frame.bg.clamp(0.0, 1.0);
        let text_a = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        let blink = if (now * 2.2).fract() < 0.5 { 1.0 } else { 0.25 };

        let backdrop = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                window.paint_quad(fill(bounds, fade(c(BG), bg_alpha)));
            },
        )
        .absolute()
        .inset_0();

        let emblem = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let cx = bounds.origin.x.as_f32() + bounds.size.width.as_f32() * 0.5;
                let cy = bounds.origin.y.as_f32() + bounds.size.height.as_f32() * 0.5;
                let side = 70.0;
                let rect = Bounds::new(
                    point(px(cx - side * 0.5), px(cy - side * 0.5)),
                    size(px(side), px(side)),
                );
                window.paint_quad(fill(rect, fade(c(PANEL), alpha)).corner_radii(Corners::all(px(4.))));
                paint_outline(window, rect, 4.0, fade(c(ACCENT), alpha * 0.85));
                paint_ghost(window, cx, cy, 40.0, fade(c(TEXT), alpha), fade(c(PANEL), alpha));
            },
        )
        .w(px(100.))
        .h(px(100.))
        .flex_none();

        let cursor = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                window.paint_quad(fill(bounds, c(ACCENT)));
            },
        )
        .w(px(7.))
        .h(px(11.))
        .flex_none()
        .opacity(blink);

        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(backdrop)
            .child(emblem)
            .child(
                div()
                    .mt(px(12.))
                    .text_size(px(18.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(fade(c(TEXT), alpha))
                    .line_height(relative(1.))
                    .child("Discord Phoenix Launcher"),
            )
            .child(
                div()
                    .mt(px(10.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .font_family(platform::MONO_FONT)
                            .text_size(px(10.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ca(MUTED, text_a))
                            .line_height(relative(1.))
                            .child("INITIALIZING"),
                    )
                    .child(cursor),
            )
    }

    // -----------------------------------------------------------------------
    // Title bar: plain dark strip with brand tag and window controls
    // -----------------------------------------------------------------------
    fn render_titlebar(&self) -> impl IntoElement {
        let bar = div()
            .w_full()
            .h(px(34.))
            .flex()
            .flex_row()
            .items_center()
            .bg(c(BG))
            .border_b_1()
            .border_color(c(LINE))
            .flex_none()
            .child(
                div()
                    .id("phoenix_titlebar")
                    .h_full()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .pl(px(platform::TITLEBAR_LEFT_INSET))
                    .window_control_area(WindowControlArea::Drag)
                    .child(
                        div()
                            .relative()
                            .w(px(16.))
                            .h(px(16.))
                            .flex_none()
                            .child(
                                canvas(
                                    |_, _, _| (),
                                    |bounds, _, window, _| {
                                        let left = bounds.origin.x.as_f32();
                                        let top = bounds.origin.y.as_f32();
                                        let w = bounds.size.width.as_f32();
                                        let h = bounds.size.height.as_f32();
                                        paint_ghost(
                                            window,
                                            left + w * 0.5,
                                            top + h * 0.5,
                                            h * 0.86,
                                            c(ACCENT),
                                            c(BG),
                                        );
                                    },
                                )
                                .absolute()
                                .inset_0(),
                            ),
                    )
                    .child(
                        div()
                            .font_family(platform::MONO_FONT)
                            .text_size(px(10.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(TEXT))
                            .line_height(relative(1.))
                            .child("DISCORD PHOENIX LAUNCHER"),
                    )
                    .child(
                        div()
                            .font_family(platform::MONO_FONT)
                            .text_size(px(10.))
                            .text_color(c(DIM))
                            .line_height(relative(1.))
                            .child("//"),
                    )
                    .child(
                        div()
                            .font_family(platform::MONO_FONT)
                            .text_size(px(10.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(c(ACCENT))
                            .line_height(relative(1.))
                            .child("GHOST"),
                    ),
            );
        if platform::CUSTOM_WINDOW_CONTROLS {
            bar.child(
                div()
                    .id("phoenix_min")
                    .w(px(42.))
                    .h(px(34.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .window_control_area(WindowControlArea::Min)
                    .text_color(c(MUTED))
                    .hover(|s| s.bg(c(LINE)).text_color(c(TEXT)))
                    .child(Icon::new(IconName::WindowMinimize).small()),
            )
            .child(
                div()
                    .id("phoenix_close")
                    .w(px(42.))
                    .h(px(34.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .window_control_area(WindowControlArea::Close)
                    .text_color(c(MUTED))
                    .hover(|s| s.bg(c(0xC42B3A)).text_color(c(WHITE)))
                    .child(Icon::new(IconName::WindowClose).small()),
            )
        } else {
            bar
        }
    }

    // -----------------------------------------------------------------------
    // Header: badge, product title and client build line
    // -----------------------------------------------------------------------
    fn render_header(&self) -> impl IntoElement {
        let badge = canvas(
            |_, _, _| (),
            |bounds, _, window, _| {
                let cx = bounds.origin.x.as_f32() + bounds.size.width.as_f32() * 0.5;
                let cy = bounds.origin.y.as_f32() + bounds.size.height.as_f32() * 0.5;
                let side = 48.0;
                let rect = Bounds::new(
                    point(px(cx - side * 0.5), px(cy - side * 0.5)),
                    size(px(side), px(side)),
                );
                let x = rect.origin.x.as_f32();
                let y = rect.origin.y.as_f32();
                paint_shadow(window, rect, 5.0, 7.0, 3.0, 70);
                let lip = Bounds::new(point(px(x), px(y + 2.5)), size(px(side), px(side)));
                window.paint_quad(fill(lip, c(0x03050A)).corner_radii(Corners::all(px(5.))));
                let face = Bounds::new(point(px(x), px(y)), size(px(side), px(side - 2.5)));
                paint_vgrad(window, face, 5.0, c(0x18222F), c(0x0A0F15));
                paint_outline(window, face, 5.0, ca(ACCENT, 70));
                let hl = Bounds::new(point(px(x + 5.0), px(y + 1.0)), size(px(side - 10.0), px(1.0)));
                window.paint_quad(fill(hl, ca(WHITE, 40)));
                paint_circle(window, cx, cy - 1.0, 15.0, ca(ACCENT, 22));
                paint_circle(window, cx, cy - 1.0, 10.0, ca(ACCENT, 16));
                paint_ghost(window, cx, cy - 1.0, 28.0, c(ACCENT), c(0x121A25));
            },
        )
        .w(px(48.))
        .h(px(48.))
        .flex_none();

        let build = if self.status.ok && !self.status.build_name.is_empty() {
            self.status.build_name.clone()
        } else {
            "DESKTOP CONTROL".to_owned()
        };

        div()
            .w_full()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(12.))
            .child(badge)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(TEXT))
                            .line_height(relative(1.0))
                            .child("Discord Phoenix Launcher"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                div()
                                    .font_family(platform::MONO_FONT)
                                    .text_size(px(9.5))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(ACCENT))
                                    .line_height(relative(1.))
                                    .child("GHOST"),
                            )
                            .child(
                                div()
                                    .font_family(platform::MONO_FONT)
                                    .text_size(px(9.5))
                                    .text_color(c(DIM))
                                    .line_height(relative(1.))
                                    .child("/"),
                            )
                            .child(
                                div()
                                    .font_family(platform::MONO_FONT)
                                    .text_size(px(9.5))
                                    .text_color(c(MUTED))
                                    .line_height(relative(1.))
                                    .child(build),
                            ),
                    ),
            )
    }

    // -----------------------------------------------------------------------
    // Mode selector: two flat terminal cards with radio indicators
    // -----------------------------------------------------------------------
    fn render_selector(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = self.switch_enabled();
        let t = self.thumb_tween.value;
        let vis = self.vis_tween.value;
        let hover_half = self.switch_hover_half;

        let mut row = div().w_full().flex_none().flex().flex_row().gap(px(8.));
        for (title, caption, mode) in [
            ("Legacy", "Standard client", Mode::Legacy),
            ("Phoenix", "Patched client", Mode::Phoenix),
        ] {
            let i = if mode == Mode::Phoenix { 1.0 } else { 0.0 };
            let sel = ((1.0 - (t - i).abs()).clamp(0.0, 1.0)) * vis;
            let hovered = enabled && hover_half == Some(mode);
            let hover_amt = if hovered { 1.0 } else { 0.0 };
            let dim = if enabled { 1.0 } else { 0.45 };
            let id_str = if mode == Mode::Phoenix {
                "phoenix_mode_phoenix"
            } else {
                "phoenix_mode_legacy"
            };

            let shell = canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let left = bounds.origin.x.as_f32();
                    let top = bounds.origin.y.as_f32();
                    let h = bounds.size.height.as_f32();

                    let base_top = if enabled {
                        lerp_rgba(c(0x151E2B), c(0x3A2A12), sel)
                    } else {
                        c(0x0D1219)
                    };
                    let base_bottom = if enabled {
                        lerp_rgba(c(0x0A0F16), c(0x1D1508), sel)
                    } else {
                        c(0x080C12)
                    };
                    let face = Bounds::new(
                        point(px(left), px(top)),
                        size(px(bounds.size.width.as_f32()), px((h - 2.5).max(1.0))),
                    );
                    // Halo and shadow make the tile float above the backdrop.
                    if enabled {
                        paint_glow(window, face, 5.0, 8.0, ACCENT, (sel * 70.0) as u8);
                    }
                    paint_shadow(window, bounds, 5.0, 7.0, 3.0, 60);
                    let lip = Bounds::new(point(px(left), px(top + 2.5)), size(px(bounds.size.width.as_f32()), px(h)));
                    window.paint_quad(fill(lip, c(0x03050A)).corner_radii(Corners::all(px(5.))));
                    paint_vgrad(window, face, 5.0, base_top, base_bottom);
                    if hover_amt > 0.0 {
                        window.paint_quad(
                            fill(face, ca(WHITE, 10)).corner_radii(Corners::all(px(5.))),
                        );
                    }
                    // Top gloss band like a game menu tile.
                    let gloss = Bounds::new(
                        point(px(left + 3.0), px(top + 1.0)),
                        size(px((bounds.size.width.as_f32() - 6.0).max(0.0)), px(20.0)),
                    );
                    window.paint_quad(
                        fill(gloss, ca(WHITE, (10.0 + sel * 8.0) as u8))
                            .corner_radii(Corners::all(px(4.))),
                    );
                    let hl = Bounds::new(point(px(left + 5.0), px(top + 1.0)), size(px((bounds.size.width.as_f32() - 10.0).max(0.0)), px(1.0)));
                    window.paint_quad(fill(hl, ca(WHITE, (28.0 + sel * 50.0) as u8)));
                    let border = if enabled {
                        lerp_color(0x2A3A4E, ACCENT, sel.max(hover_amt * 0.5))
                    } else {
                        c(0x18202B)
                    };
                    paint_outline(window, face, 5.0, border);

                    // Left accent bar marks the active card.
                    if sel > 0.01 {
                        let bar = Bounds::new(
                            point(px(left + 3.0), px(top + 9.0)),
                            size(px(3.0), px((h - 19.0).max(0.0) * sel * dim)),
                        );
                        paint_glow(window, bar, 1.5, 4.0, ACCENT, (sel * 90.0) as u8);
                        window.paint_quad(fill(bar, c(ACCENT)).corner_radii(Corners::all(px(1.5))));
                    }
                },
            )
            .absolute()
            .inset_0();

            let radio = canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let left = bounds.origin.x.as_f32();
                    let top = bounds.origin.y.as_f32();
                    let w = bounds.size.width.as_f32();
                    let h = bounds.size.height.as_f32();
                    let ring = lerp_color(0x6C7A8C, ACCENT, sel);
                    paint_outline(window, bounds, 3.0, ring);
                    let _ = (left, top, w, h);
                    if sel > 0.01 {
                        let inner = 6.0;
                        let rect = Bounds::new(
                            point(px(left + (w - inner) * 0.5), px(top + (h - inner) * 0.5)),
                            size(px(inner), px(inner)),
                        );
                        window.paint_quad(
                            fill(rect, Rgba { a: sel * dim, ..c(ACCENT) })
                                .corner_radii(Corners::all(px(2.))),
                        );
                    }
                },
            )
            .w(px(14.))
            .h(px(14.))
            .flex_none();

            let title_color = lerp_rgba(c(if enabled { 0xB8C2CE } else { 0x5A6675 }), c(TEXT), sel);
            let caption_color =
                lerp_rgba(c(if enabled { 0x7C8A9C } else { 0x4A5564 }), c(0xC7B08A), sel);

            let mut card = div()
                .id(id_str)
                .relative()
                .flex_1()
                .h(px(64.))
                .rounded(px(5.))
                .overflow_hidden()
                .child(shell)
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .pb(px(2.5))
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.))
                        .pl(px(15.))
                        .pr(px(10.))
                        .child(radio)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .line_height(relative(1.))
                                        .text_color(title_color)
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .line_height(relative(1.))
                                        .text_color(caption_color)
                                        .child(caption),
                                ),
                        ),
                );

            if enabled {
                card = card
                    .cursor_pointer()
                    .on_hover(cx.listener(move |this, hovered: &bool, _window, cx| {
                        let next = if *hovered {
                            Some(mode)
                        } else if this.switch_hover_half == Some(mode) {
                            None
                        } else {
                            this.switch_hover_half
                        };
                        if this.switch_hover_half != next {
                            this.switch_hover_half = next;
                            cx.notify();
                        }
                    }))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                        this.select_mode(cx, mode);
                    }));
            }
            row = row.child(card);
        }
        row
    }

    // -----------------------------------------------------------------------
    // Command bar: status LED, status text, progress line and Launch button
    // -----------------------------------------------------------------------
    fn render_command(&self, now: f64, cx: &mut Context<Self>) -> impl IntoElement {
        let line = self.derive_status(now);
        let launch_target = self.launch_mode();
        let show_launch = launch_target.is_some();
        let launch_hover = self.launch_hover_tween.value;
        let launch_down = self.launch_down;
        let notice_on = self
            .notice
            .as_ref()
            .is_some_and(|n| now < n.until && !self.busy);
        let tone = line.tone;
        let pulse = line.pulse && line.tone == Tone::Ok;
        let busy = self.busy;
        let has_progress = self.busy && self.busy_progress.is_some();
        let progress_t = self.progress_tween.value.clamp(0.0, 1.0);
        let text_right = if show_launch { 124.0 } else { 12.0 };

        let shell = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let left = bounds.origin.x.as_f32();
                let top = bounds.origin.y.as_f32();
                let w = bounds.size.width.as_f32();
                let h = bounds.size.height.as_f32();
                paint_panel_raised(window, bounds, 5.0, 0x141D29, 0x0A0F16);
                if notice_on {
                    window.paint_quad(fill(bounds, ca(WARN, 18)).corner_radii(Corners::all(px(5.))));
                    paint_glow(window, bounds, 5.0, 8.0, WARN, 55);
                    paint_outline(window, bounds, 5.0, ca(WARN, 170));
                }

                let cy = top + h * 0.5 - if has_progress { 4.0 } else { 0.0 };
                let dx = left + 16.0;
                if pulse {
                    let phase = (now * 1.1).fract() as f32;
                    let breathe = 0.5 + 0.5 * (phase * TAU).cos();
                    paint_circle(window, dx, cy, 5.5, ca(OK, (16.0 + 55.0 * breathe) as u8));
                    paint_circle(window, dx, cy, 3.0, c(OK));
                } else if busy || tone == Tone::Busy {
                    let on = (now * 3.0).fract() < 0.5;
                    paint_circle(window, dx, cy, 3.2, if on { c(ACCENT) } else { ca(ACCENT, 70) });
                } else {
                    paint_circle(window, dx, cy, 3.2, c(tone_dot(tone)));
                }

                if has_progress {
                    let tx = left + 12.0;
                    let tw = (w - 24.0).max(0.0);
                    let ty = top + h - 8.0;
                    let track = Bounds::new(point(px(tx), px(ty)), size(px(tw), px(3.0)));
                    window.paint_quad(fill(track, c(0x141C26)).corner_radii(Corners::all(px(1.5))));
                    let tshadow = Bounds::new(point(px(tx), px(ty)), size(px(tw), px(1.0)));
                    window.paint_quad(fill(tshadow, ca(0x000000, 120)));
                    let fw = (tw * progress_t).max(2.0).min(tw);
                    let bar = Bounds::new(point(px(tx), px(ty)), size(px(fw), px(3.0)));
                    paint_glow(window, bar, 1.5, 5.0, ACCENT, 80);
                    paint_vgrad(window, bar, 1.5, c(ACCENT_HOT), c(ACCENT));
                }
            },
        )
        .absolute()
        .inset_0();

        let mut row = div()
            .relative()
            .w_full()
            .h(px(54.))
            .flex_none()
            .child(shell)
            .child(
                div()
                    .absolute()
                    .left(px(32.))
                    .right(px(text_right))
                    .top(px(2.))
                    .bottom(px(if has_progress { 11. } else { 2. }))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .child(
                        div()
                            .w_full()
                            .text_size(px(12.5))
                            .font_weight(FontWeight::MEDIUM)
                            .line_height(relative(1.25))
                            .text_color(c(tone_color(tone)))
                            .whitespace_normal()
                            .child(line.text.clone()),
                    ),
            );

        if show_launch {
            let button_canvas = canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let shift = if launch_down { 1.6 } else { 0.0 };
                    let (face_top, face_bottom, lip) = if launch_down {
                        (c(0xD27A1E), c(0x9C540C), c(0x5E2E04))
                    } else {
                        (
                            lerp_rgba(c(0xFFC27C), c(0xFFE0B8), launch_hover * 0.9),
                            lerp_rgba(c(0xE9871F), c(0xFFA13D), launch_hover * 0.7),
                            lerp_color(0x7A3C05, 0x9C5208, launch_hover),
                        )
                    };
                    let glow = (34.0 + launch_hover * 80.0) as u8 * if launch_down { 0 } else { 1 };
                    paint_button_3d(
                        window,
                        bounds,
                        5.0,
                        face_top,
                        face_bottom,
                        lip,
                        shift,
                        (34.0 + launch_hover * 16.0) as u8,
                        glow,
                        ACCENT,
                    );
                },
            )
            .absolute()
            .inset_0();

            let play_icon = canvas(
                |_, _, _| (),
                |bounds, _, window, _| {
                    let left = bounds.origin.x.as_f32();
                    let cy = bounds.origin.y.as_f32() + bounds.size.height.as_f32() * 0.5;
                    let mut path = PathBuilder::fill();
                    path.move_to(point(px(left + 1.0), px(cy - 4.0)));
                    path.line_to(point(px(left + 1.0), px(cy + 4.0)));
                    path.line_to(point(px(left + 7.4), px(cy)));
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, c(0x0A0C10));
                    }
                },
            )
            .w(px(9.))
            .h(px(9.))
            .flex_none();

            let launch_button = div()
                .id("phoenix_launch")
                .absolute()
                .right(px(7.))
                .top(px(6.))
                .w(px(104.))
                .h(px(42.))
                .cursor_pointer()
                .on_hover(cx.listener(|this, hovered: &bool, _window, cx| {
                    if this.launch_mode().is_none() {
                        return;
                    }
                    if this.launch_hovered != *hovered {
                        this.launch_hovered = *hovered;
                        this.sync_tweens(this.now());
                        cx.notify();
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, _window, cx| {
                        if this.launch_mode().is_none() {
                            return;
                        }
                        this.launch_down = true;
                        cx.notify();
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, _window, cx| {
                        if this.launch_down {
                            this.launch_down = false;
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, _window, cx| {
                        if this.launch_down {
                            this.launch_down = false;
                            cx.notify();
                        }
                    }),
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                    if let Some(mode) = this.launch_mode() {
                        this.request_launch(cx, mode);
                    }
                }))
                .child(button_canvas)
                .child(
                    div()
                        .absolute()
                        .left(px(0.))
                        .right(px(0.))
                        .top(px(if launch_down { 0.4 } else { -1.6 }))
                        .h(px(42.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_center()
                        .gap(px(7.))
                        .child(play_icon)
                        .child(
                            div()
                                .font_family(platform::MONO_FONT)
                                .text_size(px(11.5))
                                .font_weight(FontWeight::BOLD)
                                .line_height(relative(1.))
                                .text_color(c(0x0A0C10))
                                .child("LAUNCH"),
                        ),
                );
            row = row.child(launch_button);
        }
        row
    }

    // -----------------------------------------------------------------------
    // Plugin strip: one Equicord patch button for the selected client only
    // -----------------------------------------------------------------------
    fn render_plugins(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mode = self.selected_mode();
        let enabled = self.patch_enabled();
        let hover = self.patch_hover_tween.value;
        let down = self.patch_down && enabled;
        let installed = self.equicord_installed;
        let available = self.plugin_available;

        let shell = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                paint_panel_raised(window, bounds, 5.0, 0x111A24, 0x0A0F16);
                paint_outline(
                    window,
                    bounds,
                    5.0,
                    ca(0x35C6DC, if enabled { 90 } else { 40 }),
                );
            },
        )
        .absolute()
        .inset_0();

        let (subtitle, label) = match (mode, available, installed) {
            (Some(Mode::Phoenix), false, _) => {
                ("Phoenix is not installed yet.".to_owned(), "PATCH PHOENIX")
            }
            (Some(Mode::Phoenix), true, false) => (
                "Equicord-2 for Discord Phoenix".to_owned(),
                "PATCH PHOENIX",
            ),
            (Some(Mode::Phoenix), true, true) => (
                "Installed · start Phoenix to load".to_owned(),
                "REPATCH",
            ),
            (Some(Mode::Legacy), false, _) => {
                ("Legacy Discord is not installed.".to_owned(), "PATCH LEGACY")
            }
            (Some(Mode::Legacy), true, false) => {
                ("Equicord for Legacy Discord".to_owned(), "PATCH LEGACY")
            }
            (Some(Mode::Legacy), true, true) => (
                "Installed · start Legacy to load".to_owned(),
                "REPATCH",
            ),
            (None, _, _) => ("Select a Discord client first.".to_owned(), "PATCH"),
        };
        let subtitle_color = if enabled && !installed {
            0xB9C6D4
        } else {
            0x8FA3B5
        };
        let subtitle_color = if installed && available { OK } else { subtitle_color };

        let face_top = if !enabled {
            c(0x1A222C)
        } else if down {
            c(0x2A7F90)
        } else {
            lerp_color(0x67D7E8, 0xA8F0FA, hover)
        };
        let face_bottom = if !enabled {
            c(0x111820)
        } else if down {
            c(0x155361)
        } else {
            lerp_rgba(c(0x1F98AC), c(0x2FBFD6), hover)
        };
        let lip = if !enabled {
            c(0x03050A)
        } else {
            lerp_color(0x0A414D, 0x0C5562, hover)
        };
        let glow = if !enabled {
            0
        } else {
            ((26.0 + hover * 70.0) * if down { 0.0 } else { 1.0 }) as u8
        };
        let shift = if down { 1.4 } else { 0.0 };
        let gloss = if enabled {
            (30.0 + hover * 14.0) as u8
        } else {
            10
        };

        let button_face = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                paint_button_3d(
                    window, bounds, 5.0, face_top, face_bottom, lip, shift, gloss, glow, 0x35C6DC,
                );
            },
        )
        .absolute()
        .inset_0();

        let label_color = if enabled { 0x04161B } else { 0x63737F };
        let mut button = div()
            .id("equicord_patch")
            .relative()
            .w(px(118.))
            .h(px(36.))
            .flex_none()
            .child(button_face)
            .child(
                div()
                    .absolute()
                    .left(px(0.))
                    .right(px(0.))
                    .top(px(if down { 1.4 } else { 0.0 }))
                    .h(px(33.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .font_family(platform::MONO_FONT)
                            .text_size(px(10.5))
                            .font_weight(FontWeight::BOLD)
                            .line_height(relative(1.))
                            .text_color(c(label_color))
                            .child(label),
                    ),
            );

        if enabled {
            button = button
                .cursor_pointer()
                .on_hover(cx.listener(|this, hovered: &bool, _window, cx| {
                    if this.patch_hovered != *hovered {
                        this.patch_hovered = *hovered;
                        this.sync_tweens(this.now());
                        cx.notify();
                    }
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseDownEvent, _window, cx| {
                        if this.patch_enabled() {
                            this.patch_down = true;
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, _window, cx| {
                        if this.patch_down {
                            this.patch_down = false;
                            cx.notify();
                        }
                    }),
                )
                .on_mouse_up_out(
                    MouseButton::Left,
                    cx.listener(|this, _: &MouseUpEvent, _window, cx| {
                        if this.patch_down {
                            this.patch_down = false;
                            cx.notify();
                        }
                    }),
                )
                .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                    this.request_plugins(cx);
                }));
        }

        div()
            .relative()
            .w_full()
            .h(px(56.))
            .flex_none()
            .rounded(px(5.))
            .overflow_hidden()
            .child(shell)
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .pl(px(12.))
                    .pr(px(10.))
                    .pb(px(2.5))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .min_w_0()
                            .child(
                                div()
                                    .font_family(platform::MONO_FONT)
                                    .text_size(px(10.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c(if enabled { 0x46D3E8 } else { 0x4A7180 }))
                                    .line_height(relative(1.))
                                    .child("EQUICORD PLUGINS"),
                            )
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(c(subtitle_color))
                                    .line_height(relative(1.15))
                                    .whitespace_normal()
                                    .child(subtitle),
                            ),
                    )
                    .child(button),
            )
    }

    // -----------------------------------------------------------------------
    // Activity card: plain terminal log panel
    // -----------------------------------------------------------------------
    fn render_activity(&self) -> impl IntoElement {
        let shell = canvas(
            |_, _, _| (),
            |bounds, _, window, _| {
                paint_panel_recessed(window, bounds, 5.0, 0x070A0F, 0x10171F);
            },
        )
        .absolute()
        .inset_0();

        let count = self.log.len();
        let header = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(
                div()
                    .font_family(platform::MONO_FONT)
                    .text_size(px(9.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(MUTED))
                    .line_height(relative(1.))
                    .child("ACTIVITY LOG"),
            )
            .child(
                div()
                    .font_family(platform::MONO_FONT)
                    .text_size(px(9.5))
                    .text_color(c(DIM))
                    .line_height(relative(1.))
                    .child(format!(
                        "{count:02} {}",
                        if count == 1 { "ENTRY" } else { "ENTRIES" }
                    )),
            );

        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .rounded(px(4.))
            .child(shell)
            .child(
                div()
                    .relative()
                    .size_full()
                    .px(px(12.))
                    .pt(px(10.))
                    .pb(px(9.))
                    .flex()
                    .flex_col()
                    .child(header)
                    .child(
                        div()
                            .mt(px(2.))
                            .w_full()
                            .h(px(1.))
                            .flex_none()
                            .bg(c(LINE)),
                    )
                    .child(
                        div()
                            .mt(px(8.))
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .child(self.render_log())
                            .child(self.render_scrollbar()),
                    ),
            )
    }

    fn render_log(&self) -> impl IntoElement {
        let mut content = div().w_full().min_h_full().flex().flex_col().gap(px(6.));
        if self.log.is_empty() {
            content = content.child(
                div()
                    .pt(px(2.))
                    .text_size(px(12.))
                    .text_color(c(DIM))
                    .line_height(relative(1.34))
                    .child("No activity yet"),
            );
        } else {
            for entry in &self.log {
                content = content.child(
                    div()
                        .w_full()
                        .flex()
                        .flex_row()
                        .items_start()
                        .gap(px(8.))
                        .child(
                            div()
                                .w(px(48.))
                                .flex_none()
                                .font_family(platform::MONO_FONT)
                                .text_size(px(10.))
                                .text_color(c(0x7C9CB0))
                                .line_height(relative(1.6))
                                .child(entry.time.clone()),
                        )
                        .child(
                            div()
                                .mt(px(2.))
                                .w(px(2.5))
                                .h(px(12.))
                                .flex_none()
                                .rounded(px(1.))
                                .bg(c(entry.tag.color())),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(px(12.))
                                .line_height(relative(1.34))
                                .text_color(c(entry.tag.text_color()))
                                .whitespace_normal()
                                .child(entry.text.clone()),
                        ),
                );
            }
        }

        div()
            .id("phoenix_activity")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.log_scroll)
            .child(content)
    }

    fn render_scrollbar(&self) -> impl IntoElement {
        let track_clear: Hsla = ca(TRACK, 0).into();
        let border_clear: Hsla = ca(BORDER, 0).into();
        let thumb_idle = ca(ACCENT, 120);
        let thumb_hover = ca(ACCENT, 240);
        let thumb_active = ca(ACCENT, 200);
        let track_hover_bg: Hsla = ca(ACCENT, 26).into();
        Scrollbar::vertical(&self.log_scroll)
            .id("phoenix_activity_scrollbar")
            .viewport_from_layout()
            .mode(ScrollbarMode::Scrolling)
            .styles(move |styles| {
                styles
                    .track(|track| {
                        track
                            .bg(track_clear)
                            .border_color(border_clear)
                            .width(px(4.))
                    })
                    .track_hover(|track| {
                        track
                            .bg(track_hover_bg)
                            .border_color(border_clear)
                            .width(px(4.))
                    })
                    .track_active(|track| {
                        track
                            .bg(track_hover_bg)
                            .border_color(border_clear)
                            .width(px(4.))
                    })
                    .thumb(|thumb| {
                        thumb
                            .bg(thumb_idle)
                            .width(px(3.))
                            .inset(px(0.5))
                            .radius(px(1.))
                            .min_length(px(18.))
                    })
                    .thumb_hover(|thumb| {
                        thumb
                            .bg(thumb_hover)
                            .width(px(3.))
                            .inset(px(0.5))
                            .radius(px(1.))
                            .min_length(px(18.))
                    })
                    .thumb_active(|thumb| {
                        thumb
                            .bg(thumb_active)
                            .width(px(3.))
                            .inset(px(0.5))
                            .radius(px(1.))
                            .min_length(px(18.))
                    })
            })
    }

    // -----------------------------------------------------------------------
    // Footer: developer credit and Instagram button
    // -----------------------------------------------------------------------
    fn render_footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let hover = self.discord_hover_tween.value;
        let down = self.discord_down;

        let button_canvas = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let (face_top, face_bottom) = if down {
                    (c(0x241420), c(0x140C12))
                } else {
                    (
                        lerp_color(0x18212D, 0x30202C, hover),
                        lerp_color(0x0A0F16, 0x170E15, hover),
                    )
                };
                paint_button_3d(
                    window,
                    bounds,
                    5.0,
                    face_top,
                    face_bottom,
                    c(0x03050A),
                    if down { 1.4 } else { 0.0 },
                    (22.0 + hover * 10.0) as u8,
                    (hover * 80.0) as u8,
                    0xE0437F,
                );
            },
        )
        .absolute()
        .inset_0();

        let fg = if down { c(WHITE) } else { lerp_color(MUTED, TEXT, hover) };
        let icon = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let left = bounds.origin.x.as_f32();
                let top = bounds.origin.y.as_f32();
                let side = bounds.size.width.as_f32().min(bounds.size.height.as_f32());
                paint_instagram_mark(window, left, top, side, fg);
            },
        )
        .w(px(14.))
        .h(px(14.))
        .flex_none();

        let instagram = div()
            .id("ghost_instagram")
            .relative()
            .w(px(104.))
            .h(px(32.))
            .flex_none()
            .cursor_pointer()
            .tooltip(|window, cx| Tooltip::new("Open Instagram — @appuz.404").build(window, cx))
            .on_hover(cx.listener(|this, hovered: &bool, _window, cx| {
                if this.discord_hovered != *hovered {
                    this.discord_hovered = *hovered;
                    this.sync_tweens(this.now());
                    cx.notify();
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _: &MouseDownEvent, _window, cx| {
                    this.discord_down = true;
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _window, cx| {
                    if this.discord_down {
                        this.discord_down = false;
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _: &MouseUpEvent, _window, cx| {
                    if this.discord_down {
                        this.discord_down = false;
                        cx.notify();
                    }
                }),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                // ShellExecuteW pumps its own message loop; keep it on a
                // detached thread and report failures through the event channel.
                let ev_tx = this.ev_tx.clone();
                std::thread::spawn(move || {
                    if let Err(err) = backend::open_url(backend::INSTAGRAM_URL) {
                        let _ = ev_tx.send(Event::Log(
                            LogTag::Err,
                            format!("Could not open Instagram ({err})"),
                        ));
                        let _ = ev_tx.send(Event::Notice {
                            text: "Could not open Instagram".to_owned(),
                            level: NoticeLevel::Err,
                        });
                    }
                });
                cx.notify();
            }))
            .child(button_canvas)
            .child(
                div()
                    .absolute()
                    .left(px(0.))
                    .right(px(0.))
                    .top(px(if down { 1.4 } else { 0.0 }))
                    .h(px(29.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap(px(7.))
                    .child(icon)
                    .child(
                        div()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_height(relative(1.))
                            .text_color(fg)
                            .child("Instagram"),
                    ),
            );

        let credit = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .font_family(platform::MONO_FONT)
                    .text_size(px(9.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(ACCENT))
                    .line_height(relative(1.))
                    .child(DEV_NAME),
            )
            .child(
                div()
                    .w(px(3.))
                    .h(px(3.))
                    .flex_none()
                    .rounded(px(1.5))
                    .bg(c(0x3A4858)),
            )
            .child(
                div()
                    .id("ghost_github")
                    .cursor_pointer()
                    .font_family(platform::MONO_FONT)
                    .text_size(px(9.5))
                    .text_color(c(MUTED))
                    .line_height(relative(1.))
                    .hover(|s| s.text_color(c(TEXT)))
                    .tooltip(|window, cx| Tooltip::new("Open GitHub profile").build(window, cx))
                    .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                        let ev_tx = this.ev_tx.clone();
                        std::thread::spawn(move || {
                            if let Err(err) = backend::open_url(DEV_URL) {
                                let _ = ev_tx.send(Event::Log(
                                    LogTag::Err,
                                    format!("Could not open GitHub ({err})"),
                                ));
                            }
                        });
                        cx.notify();
                    }))
                    .child("github.com/punisher-303"),
            );

        div()
            .w_full()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .justify_between()
            .child(credit)
            .child(instagram)
    }

    // -----------------------------------------------------------------------
    // Main page: header, mode selector, command bar, activity log, footer
    // -----------------------------------------------------------------------
    fn render_main(&self, now: f64, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .px(px(16.))
            .pt(px(12.))
            .pb(px(12.))
            .gap(px(10.))
            .child(self.render_header())
            .child(self.render_selector(cx))
            .child(self.render_command(now, cx))
            .child(self.render_plugins(cx))
            .children(self.render_update_strip(cx))
            .child(self.render_activity())
            .child(self.render_footer(cx))
    }

    // -----------------------------------------------------------------------
    // Update strip: download progress bar, then a Restart button when ready
    // -----------------------------------------------------------------------
    fn render_update_strip(&self, cx: &mut Context<Self>) -> Option<impl IntoElement> {
        let (version, fraction, ready) = match &self.update_state {
            UpdateState::Idle => return None,
            UpdateState::Downloading { version, fraction } => (version.clone(), *fraction, false),
            UpdateState::Ready { version } => (version.clone(), 1.0, true),
        };
        let smooth = self.update_tween.value.clamp(0.0, 1.0);
        let shell = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let left = bounds.origin.x.as_f32();
                let top = bounds.origin.y.as_f32();
                let w = bounds.size.width.as_f32();
                let h = bounds.size.height.as_f32();
                paint_glow(window, bounds, 5.0, 9.0, ACCENT, if ready { 70 } else { 30 });
                paint_panel_raised(
                    window,
                    bounds,
                    5.0,
                    if ready { 0x1E1910 } else { 0x151C26 },
                    if ready { 0x0E0E13 } else { 0x0A0F16 },
                );
                paint_outline(window, bounds, 5.0, ca(ACCENT, if ready { 210 } else { 120 }));
                let tx = left + 12.0;
                let tw = (w - 24.0).max(0.0);
                let ty = top + h - 12.0;
                let track = Bounds::new(point(px(tx), px(ty)), size(px(tw), px(5.0)));
                window.paint_quad(fill(track, c(0x0C121A)).corner_radii(Corners::all(px(2.5))));
                let tshadow = Bounds::new(point(px(tx), px(ty)), size(px(tw), px(1.0)));
                window.paint_quad(fill(tshadow, ca(0x000000, 150)));
                let fw = if smooth > 0.0 {
                    (tw * smooth).max(3.0).min(tw)
                } else {
                    0.0
                };
                if fw > 0.0 {
                    let bar = Bounds::new(point(px(tx), px(ty)), size(px(fw), px(5.0)));
                    if ready {
                        // Full bar turns green when the update is verified and ready.
                        paint_glow(window, bar, 2.5, 7.0, OK, 110);
                        paint_vgrad(window, bar, 2.5, c(0x9BF4C8), c(0x1F9A5E));
                    } else {
                        paint_glow(window, bar, 2.5, 6.0, ACCENT, 80);
                        paint_vgrad(window, bar, 2.5, c(ACCENT_HOT), c(ACCENT_DARK));
                    }
                    let hl = Bounds::new(point(px(tx + 2.0), px(ty + 1.0)), size(px((fw - 4.0).max(0.0)), px(1.0)));
                    window.paint_quad(fill(hl, ca(WHITE, 90)));
                }
            },
        )
        .absolute()
        .inset_0();

        let pct = (fraction * 100.0).round().clamp(0.0, 100.0) as u32;
        let title = if ready {
            format!("LAUNCHER UPDATE {version} READY")
        } else {
            format!("DOWNLOADING LAUNCHER UPDATE {version}")
        };
        let subtitle = if ready {
            "Verified. Restart to finish.".to_owned()
        } else {
            format!("{pct}% complete")
        };

        let restart_face = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                paint_button_3d(
                    window,
                    bounds,
                    5.0,
                    c(0xFFD08F),
                    c(0xE9871F),
                    c(0x7A3C05),
                    0.0,
                    36,
                    if ready { 70 } else { 30 },
                    ACCENT,
                );
            },
        )
        .absolute()
        .inset_0();

        let restart = div()
            .id("update_restart")
            .relative()
            .w(px(88.))
            .h(px(32.))
            .flex_none()
            .cursor_pointer()
            .child(restart_face)
            .child(
                div()
                    .absolute()
                    .left(px(0.))
                    .right(px(0.))
                    .top(px(0.))
                    .h(px(29.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .font_family(platform::MONO_FONT)
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .line_height(relative(1.))
                            .text_color(c(0x1A0F02))
                            .child("RESTART"),
                    ),
            )
            .on_click(cx.listener(|this, _: &ClickEvent, _window, cx| {
                if let Err(err) = backend::apply_launcher_update_and_restart() {
                    let _ = this.ev_tx.send(Event::Log(
                        LogTag::Err,
                        format!("Could not restart with update ({err})"),
                    ));
                    let _ = this.ev_tx.send(Event::Notice {
                        text: "Could not restart with update".to_owned(),
                        level: NoticeLevel::Err,
                    });
                    cx.notify();
                } else {
                    std::process::exit(0);
                }
            }));

        Some(
            div()
                .relative()
                .w_full()
                .h(px(54.))
                .flex_none()
                .rounded(px(4.))
                .overflow_hidden()
                .child(shell)
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .pl(px(12.))
                        .pr(px(10.))
                        .pb(px(12.))
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .child(
                                    div()
                                        .font_family(platform::MONO_FONT)
                                        .text_size(px(10.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c(ACCENT))
                                        .line_height(relative(1.))
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(c(MUTED))
                                        .line_height(relative(1.))
                                        .child(subtitle),
                                ),
                        )
                        .children(if ready { Some(restart) } else { None }),
                ),
        )
    }
}

impl Render for PhoenixLauncherApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = self.now();
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(c(BG))
            .overflow_hidden()
            .font_family(platform::UI_FONT)
            .child(
                canvas(
                    |_, _, _| (),
                    |bounds, _, window, _| paint_backdrop(window, bounds),
                )
                .absolute()
                .inset_0(),
            )
            .child(self.render_titlebar())
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_hidden()
                    .child(self.render_main(now, cx))
                    .children((!self.splash_done).then(|| self.render_splash(now))),
            )
    }
}

// ---------------------------------------------------------------------------
// Canvas helpers
// ---------------------------------------------------------------------------
/// Hairline rounded outline inset by half a pixel so it sits inside `bounds`.
fn paint_outline(window: &mut Window, bounds: Bounds<Pixels>, radius: f32, color: Rgba) {
    let rect = Bounds::new(
        point(
            px(bounds.origin.x.as_f32() + 0.5),
            px(bounds.origin.y.as_f32() + 0.5),
        ),
        size(
            px((bounds.size.width.as_f32() - 1.0).max(0.0)),
            px((bounds.size.height.as_f32() - 1.0).max(0.0)),
        ),
    );
    window.paint_quad(quad(
        rect,
        Corners::all(px((radius - 0.5).max(0.0))),
        ca(0, 0),
        Edges::all(px(1.)),
        color,
        BorderStyle::Solid,
    ));
}

fn paint_circle(window: &mut Window, cx: f32, cy: f32, radius: f32, color: Rgba) {
    let bounds = Bounds::new(
        point(px(cx - radius), px(cy - radius)),
        size(px(radius * 2.0), px(radius * 2.0)),
    );
    window.paint_quad(fill(bounds, color).corner_radii(Corners::all(px(radius))));
}

/// Soft dark drop shadow under a rounded rect, built from a few stacked quads.
fn paint_shadow(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    radius: f32,
    spread: f32,
    offset_y: f32,
    alpha: u8,
) {
    let steps = 3;
    for i in (1..=steps).rev() {
        let grow = spread * i as f32 / steps as f32;
        let a = ((alpha as f32 / i as f32) * 2.0).round().min(255.0) as u8;
        let rect = Bounds::new(
            point(
                px(bounds.origin.x.as_f32() - grow),
                px(bounds.origin.y.as_f32() - grow + offset_y),
            ),
            size(
                px(bounds.size.width.as_f32() + grow * 2.0),
                px(bounds.size.height.as_f32() + grow * 2.0),
            ),
        );
        window.paint_quad(fill(rect, ca(0x000000, a)).corner_radii(Corners::all(px(radius + grow))));
    }
}

/// Colored halo around a rounded rect (neon glow).
fn paint_glow(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    radius: f32,
    spread: f32,
    color: u32,
    alpha: u8,
) {
    if alpha == 0 {
        return;
    }
    let steps = 3;
    for i in (1..=steps).rev() {
        let grow = spread * i as f32 / steps as f32;
        let a = (alpha as f32 / i as f32).round().max(1.0) as u8;
        let rect = Bounds::new(
            point(
                px(bounds.origin.x.as_f32() - grow),
                px(bounds.origin.y.as_f32() - grow),
            ),
            size(
                px(bounds.size.width.as_f32() + grow * 2.0),
                px(bounds.size.height.as_f32() + grow * 2.0),
            ),
        );
        window.paint_quad(fill(rect, ca(color, a)).corner_radii(Corners::all(px(radius + grow))));
    }
}

/// Rounded rect with a vertical gradient from `top` to `bottom`.
fn paint_vgrad(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    radius: f32,
    top: Rgba,
    bottom: Rgba,
) {
    window.paint_quad(fill(bounds, bottom).corner_radii(Corners::all(px(radius))));
    let h = bounds.size.height.as_f32() - 2.0;
    if h <= 0.5 {
        return;
    }
    let steps = (h.round() as i32).clamp(1, 96);
    let x = bounds.origin.x.as_f32() + 1.0;
    let w = (bounds.size.width.as_f32() - 2.0).max(0.0);
    for i in 0..steps {
        let t = i as f32 / (steps - 1).max(1) as f32;
        let y0 = bounds.origin.y.as_f32() + 1.0 + h * i as f32 / steps as f32;
        let y1 = bounds.origin.y.as_f32() + 1.0 + h * (i + 1) as f32 / steps as f32;
        let rect = Bounds::new(point(px(x), px(y0)), size(px(w), px((y1 - y0).max(1.0))));
        window.paint_quad(fill(rect, lerp_rgba(top, bottom, t)));
    }
}

/// Raised panel: drop shadow, dark bottom lip, gradient face, top highlight.
fn paint_panel_raised(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    radius: f32,
    top: u32,
    bottom: u32,
) {
    let x = bounds.origin.x.as_f32();
    let y = bounds.origin.y.as_f32();
    let w = bounds.size.width.as_f32();
    let h = bounds.size.height.as_f32();
    paint_shadow(window, bounds, radius, 7.0, 3.0, 60);
    let lip = Bounds::new(point(px(x), px(y + 2.5)), size(px(w), px(h)));
    window.paint_quad(fill(lip, c(0x03050A)).corner_radii(Corners::all(px(radius))));
    let face = Bounds::new(point(px(x), px(y)), size(px(w), px((h - 2.5).max(1.0))));
    paint_vgrad(window, face, radius, c(top), c(bottom));
    let hl_w = (w - radius * 2.0).max(0.0);
    let hl = Bounds::new(point(px(x + radius), px(y + 1.0)), size(px(hl_w), px(1.0)));
    window.paint_quad(fill(hl, ca(WHITE, 26)));
    paint_outline(window, face, radius, ca(WHITE, 18));
}

/// Recessed panel: dark gradient with an inner top shadow and a bottom edge light.
fn paint_panel_recessed(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    radius: f32,
    top: u32,
    bottom: u32,
) {
    let x = bounds.origin.x.as_f32();
    let y = bounds.origin.y.as_f32();
    let w = bounds.size.width.as_f32();
    let h = bounds.size.height.as_f32();
    paint_vgrad(window, bounds, radius, c(top), c(bottom));
    let sh = Bounds::new(point(px(x + 2.0), px(y + 1.0)), size(px((w - 4.0).max(0.0)), px(2.0)));
    window.paint_quad(fill(sh, ca(0x000000, 90)));
    let hl = Bounds::new(point(px(x + radius), px(y + h - 2.0)), size(px((w - radius * 2.0).max(0.0)), px(1.0)));
    window.paint_quad(fill(hl, ca(WHITE, 12)));
    paint_outline(window, bounds, radius, c(LINE));
}

/// Chunky game-menu button: glow, shadow, bottom lip, gradient face and gloss.
#[allow(clippy::too_many_arguments)]
fn paint_button_3d(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    radius: f32,
    top: Rgba,
    bottom: Rgba,
    lip_color: Rgba,
    shift: f32,
    gloss: u8,
    glow: u8,
    glow_color: u32,
) {
    let x = bounds.origin.x.as_f32();
    let y = bounds.origin.y.as_f32();
    let w = bounds.size.width.as_f32();
    let h = bounds.size.height.as_f32();
    let lip_total = 3.0;
    let face_h = (h - lip_total).max(1.0);
    let face_y = y + shift;
    let face = Bounds::new(point(px(x), px(face_y)), size(px(w), px(face_h)));
    paint_glow(window, face, radius, 8.0, glow_color, glow);
    paint_shadow(window, face, radius, 6.0, 2.0, 60);
    let lip_top = face_y + face_h;
    let lip_h = (y + h - lip_top).max(0.0);
    if lip_h > 0.0 {
        let lip = Bounds::new(point(px(x), px(lip_top - 1.0)), size(px(w), px(lip_h + 1.0)));
        window.paint_quad(fill(lip, lip_color).corner_radii(Corners::all(px(radius))));
    }
    paint_vgrad(window, face, radius, top, bottom);
    let gloss_h = (face_h * 0.44).max(2.0);
    let gloss_rect = Bounds::new(
        point(px(x + 3.0), px(face_y + 1.0)),
        size(px((w - 6.0).max(0.0)), px(gloss_h)),
    );
    window.paint_quad(
        fill(gloss_rect, ca(WHITE, gloss)).corner_radii(Corners::all(px((radius - 1.0).max(0.0)))),
    );
    let hl = Bounds::new(
        point(px(x + radius), px(face_y + 1.0)),
        size(px((w - radius * 2.0).max(0.0)), px(1.0)),
    );
    window.paint_quad(fill(hl, ca(WHITE, 130)));
}

/// Fill a circular arc band as a single anti-aliased annulus sector, used for
/// the splash ring and its tapered comet tail.
fn paint_arc(
    window: &mut Window,
    cx: f32,
    cy: f32,
    radius: f32,
    thickness: f32,
    start: f32,
    sweep: f32,
    color: Rgba,
) {
    let outer = radius + thickness * 0.5;
    let inner = (radius - thickness * 0.5).max(0.1);
    let steps = ((sweep.abs() * outer / 2.0).ceil() as usize).clamp(8, 96);
    let mut path = PathBuilder::fill();
    for i in 0..=steps {
        let angle = start + sweep * (i as f32 / steps as f32);
        let p = point(
            px(cx + angle.cos() * outer),
            px(cy + angle.sin() * outer),
        );
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    for i in (0..=steps).rev() {
        let angle = start + sweep * (i as f32 / steps as f32);
        path.line_to(point(
            px(cx + angle.cos() * inner),
            px(cy + angle.sin() * inner),
        ));
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// Outline of the GHOST ghost mark in its 100x110 design box.
fn ghost_outline() -> &'static [(f32, f32)] {
    static OUTLINE: std::sync::OnceLock<Vec<(f32, f32)>> = std::sync::OnceLock::new();
    OUTLINE.get_or_init(|| {
        use std::f32::consts::PI;
        let mut pts = Vec::new();
        // Rounded dome on top, left to right.
        for i in 0..=24 {
            let a = PI + PI * (i as f32 / 24.0);
            pts.push((50.0 + 40.0 * a.cos(), 46.0 + 36.0 * a.sin()));
        }
        // Right side.
        pts.push((90.0, 88.0));
        // Four skirt scallops, right to left.
        for k in 0..4 {
            let cx = 80.0 - 20.0 * k as f32;
            for i in 1..=8 {
                let a = PI * (i as f32 / 8.0);
                pts.push((cx + 10.0 * a.cos(), 88.0 + 12.0 * a.sin()));
            }
        }
        pts
    })
}

/// True when a design-space point is inside one of the two ghost eyes.
fn in_ghost_eye(x: f32, y: f32) -> bool {
    GHOST_EYES.iter().any(|&(ex, ey)| {
        let dx = (x - ex) / 7.0;
        let dy = (y - ey) / 9.0;
        dx * dx + dy * dy <= 1.0
    })
}

/// Fill an ellipse with an anti-aliased vector path.
fn paint_ellipse(
    window: &mut Window,
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    color: Rgba,
) {
    let mut path = PathBuilder::fill();
    for i in 0..24 {
        let a = std::f32::consts::TAU * (i as f32 / 24.0);
        let p = point(px(cx + rx * a.cos()), px(cy + ry * a.sin()));
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// Paint the GHOST ghost mark centered on (center_x, center_y) at `height`
/// pixels tall. The body uses `color`; the eyes use `eye_color`.
fn paint_ghost(
    window: &mut Window,
    center_x: f32,
    center_y: f32,
    height: f32,
    color: Rgba,
    eye_color: Rgba,
) {
    let scale = height / 110.0;
    let origin_x = center_x - 50.0 * scale;
    let origin_y = center_y - 55.0 * scale;
    let mut path = PathBuilder::fill();
    for (index, (x, y)) in ghost_outline().iter().enumerate() {
        let p = point(px(origin_x + x * scale), px(origin_y + y * scale));
        if index == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
    for &(ex, ey) in &GHOST_EYES {
        paint_ellipse(
            window,
            origin_x + ex * scale,
            origin_y + ey * scale,
            7.0 * scale,
            9.0 * scale,
            eye_color,
        );
    }
}

/// Full-window backdrop: flat dark surface with a faint blueprint grid and a
/// soft amber wash at the top. Kept quiet so text stays easy to read.
fn paint_backdrop(window: &mut Window, bounds: Bounds<Pixels>) {
    window.paint_quad(fill(bounds, c(BG)));
    let left = bounds.origin.x.as_f32();
    let top = bounds.origin.y.as_f32();
    let w = bounds.size.width.as_f32();
    let h = bounds.size.height.as_f32();

    // Soft top wash.
    for i in 0..8 {
        let band_h = 22.0;
        let band = Bounds::new(
            point(px(left), px(top + i as f32 * band_h)),
            size(px(w), px(band_h)),
        );
        window.paint_quad(fill(band, ca(ACCENT, (9 - i) as u8)));
    }

    // Blueprint grid.
    let step = 40.0;
    let grid_color = ca(0x8FA3B8, 7);
    let mut x = left + 12.0;
    while x < left + w {
        window.paint_quad(fill(
            Bounds::new(point(px(x), px(top)), size(px(1.0), px(h))),
            grid_color,
        ));
        x += step;
    }
    let mut y = top + 12.0;
    while y < top + h {
        window.paint_quad(fill(
            Bounds::new(point(px(left), px(y)), size(px(w), px(1.0))),
            grid_color,
        ));
        y += step;
    }

    // Faint amber light pooled behind the header badge.
    for i in (0..4).rev() {
        let r = 46.0 + i as f32 * 22.0;
        paint_circle(window, left + 40.0, top + 66.0, r, ca(ACCENT, 4));
    }

    // Darker bands toward the bottom give the backdrop depth.
    for i in 0..10 {
        let band_h = 12.0;
        let y = top + h - (i + 1) as f32 * band_h;
        window.paint_quad(fill(
            Bounds::new(point(px(left), px(y)), size(px(w), px(band_h))),
            ca(0x000000, (10 + i * 5) as u8),
        ));
    }
}

/// Instagram glyph: rounded-square camera outline, lens ring and corner dot.
fn paint_instagram_mark(
    window: &mut Window,
    origin_x: f32,
    origin_y: f32,
    side: f32,
    color: Rgba,
) {
    let pad = side * 0.06;
    let rect = Bounds::new(
        point(px(origin_x + pad), px(origin_y + pad)),
        size(px(side - pad * 2.0), px(side - pad * 2.0)),
    );
    paint_outline(window, rect, side * 0.28, color);
    let cx = origin_x + side * 0.5;
    let cy = origin_y + side * 0.5;
    paint_arc(window, cx, cy, side * 0.22, side * 0.13, 0.0, TAU, color);
    paint_circle(
        window,
        origin_x + side * 0.74,
        origin_y + side * 0.26,
        side * 0.075,
        color,
    );
}

// ---------------------------------------------------------------------------
// Window icon (runtime SDF-rasterized HICON; no .rc toolchain available)
// ---------------------------------------------------------------------------
#[cfg(target_os = "windows")]
fn apply_runtime_icon() {
    std::thread::spawn(|| {
        let big = render_icon_rgba(256);
        let small = render_icon_rgba(32);
        for _ in 0..80 {
            if let Some(hwnd) = find_own_window() {
                set_window_icons(hwnd, &big, &small);
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    });
}

#[cfg(not(target_os = "windows"))]
fn apply_runtime_icon() {}

#[cfg(target_os = "windows")]
fn find_own_window() -> Option<HWND> {
    struct Search {
        pid: u32,
        hwnd: HWND,
    }

    unsafe extern "system" fn callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
        unsafe {
            let search = &mut *(lparam as *mut Search);
            if IsWindowVisible(hwnd) != 0 {
                let mut pid = 0u32;
                GetWindowThreadProcessId(hwnd, &mut pid);
                if pid == search.pid {
                    let len = GetWindowTextLengthW(hwnd);
                    if len > 0 {
                        let mut buf = vec![0u16; len as usize + 1];
                        let n = GetWindowTextW(hwnd, buf.as_mut_ptr(), len + 1);
                        if n > 0 && String::from_utf16_lossy(&buf[..n as usize]) == "Discord Phoenix Launcher" {
                            search.hwnd = hwnd;
                            return 0;
                        }
                    }
                }
            }
        }
        1
    }

    let mut search = Search {
        pid: unsafe { GetCurrentProcessId() },
        hwnd: std::ptr::null_mut(),
    };
    unsafe {
        EnumWindows(Some(callback), &mut search as *mut Search as LPARAM);
    }
    if search.hwnd.is_null() {
        None
    } else {
        Some(search.hwnd)
    }
}

#[cfg(target_os = "windows")]
fn premultiplied_channel(channel: u8, alpha: u8) -> u8 {
    ((channel as u32 * alpha as u32 + 127) / 255) as u8
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn rounded_rect_sdf(
    x: f32,
    y: f32,
    cx: f32,
    cy: f32,
    half_w: f32,
    half_h: f32,
    radius: f32,
) -> f32 {
    let qx = (x - cx).abs() - (half_w - radius);
    let qy = (y - cy).abs() - (half_h - radius);
    let ax = qx.max(0.0);
    let ay = qy.max(0.0);
    (ax * ax + ay * ay).sqrt() + qx.max(qy).min(0.0) - radius
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn point_in_polygon(px: f32, py: f32, polygon: &[(f32, f32)]) -> bool {
    let mut inside = false;
    let n = polygon.len();
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = polygon[i];
        let (xj, yj) = polygon[j];
        if (yi > py) != (yj > py) {
            let x_cross = (xj - xi) * (py - yi) / (yj - yi) + xi;
            if px < x_cross {
                inside = !inside;
            }
        }
        j = i;
    }
    inside
}

/// Test a 256-space icon pixel against the GHOST ghost mark, which is centered
/// on the tile and scaled to 72% of the tile height. The eyes are cut out.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn icon_mark_contains(x: f32, y: f32) -> bool {
    let scale = (256.0 * 0.72) / 110.0;
    let dx = (x - 128.0) / scale + 50.0;
    let dy = (y - 128.0) / scale + 55.0;
    point_in_polygon(dx, dy, ghost_outline()) && !in_ghost_eye(dx, dy)
}

/// Tile fill in 256-space: deep night-to-indigo vertical gradient with a cool
/// sheen top-left and a violet glow rising from the lower center.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn icon_background(x: f32, y: f32) -> (f32, f32, f32) {
    let tx = x / 256.0;
    let ty = y / 256.0;
    let mut r = 30.0 + (16.0 - 30.0) * ty;
    let mut g = 26.0 + (13.0 - 26.0) * ty;
    let mut b = 46.0 + (34.0 - 46.0) * ty;
    r += (0.52 - tx) * 9.0;
    g += (0.52 - tx) * 7.0;
    b += (0.52 - tx) * 10.0;

    let dx = (x - 98.0) / 140.0;
    let dy = (y - 206.0) / 132.0;
    let d2 = dx * dx + dy * dy;
    if d2 < 1.0 {
        let glow = (1.0 - d2).powf(1.35);
        r += 92.0 * glow;
        g += 44.0 * glow;
        b += 150.0 * glow;
    }

    let dx2 = (x - 60.0) / 170.0;
    let dy2 = (y - 40.0) / 150.0;
    let d3 = dx2 * dx2 + dy2 * dy2;
    if d3 < 1.0 {
        let sheen = (1.0 - d3).powf(1.6);
        r += 10.0 * sheen;
        g += 8.0 * sheen;
        b += 16.0 * sheen;
    }
    (r.clamp(0.0, 255.0), g.clamp(0.0, 255.0), b.clamp(0.0, 255.0))
}

/// Rasterize the icon at `size` x `size` (straight RGBA) with analytic
/// signed-distance coverage for the rounded tile and supersampled edges for
/// the mark. The white ghost mark is evaluated as vector geometry at every
/// pixel instead of being scaled down from a bitmap, so small sizes stay sharp.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn render_icon_rgba(size: u32) -> Vec<u8> {
    let size = size.max(1);
    let samples: u32 = if size >= 128 {
        6
    } else if size >= 32 {
        8
    } else {
        10
    };
    let scale = 256.0 / size as f32;
    let step = 1.0 / samples as f32;
    let mut out = vec![0u8; (size * size * 4) as usize];

    for oy in 0..size {
        for ox in 0..size {
            let mut sum_r = 0.0f32;
            let mut sum_g = 0.0f32;
            let mut sum_b = 0.0f32;
            let mut sum_a = 0.0f32;
            for sy in 0..samples {
                for sx in 0..samples {
                    let x = (ox as f32 + (sx as f32 + 0.5) * step) * scale;
                    let y = (oy as f32 + (sy as f32 + 0.5) * step) * scale;
                    let distance = rounded_rect_sdf(x, y, 128.0, 128.0, 124.0, 124.0, 56.0);
                    let coverage = (0.5 - distance).clamp(0.0, 1.0);
                    if coverage <= 0.0 {
                        continue;
                    }
                    let (mut r, mut g, mut b) = icon_background(x, y);
                    if distance > -2.4 {
                        let rim = (1.0 - (-distance) / 2.4).clamp(0.0, 1.0) * 0.16;
                        r += (255.0 - r) * rim;
                        g += (255.0 - g) * rim;
                        b += (255.0 - b) * rim;
                    }
                    if distance > -1.2 {
                        let edge = (1.0 - (-distance) / 1.2).clamp(0.0, 1.0) * 0.22;
                        r *= 1.0 - edge;
                        g *= 1.0 - edge;
                        b *= 1.0 - edge;
                    }
                    if icon_mark_contains(x, y) {
                        r = 255.0;
                        g = 255.0;
                        b = 255.0;
                    }
                    sum_r += r * coverage;
                    sum_g += g * coverage;
                    sum_b += b * coverage;
                    sum_a += coverage;
                }
            }
            let total = (samples * samples) as f32;
            let alpha = sum_a / total;
            if alpha > 0.0 {
                let index = ((oy * size + ox) * 4) as usize;
                out[index] = (sum_r / sum_a).round().clamp(0.0, 255.0) as u8;
                out[index + 1] = (sum_g / sum_a).round().clamp(0.0, 255.0) as u8;
                out[index + 2] = (sum_b / sum_a).round().clamp(0.0, 255.0) as u8;
                out[index + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// Build a 32-bit ARGB icon DIB (BITMAPINFOHEADER + premultiplied BGRA
/// bottom-up pixels + AND mask) from straight RGBA pixels at `size` x `size`.
#[cfg(target_os = "windows")]
fn make_icon_dib(rgba: &[u8], size: u32) -> Vec<u8> {
    let out_n = size as usize;
    assert_eq!(rgba.len(), out_n * out_n * 4);
    let mask_stride = ((out_n + 31) / 32) * 4;
    let mut dib = Vec::with_capacity(40 + out_n * out_n * 4 + mask_stride * out_n);
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&(size as i32).to_le_bytes());
    dib.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&32u16.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&((out_n * out_n * 4) as u32).to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());

    for y in (0..out_n).rev() {
        for x in 0..out_n {
            let idx = (y * out_n + x) * 4;
            let a = rgba[idx + 3];
            dib.push(premultiplied_channel(rgba[idx + 2], a));
            dib.push(premultiplied_channel(rgba[idx + 1], a));
            dib.push(premultiplied_channel(rgba[idx], a));
            dib.push(a);
        }
    }
    for y in (0..out_n).rev() {
        let mut row = vec![0u8; mask_stride];
        for x in 0..out_n {
            if rgba[(y * out_n + x) * 4 + 3] == 0 {
                row[x / 8] |= 0x80 >> (x % 8);
            }
        }
        dib.extend_from_slice(&row);
    }
    dib
}

#[cfg(target_os = "windows")]
fn create_hicon(rgba: &[u8], size: u32) -> Option<HICON> {
    let dib = make_icon_dib(rgba, size);
    let icon = unsafe {
        CreateIconFromResourceEx(
            dib.as_ptr(),
            dib.len() as u32,
            1,
            0x0003_0000,
            size as i32,
            size as i32,
            0,
        )
    };
    if icon.is_null() { None } else { Some(icon) }
}

#[cfg(target_os = "windows")]
fn set_window_icons(hwnd: HWND, big_rgba: &[u8], small_rgba: &[u8]) {
    let big = create_hicon(big_rgba, 256);
    let small = create_hicon(small_rgba, 32);
    unsafe {
        // The window keeps these HICON handles for its lifetime; destroying
        // them right after WM_SETICON would leave the window pointing at a
        // freed icon, so they intentionally live until process exit.
        if let Some(icon) = big {
            SendMessageW(hwnd, WM_SETICON, ICON_BIG as WPARAM, icon as LPARAM);
        }
        if let Some(icon) = small {
            SendMessageW(hwnd, WM_SETICON, ICON_SMALL as WPARAM, icon as LPARAM);
        }
    }
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------
fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            configure_theme(cx);
            apply_runtime_icon();

            let options = WindowOptions {
                titlebar: Some(TitlebarOptions {
                    title: Some("Discord Phoenix Launcher".into()),
                    appears_transparent: true,
                    traffic_light_position: {
                        #[cfg(target_os = "macos")]
                        {
                            Some(point(px(12.), px(9.)))
                        }
                        #[cfg(not(target_os = "macos"))]
                        {
                            None
                        }
                    },
                }),
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(420.), px(492.)),
                    cx,
                ))),
                focus: true,
                show: true,
                is_resizable: false,
                is_minimizable: true,
                app_id: Some("discord-phoenix-launcher".into()),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| PhoenixLauncherApp::new(window, cx))
            })
            .detach_and_log_err(cx);
        });
}
