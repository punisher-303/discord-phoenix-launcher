#![cfg_attr(all(not(debug_assertions), target_os = "windows"), windows_subsystem = "windows")]

// Discord Phoenix Launcher - futuristic HUD control surface for switching between the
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

use backend::{Env, Gate, OpOutcome, Status};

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
const BG: u32 = 0x06060D;
const CARD: u32 = 0x0E0E1C;
const CARD_2: u32 = 0x16162A;
const TRACK: u32 = 0x0A0A16;
const BORDER: u32 = 0x20204A;
const TEXT: u32 = 0xF2F2FF;
const MUTED: u32 = 0x9C9CC8;
const DIM: u32 = 0x5E5E8A;
const ACCENT: u32 = 0x7C5CFF;
const ACCENT_HOT: u32 = 0xB49CFF;
const ACCENT_DARK: u32 = 0x4B2FD6;
const CYAN: u32 = 0x3BE8FF;
const OK: u32 = 0x3EE08F;
const WARN: u32 = 0xF5C451;
const ERR: u32 = 0xFF4D7A;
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

fn ease_out_cubic(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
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
        Tone::Ok | Tone::Info | Tone::Busy => 0xEAE8F0,
        Tone::Warn => 0xF0C878,
        Tone::Err => 0xFF8A9B,
    }
}

fn tone_dot(tone: Tone) -> u32 {
    match tone {
        Tone::Ok => OK,
        Tone::Info => 0x817E8B,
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
            LogTag::Info => 0x6E6B78,
            LogTag::Action => 0xA9A6B2,
            LogTag::Ok => OK,
            LogTag::Warn => WARN,
            LogTag::Err => ERR,
        }
    }

    fn text_color(self) -> u32 {
        match self {
            LogTag::Info => 0xC4C1CC,
            LogTag::Action => 0xF0EEF4,
            LogTag::Ok => 0x8FDDB4,
            LogTag::Warn => 0xEAC26A,
            LogTag::Err => 0xFF8093,
        }
    }
}

enum Cmd {
    Launch(Mode),
}

enum Event {
    Status(Status),
    Log(LogTag, String),
    Progress { fraction: f32, text: String },
    Done,
    Notice { text: String, level: NoticeLevel },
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

/// Opacity/scale inputs for the startup splash on a given frame.
struct SplashFrame {
    bg: f32,
    content: f32,
    exit: f32,
}

struct PhoenixLauncherApp {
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
    preferred_mode: Option<Mode>,
    switch_hover_half: Option<Mode>,
    log_scroll: ScrollHandle,
    thumb_tween: Tween,
    vis_tween: Tween,
    launch_hover_tween: Tween,
    discord_hover_tween: Tween,
    progress_tween: Tween,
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
            let env = env.clone();
            std::thread::spawn(move || worker_loop(env, cmd_rx, ev_tx));
        }

        let app = Self {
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
            preferred_mode: None,
            switch_hover_half: None,
            log_scroll: ScrollHandle::new(),
            thumb_tween: Tween::default(),
            vis_tween: Tween::default(),
            launch_hover_tween: Tween::default(),
            discord_hover_tween: Tween::default(),
            progress_tween: Tween::default(),
        };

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
                        }
                        Event::Notice { text, level } => {
                            self.notice = Some(Notice {
                                text,
                                level,
                                until: now + 5.0,
                            });
                        }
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

    fn switch_enabled(&self) -> bool {
        !self.busy && self.loaded && (self.status.ok || self.phoenix_install_missing())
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
            return (mode == Mode::Phoenix && self.phoenix_install_missing())
                .then_some(Mode::Phoenix);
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
                } else if let Some((pid, _, _)) = s.session.phoenix.first() {
                    StatusLine {
                        text: format!("Phoenix running · PID {pid}"),
                        tone: Tone::Ok,
                        pulse: true,
                    }
                } else {
                    StatusLine {
                        text: "Phoenix active".to_owned(),
                        tone: Tone::Ok,
                        pulse: false,
                    }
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
                } else if !s.session.legacy.is_empty() {
                    StatusLine {
                        text: "Legacy running".to_owned(),
                        tone: Tone::Ok,
                        pulse: true,
                    }
                } else {
                    StatusLine {
                        text: "Legacy active".to_owned(),
                        tone: Tone::Info,
                        pulse: false,
                    }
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
            exit: out,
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
    }

    fn tick(&mut self, cx: &mut Context<Self>) -> Duration {
        let now = self.now();
        let mut dirty = self.poll_events(now);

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

        self.sync_tweens(now);
        let tweens = [
            &mut self.thumb_tween,
            &mut self.vis_tween,
            &mut self.launch_hover_tween,
            &mut self.discord_hover_tween,
            &mut self.progress_tween,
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
        // The ambient backdrop and glows always animate, so repaint each tick.
        let _ = (dirty, animating, pulsing);
        cx.notify();
        if splash_animating || self.busy {
            Duration::from_millis(16)
        } else {
            Duration::from_millis(40)
        }
    }

    /// Segmented switch click: selection only. The active client is not
    /// touched here; Launch applies the selected mode (check/patch/restore)
    /// and then starts it.
    fn select_mode(&mut self, cx: &mut Context<Self>, target: Mode) {
        if self.busy || self.selected_mode() == Some(target) {
            return;
        }
        if !self.status.ok && target != Mode::Phoenix {
            return;
        }
        self.preferred_mode = Some(target);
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
    // Startup splash: pulsing rings around the GHOST emblem, then a soft fade
    // into the control surface.
    // -----------------------------------------------------------------------
    fn render_splash(&self, now: f64) -> impl IntoElement {
        let frame = self.splash_frame(now);
        let alpha = frame.content.clamp(0.0, 1.0);
        let bg_alpha = frame.bg.clamp(0.0, 1.0);
        let intro = smoothstep((now / 0.45) as f32);
        let scale = (0.88 + 0.12 * ease_out_cubic(intro)) * (1.0 + 0.08 * frame.exit);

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

                // Expanding echo rings.
                for i in 0..3 {
                    let phase = ((now * 0.62 + i as f64 / 3.0) % 1.0) as f32;
                    let radius = (24.0 + phase * 42.0) * scale;
                    paint_arc(
                        window,
                        cx,
                        cy,
                        radius,
                        1.2,
                        0.0,
                        TAU,
                        fade(c(CYAN), alpha * (1.0 - phase) * 0.45),
                    );
                }

                // Quiet orbit ring and two spinning arcs.
                paint_arc(window, cx, cy, 31.0 * scale, 1.2, 0.0, TAU, fade(c(0x22224A), alpha));
                let head = (now as f32) * 2.1;
                paint_arc(window, cx, cy, 31.0 * scale, 2.6, head, 1.7, fade(c(ACCENT), alpha));
                paint_arc(
                    window,
                    cx,
                    cy,
                    31.0 * scale,
                    2.0,
                    head + TAU * 0.64,
                    0.85,
                    fade(c(CYAN), alpha * 0.9),
                );

                paint_ghost(
                    window,
                    cx,
                    cy,
                    34.0 * scale,
                    fade(c(TEXT), alpha),
                    fade(c(BG), alpha),
                );
            },
        )
        .absolute()
        .inset_0();

        let dots = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let left = bounds.origin.x.as_f32();
                let cy = bounds.origin.y.as_f32() + bounds.size.height.as_f32() * 0.5;
                for i in 0..3 {
                    let phase = (now * 3.0 - i as f64 * 0.24) as f32;
                    let pulse = ((phase.sin() * 0.5 + 0.5) as f32).powf(1.7);
                    let dot_a = (0.2 + 0.8 * pulse) * alpha;
                    paint_circle(
                        window,
                        left + 3.0 + i as f32 * 8.5,
                        cy,
                        1.9,
                        fade(c(CYAN), dot_a),
                    );
                }
            },
        )
        .w(px(26.))
        .h(px(6.));

        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .child(backdrop)
            .child(
                div()
                    .relative()
                    .w(px(124.))
                    .h(px(124.))
                    .flex_none()
                    .child(emblem),
            )
            .child(
                div()
                    .mt(px(2.))
                    .font_family(platform::MONO_FONT)
                    .text_size(px(9.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ca(CYAN, (alpha * 220.0) as u8))
                    .line_height(relative(1.))
                    .child("GHOST // PHOENIX"),
            )
            .child(
                div()
                    .mt(px(8.))
                    .text_size(px(19.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(fade(c(TEXT), alpha))
                    .line_height(relative(1.))
                    .child("Discord Phoenix Launcher"),
            )
            .child(
                div()
                    .mt(px(14.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .font_family(platform::MONO_FONT)
                            .text_size(px(9.5))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(ca(DIM, (alpha * 255.0) as u8))
                            .line_height(relative(1.))
                            .child("INITIALIZING"),
                    )
                    .child(dots),
            )
    }

    // -----------------------------------------------------------------------
    // Title bar: compact HUD strip with brand tag and window controls
    // -----------------------------------------------------------------------
    fn render_titlebar(&self) -> impl IntoElement {
        let bar = div()
            .w_full()
            .h(px(36.))
            .flex()
            .flex_row()
            .items_center()
            .border_b_1()
            .border_color(c(0x181834))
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
                            .w(px(18.))
                            .h(px(18.))
                            .flex_none()
                            .child(
                                canvas(
                                    |_, _, _| (),
                                    |bounds, _, window, _| {
                                        let left = bounds.origin.x.as_f32();
                                        let top = bounds.origin.y.as_f32();
                                        let w = bounds.size.width.as_f32();
                                        let h = bounds.size.height.as_f32();
                                        let radius = 5.0;
                                        let tile = Bounds::new(
                                            point(px(left), px(top)),
                                            size(px(w), px(h)),
                                        );
                                        window.paint_quad(
                                            fill(tile, c(0x14142C))
                                                .corner_radii(Corners::all(px(radius))),
                                        );
                                        paint_ghost(
                                            window,
                                            left + w * 0.5,
                                            top + h * 0.5,
                                            w * 0.68,
                                            c(TEXT),
                                            c(0x14142C),
                                        );
                                        paint_outline(window, tile, radius, c(0x32326A));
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
                            .font_weight(FontWeight::BOLD)
                            .text_color(c(ACCENT_HOT))
                            .line_height(relative(1.))
                            .child("GHOST"),
                    )
                    .child(
                        div()
                            .font_family(platform::MONO_FONT)
                            .text_size(px(10.))
                            .text_color(c(0x3A3A66))
                            .line_height(relative(1.))
                            .child("/"),
                    )
                    .child(
                        div()
                            .font_family(platform::MONO_FONT)
                            .text_size(px(10.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(c(0x7A7AA8))
                            .line_height(relative(1.))
                            .child("PHOENIX LAUNCHER"),
                    ),
            );
        if platform::CUSTOM_WINDOW_CONTROLS {
            bar.child(
                div()
                    .id("phoenix_min")
                    .w(px(42.))
                    .h(px(36.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .window_control_area(WindowControlArea::Min)
                    .text_color(c(MUTED))
                    .hover(|s| s.bg(ca(ACCENT, 70)).text_color(c(WHITE)))
                    .child(Icon::new(IconName::WindowMinimize).small()),
            )
            .child(
                div()
                    .id("phoenix_close")
                    .w(px(42.))
                    .h(px(36.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .window_control_area(WindowControlArea::Close)
                    .text_color(c(MUTED))
                    .hover(|s| s.bg(c(0xFF3D6E)).text_color(c(WHITE)))
                    .child(Icon::new(IconName::WindowClose).small()),
            )
        } else {
            bar
        }
    }

    // -----------------------------------------------------------------------
    // Header: animated ring emblem with brand label and client build
    // -----------------------------------------------------------------------
    fn render_header(&self, now: f64) -> impl IntoElement {
        let emblem = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let left = bounds.origin.x.as_f32();
                let top = bounds.origin.y.as_f32();
                let w = bounds.size.width.as_f32();
                let h = bounds.size.height.as_f32();
                let cx = left + w * 0.5;
                let cy = top + h * 0.5;
                let side = w.min(h);

                paint_radial_glow(window, cx, cy, side * 0.62, ca(ACCENT, 255), 10);

                // Ring track and three orbiting arcs.
                let r = side * 0.44;
                paint_arc(window, cx, cy, r, 1.0, 0.0, TAU, ca(ACCENT, 46));
                let head = (now as f32) * 0.95;
                for i in 0..3 {
                    let a0 = head + i as f32 * TAU / 3.0;
                    paint_arc(window, cx, cy, r, 1.6, a0, 0.85, ca(ACCENT_HOT, 190));
                }

                // Inner glass disc and ghost emblem.
                paint_circle(window, cx, cy, side * 0.35, c(CARD_2));
                paint_arc(window, cx, cy, side * 0.35, 1.0, 0.0, TAU, ca(ACCENT_HOT, 96));
                paint_ghost(window, cx, cy, side * 0.42, c(ACCENT_HOT), c(CARD_2));
            },
        )
        .w(px(54.))
        .h(px(54.))
        .flex_none();

        let subtitle = if self.status.ok && !self.status.build_name.is_empty() {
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
            .child(emblem)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .font_family(platform::MONO_FONT)
                            .text_size(px(9.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(CYAN))
                            .line_height(relative(1.))
                            .child("GHOST // SYSTEM READY"),
                    )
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
                            .font_family(platform::MONO_FONT)
                            .text_size(px(9.5))
                            .text_color(c(0x6E6EA0))
                            .line_height(relative(1.))
                            .child(subtitle),
                    ),
            )
    }

    // -----------------------------------------------------------------------
    // Mode selector: two HUD cards with neon edges and animated glow
    // -----------------------------------------------------------------------
    fn render_selector(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = self.switch_enabled();
        let t = self.thumb_tween.value;
        let vis = self.vis_tween.value;
        let hover_half = self.switch_hover_half;

        let mut row = div().w_full().flex_none().flex().flex_row().gap(px(10.));
        for (title, caption, mode) in [
            ("LEGACY", "Standard client", Mode::Legacy),
            ("PHOENIX", "Patched client", Mode::Phoenix),
        ] {
            let i = if mode == Mode::Phoenix { 1.0 } else { 0.0 };
            let sel = ((1.0 - (t - i).abs()).clamp(0.0, 1.0)) * vis;
            let hovered = enabled && hover_half == Some(mode);
            let hover_amt = if hovered { 1.0 } else { 0.0 };
            let dim = if enabled { 1.0 } else { 0.42 };
            let id_str = if mode == Mode::Phoenix {
                "phoenix_mode_phoenix"
            } else {
                "phoenix_mode_legacy"
            };

            let shell = canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    window.paint_quad(fill(bounds, c(CARD)).corner_radii(Corners::all(px(14.))));
                    if sel > 0.01 {
                        window.paint_quad(
                            fill(bounds, ca(ACCENT, (34.0 * sel * dim) as u8))
                                .corner_radii(Corners::all(px(14.))),
                        );
                    }
                    if hover_amt > 0.0 {
                        window.paint_quad(
                            fill(bounds, ca(WHITE, 8)).corner_radii(Corners::all(px(14.))),
                        );
                    }
                    let border = lerp_color(0x1E1E42, ACCENT_HOT, sel.max(hover_amt * 0.45));
                    paint_outline(window, bounds, 14.0, border);
                    paint_brackets(
                        window,
                        bounds,
                        7.0,
                        8.0,
                        1.4,
                        ca(ACCENT_HOT, (sel * 170.0 + hover_amt * 60.0) as u8),
                    );
                    if sel > 0.01 {
                        let w = bounds.size.width.as_f32();
                        let h = bounds.size.height.as_f32();
                        let bx = bounds.origin.x.as_f32() + 16.0;
                        let by = bounds.origin.y.as_f32() + h - 8.0;
                        let bar = Bounds::new(
                            point(px(bx), px(by)),
                            size(px((w - 32.0) * sel * dim), px(2.0)),
                        );
                        window.paint_quad(
                            fill(bar, c(ACCENT_HOT)).corner_radii(Corners::all(px(1.))),
                        );
                    }
                },
            )
            .absolute()
            .inset_0();

            let m = mode;
            let icon = canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let left = bounds.origin.x.as_f32();
                    let top = bounds.origin.y.as_f32();
                    let w = bounds.size.width.as_f32();
                    let h = bounds.size.height.as_f32();
                    let cx = left + w * 0.5;
                    let cy = top + h * 0.5;
                    if m == Mode::Phoenix {
                        let color = lerp_rgba(c(MUTED), c(ACCENT_HOT), sel);
                        paint_ghost(window, cx, cy, h * 0.92, color, c(CARD));
                    } else {
                        let color = lerp_rgba(c(MUTED), c(TEXT), sel);
                        let bw = w * 0.78;
                        let bh = h * 0.56;
                        let rect = Bounds::new(
                            point(px(cx - bw * 0.5), px(cy - bh * 0.5 - 1.0)),
                            size(px(bw), px(bh)),
                        );
                        paint_outline(window, rect, 2.5, color);
                        window.paint_quad(fill(
                            Bounds::new(
                                point(px(cx - 1.0), px(rect.origin.y.as_f32() + bh)),
                                size(px(2.0), px(h * 0.12)),
                            ),
                            color,
                        ));
                        window.paint_quad(fill(
                            Bounds::new(
                                point(px(cx - bw * 0.26), px(cy + h * 0.30)),
                                size(px(bw * 0.52), px(1.6)),
                            ),
                            color,
                        ));
                    }
                },
            )
            .w(px(22.))
            .h(px(22.))
            .flex_none();

            let title_color = lerp_rgba(c(if enabled { 0x8C8CBC } else { 0x4A4A74 }), c(WHITE), sel);
            let caption_color =
                lerp_rgba(c(if enabled { 0x5E5E8E } else { 0x3C3C60 }), c(ACCENT_HOT), sel);

            let mut card = div()
                .id(id_str)
                .relative()
                .flex_1()
                .h(px(70.))
                .rounded(px(14.))
                .overflow_hidden()
                .child(shell)
                .child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(10.))
                        .px(px(13.))
                        .child(icon)
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .font_family(platform::MONO_FONT)
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::BOLD)
                                        .line_height(relative(1.))
                                        .text_color(title_color)
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .text_size(px(9.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .line_height(relative(1.))
                                        .text_color(caption_color)
                                        .child(caption),
                                ),
                        )
                        .child(div().flex_1())
                        .child(
                            div()
                                .w(px(6.))
                                .h(px(6.))
                                .flex_none()
                                .rounded(px(3.))
                                .bg(Rgba {
                                    a: sel * 0.95,
                                    ..c(CYAN)
                                }),
                        ),
                );

            if enabled {
                card = card
                    .cursor_pointer()
                    .on_hover(cx.listener(move |this, hovered: &bool, _window, cx| {
                        let next = if *hovered {
                            Some(m)
                        } else if this.switch_hover_half == Some(m) {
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
                        this.select_mode(cx, m);
                    }));
            }
            row = row.child(card);
        }
        row
    }

    // -----------------------------------------------------------------------
    // Command bar: live status indicator, progress line and Launch button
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
        let text_right = if show_launch { 126.0 } else { 12.0 };

        let shell = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let left = bounds.origin.x.as_f32();
                let top = bounds.origin.y.as_f32();
                let w = bounds.size.width.as_f32();
                let h = bounds.size.height.as_f32();
                let fill_color = if notice_on { ca(WARN, 12) } else { c(CARD) };
                window.paint_quad(fill(bounds, fill_color).corner_radii(Corners::all(px(14.))));
                paint_outline(
                    window,
                    bounds,
                    14.0,
                    if notice_on { ca(WARN, 130) } else { c(0x20204A) },
                );

                let cy = top + h * 0.5 - if has_progress { 4.0 } else { 0.0 };
                let dx = left + 22.0;
                if pulse {
                    let phase = (now * 1.15).fract() as f32;
                    let breathe = 0.5 + 0.5 * (phase * TAU).cos();
                    paint_circle(window, dx, cy, 6.0, ca(OK, (18.0 + 70.0 * breathe) as u8));
                    paint_circle(window, dx, cy, 3.0, c(OK));
                } else if busy || tone == Tone::Busy {
                    for k in 0..3 {
                        let a0 = (now as f32) * 5.5 + k as f32 * TAU / 3.0;
                        paint_arc(
                            window,
                            dx,
                            cy,
                            5.2,
                            1.6,
                            a0,
                            TAU / 4.0,
                            c(if k == 0 { CYAN } else { ACCENT_HOT }),
                        );
                    }
                } else {
                    let dot = tone_dot(tone);
                    paint_circle(window, dx, cy, 5.2, ca(dot, 40));
                    paint_circle(window, dx, cy, 2.8, c(dot));
                }

                if has_progress {
                    let tx = left + 14.0;
                    let tw = (w - 28.0).max(0.0);
                    let ty = top + h - 9.0;
                    let track = Bounds::new(point(px(tx), px(ty)), size(px(tw), px(2.6)));
                    window.paint_quad(fill(track, c(0x18183A)).corner_radii(Corners::all(px(1.3))));
                    let fw = (tw * progress_t).max(3.0).min(tw);
                    let bar = Bounds::new(point(px(tx), px(ty)), size(px(fw), px(2.6)));
                    window.paint_quad(fill(bar, c(ACCENT_HOT)).corner_radii(Corners::all(px(1.3))));
                    paint_circle(window, tx + fw, ty + 1.3, 2.4, c(CYAN));
                }
            },
        )
        .absolute()
        .inset_0();

        let mut row = div()
            .relative()
            .w_full()
            .h(px(56.))
            .flex_none()
            .child(shell)
            .child(
                div()
                    .absolute()
                    .left(px(40.))
                    .right(px(text_right))
                    .top(px(2.))
                    .bottom(px(if has_progress { 12. } else { 2. }))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .child(
                        div()
                            .w_full()
                            .text_size(px(11.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .line_height(relative(1.2))
                            .text_color(c(tone_color(tone)))
                            .whitespace_normal()
                            .child(line.text.clone()),
                    ),
            );

        if show_launch {
            let button_canvas = canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let left = bounds.origin.x.as_f32();
                    let top = bounds.origin.y.as_f32() + if launch_down { 1.5 } else { 0.0 };
                    let w = bounds.size.width.as_f32();
                    let h = bounds.size.height.as_f32();
                    let rect = Bounds::new(point(px(left), px(top)), size(px(w), px(h)));

                    let glow_amt = 0.25 + 0.75 * launch_hover;
                    let glow = Bounds::new(
                        point(px(left - 3.0), px(top - 3.0)),
                        size(px(w + 6.0), px(h + 6.0)),
                    );
                    window.paint_quad(
                        fill(glow, ca(ACCENT, (62.0 * glow_amt) as u8))
                            .corner_radii(Corners::all(px(13.))),
                    );

                    let body = if launch_down {
                        c(ACCENT_DARK)
                    } else {
                        lerp_color(ACCENT, ACCENT_HOT, 0.55 * launch_hover)
                    };
                    window.paint_quad(fill(rect, body).corner_radii(Corners::all(px(10.))));

                    let hi = Bounds::new(
                        point(px(left + 9.0), px(top + 1.5)),
                        size(px((w - 18.0).max(0.0)), px(1.2)),
                    );
                    window.paint_quad(fill(hi, ca(WHITE, 72)).corner_radii(Corners::all(px(0.6))));

                    if launch_hover > 0.02 && !launch_down {
                        let phase = ((now * 0.9) % 1.0) as f32;
                        let band_w = 18.0;
                        let bx = left + 5.0 + (w - band_w - 10.0) * phase;
                        let band = Bounds::new(
                            point(px(bx), px(top + 2.5)),
                            size(px(band_w), px(h - 5.0)),
                        );
                        window.paint_quad(
                            fill(band, ca(WHITE, (26.0 * launch_hover) as u8))
                                .corner_radii(Corners::all(px(6.))),
                        );
                    }
                    paint_outline(window, rect, 10.0, ca(WHITE, if launch_down { 20 } else { 54 }));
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
                    path.move_to(point(px(left + 1.0), px(cy - 4.2)));
                    path.line_to(point(px(left + 1.0), px(cy + 4.2)));
                    path.line_to(point(px(left + 7.8), px(cy)));
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, c(WHITE));
                    }
                },
            )
            .w(px(9.))
            .h(px(9.))
            .flex_none();

            let content_shift = if launch_down { 1.5 } else { 0.0 };
            let launch_button = div()
                .id("phoenix_launch")
                .absolute()
                .right(px(6.))
                .top(px(8.))
                .w(px(108.))
                .h(px(40.))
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
                        .top(px(content_shift))
                        .h(px(40.))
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
                                .text_color(c(WHITE))
                                .child("LAUNCH"),
                        ),
                );
            row = row.child(launch_button);
        }
        row
    }

    // -----------------------------------------------------------------------
    // Activity card: HUD console log
    // -----------------------------------------------------------------------
    fn render_activity(&self, now: f64) -> impl IntoElement {
        let shell = canvas(
            |_, _, _| (),
            |bounds, _, window, _| paint_hud_panel(window, bounds, 14.0),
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
            .child(hud_label("ACTIVITY"))
            .child(
                div()
                    .font_family(platform::MONO_FONT)
                    .text_size(px(9.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c(0x6E6EA0))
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
            .rounded(px(14.))
            .child(shell)
            .child(
                div()
                    .relative()
                    .size_full()
                    .px(px(13.))
                    .pt(px(11.))
                    .pb(px(10.))
                    .flex()
                    .flex_col()
                    .child(header)
                    .child(
                        div()
                            .mt(px(8.))
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .child(self.render_log(now))
                            .child(self.render_scrollbar()),
                    ),
            )
    }

    fn render_log(&self, now: f64) -> impl IntoElement {
        let mut content = div().w_full().min_h_full().flex().flex_col().gap(px(7.));
        for entry in &self.log {
            content = content.child(
                div()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_start()
                    .child(
                        div()
                            .w(px(42.))
                            .flex_none()
                            .pt(px(1.5))
                            .font_family(platform::MONO_FONT)
                            .text_size(px(9.))
                            .text_color(c(0x5C5C8C))
                            .line_height(relative(1.))
                            .child(entry.time.clone()),
                    )
                    .child(
                        div()
                            .mt(px(1.5))
                            .w(px(2.5))
                            .h(px(11.))
                            .flex_none()
                            .rounded(px(1.25))
                            .bg(c(entry.tag.color())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .ml(px(7.))
                            .text_size(px(11.5))
                            .line_height(relative(1.25))
                            .text_color(c(entry.tag.text_color()))
                            .whitespace_normal()
                            .child(entry.text.clone()),
                    ),
            );
        }

        // Idle-state emblem so the console never looks empty.
        if self.log.len() <= 1 {
            let pulse_a = 0.55 + 0.35 * ((now * 2.1).sin() as f32 * 0.5 + 0.5);
            let mark = canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    let left = bounds.origin.x.as_f32();
                    let top = bounds.origin.y.as_f32();
                    let w = bounds.size.width.as_f32();
                    let h = bounds.size.height.as_f32();
                    let cx = left + w * 0.5;
                    let cy = top + h * 0.5;
                    paint_radial_glow(window, cx, cy, h * 0.62, ca(ACCENT_HOT, 255), 8);
                    paint_ghost(
                        window,
                        cx,
                        cy,
                        h * 0.7,
                        ca(ACCENT_HOT, (pulse_a * 255.0) as u8),
                        c(CARD),
                    );
                },
            )
            .w(px(34.))
            .h(px(34.))
            .flex_none();
            content = content.child(
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(8.))
                    .child(mark)
                    .child(
                        div()
                            .font_family(platform::MONO_FONT)
                            .text_size(px(9.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c(0x5C5C8C))
                            .line_height(relative(1.))
                            .child("AWAITING SIGNAL"),
                    ),
            );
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
        let thumb_idle = ca(ACCENT_HOT, 120);
        let thumb_hover = ca(ACCENT_HOT, 255);
        let thumb_active = ca(ACCENT_HOT, 220);
        let track_hover_bg: Hsla = ca(ACCENT_HOT, 30).into();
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
                            .radius(px(2.))
                            .min_length(px(18.))
                    })
                    .thumb_hover(|thumb| {
                        thumb
                            .bg(thumb_hover)
                            .width(px(3.))
                            .inset(px(0.5))
                            .radius(px(2.))
                            .min_length(px(18.))
                    })
                    .thumb_active(|thumb| {
                        thumb
                            .bg(thumb_active)
                            .width(px(3.))
                            .inset(px(0.5))
                            .radius(px(2.))
                            .min_length(px(18.))
                    })
            })
    }

    // -----------------------------------------------------------------------
    // Footer: developer credit and animated Instagram button
    // -----------------------------------------------------------------------
    fn render_footer(&self, _now: f64, cx: &mut Context<Self>) -> impl IntoElement {
        let hover = self.discord_hover_tween.value;
        let down = self.discord_down;

        let button_canvas = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let left = bounds.origin.x.as_f32();
                let top = bounds.origin.y.as_f32() + if down { 1.0 } else { 0.0 };
                let w = bounds.size.width.as_f32();
                let h = bounds.size.height.as_f32();
                let rect = Bounds::new(point(px(left), px(top)), size(px(w), px(h)));

                if hover > 0.02 && !down {
                    let glow = Bounds::new(
                        point(px(left - 3.0), px(top - 3.0)),
                        size(px(w + 6.0), px(h + 6.0)),
                    );
                    window.paint_quad(
                        fill(glow, ca(0xE1306C, (64.0 * hover) as u8))
                            .corner_radii(Corners::all(px(13.))),
                    );
                }

                let bg = if down {
                    c(0x7A1E4C)
                } else {
                    lerp_color(0x101024, 0x2A1238, hover)
                };
                window.paint_quad(fill(rect, bg).corner_radii(Corners::all(px(10.))));
                let border = if down {
                    c(0xF58529)
                } else {
                    lerp_color(0x23234A, 0xE1306C, hover)
                };
                paint_outline(window, rect, 10.0, border);
            },
        )
        .absolute()
        .inset_0();

        let fg = if down {
            c(WHITE)
        } else {
            lerp_color(MUTED, TEXT, hover)
        };
        let icon = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let left = bounds.origin.x.as_f32();
                let top = bounds.origin.y.as_f32();
                let side = bounds.size.width.as_f32().min(bounds.size.height.as_f32());
                paint_instagram_mark(window, left, top, side, fg);
            },
        )
        .w(px(16.))
        .h(px(16.))
        .flex_none();

        let instagram = div()
            .id("ghost_instagram")
            .relative()
            .w(px(112.))
            .h(px(34.))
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
                    .top(px(if down { 1.0 } else { 0.0 }))
                    .h(px(34.))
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
                    .text_size(px(10.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(c(ACCENT_HOT))
                    .line_height(relative(1.))
                    .child(format!("DEV // {DEV_NAME}")),
            )
            .child(
                div()
                    .w(px(3.))
                    .h(px(3.))
                    .flex_none()
                    .rounded(px(1.5))
                    .bg(c(0x34345E)),
            )
            .child(
                div()
                    .id("ghost_github")
                    .cursor_pointer()
                    .font_family(platform::MONO_FONT)
                    .text_size(px(9.))
                    .font_weight(FontWeight::MEDIUM)
                    .line_height(relative(1.))
                    .text_color(c(0x6E6EA0))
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
            .child(self.render_header(now))
            .child(self.render_selector(cx))
            .child(self.render_command(now, cx))
            .child(self.render_activity(now))
            .child(self.render_footer(now, cx))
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
                    move |bounds, _, window, _| paint_backdrop(window, bounds, now),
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

/// Soft multi-layer glow disc used behind emblems and buttons.
fn paint_radial_glow(
    window: &mut Window,
    cx: f32,
    cy: f32,
    radius: f32,
    color: Rgba,
    layers: u32,
) {
    for i in (1..=layers).rev() {
        let frac = i as f32 / layers as f32;
        let col = Rgba {
            a: color.a * 0.085,
            ..color
        };
        paint_circle(window, cx, cy, radius * frac, col);
    }
}

/// Pair of tiny L-shaped HUD brackets at each corner of a panel.
fn paint_brackets(
    window: &mut Window,
    bounds: Bounds<Pixels>,
    inset: f32,
    len: f32,
    thickness: f32,
    color: Rgba,
) {
    if color.a <= 0.004 {
        return;
    }
    let l = bounds.origin.x.as_f32() + inset;
    let t = bounds.origin.y.as_f32() + inset;
    let r = bounds.origin.x.as_f32() + bounds.size.width.as_f32() - inset;
    let b = bounds.origin.y.as_f32() + bounds.size.height.as_f32() - inset;
    for (x, y, sx, sy) in [
        (l, t, 1.0, 1.0),
        (r, t, -1.0, 1.0),
        (l, b, 1.0, -1.0),
        (r, b, -1.0, -1.0),
    ] {
        let hx = if sx > 0.0 { x } else { x - len };
        window.paint_quad(fill(
            Bounds::new(point(px(hx), px(y - thickness * 0.5)), size(px(len), px(thickness))),
            color,
        ));
        let vy = if sy > 0.0 { y } else { y - len };
        window.paint_quad(fill(
            Bounds::new(point(px(x - thickness * 0.5), px(vy)), size(px(thickness), px(len))),
            color,
        ));
    }
}

/// Shared HUD card shell: dark surface, hairline border, accent brackets.
fn paint_hud_panel(window: &mut Window, bounds: Bounds<Pixels>, radius: f32) {
    window.paint_quad(fill(bounds, c(CARD)).corner_radii(Corners::all(px(radius))));
    paint_outline(window, bounds, radius, c(0x20204A));
    paint_brackets(window, bounds, radius * 0.55, 8.0, 1.4, ca(ACCENT_HOT, 120));
}

/// Full-window ambient backdrop: drifting violet and cyan glows, a faint
/// blueprint grid and one slow scan line.
fn paint_backdrop(window: &mut Window, bounds: Bounds<Pixels>, now: f64) {
    window.paint_quad(fill(bounds, c(BG)));
    let left = bounds.origin.x.as_f32();
    let top = bounds.origin.y.as_f32();
    let w = bounds.size.width.as_f32();
    let h = bounds.size.height.as_f32();

    let gx = left + w * (0.22 + 0.06 * (now * 0.33).sin() as f32);
    let gy = top + h * (0.10 + 0.03 * (now * 0.27).cos() as f32);
    paint_radial_glow(window, gx, gy, w * 0.62, ca(ACCENT, 255), 12);

    let cx2 = left + w * (0.86 + 0.05 * (now * 0.23).cos() as f32);
    let cy2 = top + h * (0.88 + 0.04 * (now * 0.31).sin() as f32);
    paint_radial_glow(window, cx2, cy2, w * 0.55, ca(CYAN, 255), 10);

    // Blueprint grid.
    let step = 34.0;
    let grid_color = ca(ACCENT_HOT, 12);
    let mut x = left + 8.0;
    while x < left + w {
        window.paint_quad(fill(
            Bounds::new(point(px(x), px(top)), size(px(1.0), px(h))),
            grid_color,
        ));
        x += step;
    }
    let mut y = top + 10.0;
    while y < top + h {
        window.paint_quad(fill(
            Bounds::new(point(px(left), px(y)), size(px(w), px(1.0))),
            grid_color,
        ));
        y += step;
    }

    // Slow scan line.
    let scan = ((now * 22.0) % (h as f64)) as f32;
    window.paint_quad(fill(
        Bounds::new(point(px(left), px(top + scan)), size(px(w), px(1.0))),
        ca(CYAN, 28),
    ));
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

fn hud_label(text: &'static str) -> Div {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .child(
            div()
                .w(px(4.))
                .h(px(9.))
                .rounded(px(2.))
                .bg(c(ACCENT_HOT)),
        )
        .child(
            div()
                .font_family(platform::MONO_FONT)
                .text_size(px(9.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(0x8E8EC2))
                .line_height(relative(1.))
                .child(text),
        )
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
                    size(px(424.), px(500.)),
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
