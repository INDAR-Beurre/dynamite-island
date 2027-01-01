//! notifications.rs — Native org.freedesktop.Notifications D-Bus server,
//! notification history store, DND/Focus state, AC power plug monitor,
//! and Notification Center panel renderer for Dynamite Island.
//!
//! Replaces swaync completely: owns `org.freedesktop.Notifications` on
//! the session bus via zbus blocking API on a dedicated background thread
//! (zero blocking calls on the render/input thread), wakes the calloop
//! event loop via a nonblocking UnixStream pipe on every incoming event.

use std::collections::{HashMap, VecDeque};
use std::io::Write;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use zbus::blocking::Connection;
use zbus::interface;
use zbus::object_server::SignalEmitter;
use zvariant::{OwnedValue, Value};

use crate::design;
use crate::lock_timer;

// ---------------------------------------------------------------------------
// Public types
// ---------------------------------------------------------------------------

pub const CENTER_W: u32 = 396;
pub const CENTER_MIN_H: u32 = 184;
pub const CENTER_MAX_H: u32 = 418;
const MAX_HISTORY: usize = 50;
pub const ICON_PX: usize = 80; // 2x crisp icon cache for 40x40 logical thumbnails

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Urgency {
    Low,
    Normal,
    Critical,
}

#[derive(Clone, Debug)]
pub struct NotifAction {
    pub key: String,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct NotifEntry {
    pub id: u32,
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub urgency: Urgency,
    pub sync_key: Option<String>,
    pub actions: Vec<NotifAction>,
    /// Expire timeout in ms (already clamped/defaulted for UI display).
    pub timeout_ms: u64,
    /// Pre-decoded straight-alpha RGBA8 square icon at ICON_PX x ICON_PX.
    pub icon: Option<Arc<[u8]>>,
    pub created_unix: u64,
    pub created_at: Instant,
    pub read: bool,
    pub transient: bool,
}

impl NotifEntry {
    pub fn has_default_action(&self) -> bool {
        self.actions.iter().any(|a| a.key == "default")
    }

    pub fn is_fresh(&self, max_age: Duration) -> bool {
        self.created_at.elapsed() <= max_age
    }
}

#[derive(Clone, Debug)]
pub enum HudEvent {
    Brightness { pct: f32 }, // 0..=100
    Volume { pct: f32, muted: bool }, // 0..=150
    ScreenOff,
    Power {
        plugged: bool,
        pct: u8,
        watts: Option<u32>,
        status: String,
    },
}

#[derive(Clone, Debug)]
pub enum LiquidEvent {
    Hud(HudEvent),
    Notify(NotifEntry),
    Close(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CenterHit {
    DndToggle,
    ClearAll,
    Dismiss(u32),
    Activate(u32),
    None,
}

// ---------------------------------------------------------------------------
// Global state (lock-light, non-blocking for UI thread)
// ---------------------------------------------------------------------------

struct Store {
    next_id: u32,
    dnd: bool,
    seq: u64,
    history: Vec<NotifEntry>,
    events: VecDeque<LiquidEvent>,
    banner_queue: VecDeque<u32>,
    scroll_px: f32,
    hover_id: Option<u32>,
    hover_close_id: Option<u32>,
    hover_dnd: bool,
    hover_clear: bool,
}

impl Default for Store {
    fn default() -> Self {
        Self {
            next_id: 1,
            dnd: false,
            seq: 0,
            history: Vec::new(),
            events: VecDeque::new(),
            banner_queue: VecDeque::new(),
            scroll_px: 0.0,
            hover_id: None,
            hover_close_id: None,
            hover_dnd: false,
            hover_clear: false,
        }
    }
}

static STORE: OnceLock<RwLock<Store>> = OnceLock::new();
static WAKE_TX: OnceLock<Mutex<UnixStream>> = OnceLock::new();
static DBUS_CONN: OnceLock<Mutex<Option<Connection>>> = OnceLock::new();
static DND_ATOMIC: AtomicBool = AtomicBool::new(false);
static UNREAD_ATOMIC: AtomicU32 = AtomicU32::new(0);
static SEQ_ATOMIC: AtomicU64 = AtomicU64::new(0);
static CENTER_HEIGHT_CACHE: AtomicU32 = AtomicU32::new(CENTER_MIN_H);

fn store() -> &'static RwLock<Store> {
    STORE.get_or_init(|| RwLock::new(Store::default()))
}

fn conn_slot() -> &'static Mutex<Option<Connection>> {
    DBUS_CONN.get_or_init(|| Mutex::new(None))
}

pub fn set_wake_tx(tx: UnixStream) {
    let _ = WAKE_TX.set(Mutex::new(tx));
}

pub fn wake_ui() {
    if let Some(m) = WAKE_TX.get() {
        if let Ok(mut s) = m.lock() {
            let _ = s.write(&[1]);
        }
    }
}

fn sync_atomics(st: &Store) {
    let unread = st.history.iter().filter(|n| !n.read).count() as u32;
    UNREAD_ATOMIC.store(unread, Ordering::Relaxed);
    DND_ATOMIC.store(st.dnd, Ordering::Relaxed);
    SEQ_ATOMIC.store(st.seq, Ordering::Relaxed);
}

// ---------------------------------------------------------------------------
// Public API for main.rs / controlcenter_panel.rs / liquid.rs
// ---------------------------------------------------------------------------

pub fn dnd_enabled() -> bool {
    DND_ATOMIC.load(Ordering::Relaxed)
}

pub fn toggle_dnd() -> bool {
    let mut st = store().write().unwrap();
    st.dnd = !st.dnd;
    st.seq += 1;
    let now = st.dnd;
    sync_atomics(&st);
    drop(st);
    wake_ui();
    now
}

pub fn unread_count() -> u32 {
    UNREAD_ATOMIC.load(Ordering::Relaxed)
}

pub fn history_len() -> usize {
    store().read().unwrap().history.len()
}

pub fn queued_banner_count() -> usize {
    store().read().unwrap().banner_queue.len()
}

pub fn get_entry(id: u32) -> Option<NotifEntry> {
    store()
        .read()
        .unwrap()
        .history
        .iter()
        .find(|e| e.id == id)
        .cloned()
}

pub fn fingerprint() -> String {
    let seq = SEQ_ATOMIC.load(Ordering::Relaxed);
    let dnd = DND_ATOMIC.load(Ordering::Relaxed);
    let unread = UNREAD_ATOMIC.load(Ordering::Relaxed);
    // Bucket by 30s so relative timestamps ("2m") refresh smoothly without churn.
    let minute = now_unix() / 30;
    format!("{seq}|{dnd}|{unread}|{minute}")
}

pub fn push_hud_event(ev: HudEvent) {
    {
        let mut st = store().write().unwrap();
        // Coalesce consecutive same-kind HUD events so rapid key repeats feel liquid.
        let replaced = match &ev {
            HudEvent::Brightness { .. } => {
                if let Some(pos) = st
                    .events
                    .iter()
                    .position(|e| matches!(e, LiquidEvent::Hud(HudEvent::Brightness { .. })))
                {
                    st.events[pos] = LiquidEvent::Hud(ev.clone());
                    true
                } else {
                    false
                }
            }
            HudEvent::Volume { .. } => {
                if let Some(pos) = st
                    .events
                    .iter()
                    .position(|e| matches!(e, LiquidEvent::Hud(HudEvent::Volume { .. })))
                {
                    st.events[pos] = LiquidEvent::Hud(ev.clone());
                    true
                } else {
                    false
                }
            }
            HudEvent::Power { .. } => {
                if let Some(pos) = st
                    .events
                    .iter()
                    .position(|e| matches!(e, LiquidEvent::Hud(HudEvent::Power { .. })))
                {
                    st.events[pos] = LiquidEvent::Hud(ev.clone());
                    true
                } else {
                    false
                }
            }
            _ => false,
        };
        if !replaced {
            st.events.push_back(LiquidEvent::Hud(ev));
        }
    }
    wake_ui();
}

pub fn push_synthetic_notification(app_name: &str, summary: &str, body: &str) {
    let _ = ingest_notification(
        app_name,
        0,
        "",
        summary,
        body,
        Vec::new(),
        Urgency::Normal,
        None,
        None,
        false,
        4200,
    );
}

pub fn push_synthetic_critical(app_name: &str, summary: &str, body: &str) {
    let _ = ingest_notification(
        app_name,
        0,
        "",
        summary,
        body,
        Vec::new(),
        Urgency::Critical,
        None,
        None,
        false,
        6800,
    );
}

pub fn take_pending_events() -> Vec<LiquidEvent> {
    let mut st = store().write().unwrap();
    st.events.drain(..).collect()
}

pub fn enqueue_banner_id(id: u32) {
    let mut st = store().write().unwrap();
    if !st.banner_queue.contains(&id) {
        st.banner_queue.push_back(id);
    }
}

pub fn enqueue_banner_front(id: u32) {
    let mut st = store().write().unwrap();
    st.banner_queue.retain(|q| *q != id);
    st.banner_queue.push_front(id);
}

/// Pop the next queued notification that is still fresh (older notifications
/// remain silently inside Notification Center history without stale popups).
pub fn take_next_queued_banner(max_age: Duration) -> Option<NotifEntry> {
    let mut st = store().write().unwrap();
    while let Some(id) = st.banner_queue.pop_front() {
        if let Some(n) = st.history.iter().find(|e| e.id == id).cloned() {
            if n.is_fresh(max_age) {
                return Some(n);
            }
        }
    }
    None
}

pub fn mark_all_read() {
    let mut st = store().write().unwrap();
    let mut changed = false;
    for e in &mut st.history {
        if !e.read {
            e.read = true;
            changed = true;
        }
    }
    if changed {
        st.seq += 1;
        sync_atomics(&st);
    }
}

pub fn dismiss_id(id: u32) {
    let removed = {
        let mut st = store().write().unwrap();
        let before = st.history.len();
        st.history.retain(|e| e.id != id);
        st.banner_queue.retain(|q| *q != id);
        st.events.push_back(LiquidEvent::Close(id));
        if st.history.len() != before {
            st.seq += 1;
            sync_atomics(&st);
            true
        } else {
            false
        }
    };
    if removed {
        emit_signal_closed(id, 2); // dismissed by user
    }
    wake_ui();
}

pub fn clear_all() {
    let ids: Vec<u32> = {
        let mut st = store().write().unwrap();
        let ids: Vec<u32> = st.history.iter().map(|e| e.id).collect();
        st.history.clear();
        st.banner_queue.clear();
        st.scroll_px = 0.0;
        for id in &ids {
            st.events.push_back(LiquidEvent::Close(*id));
        }
        st.seq += 1;
        sync_atomics(&st);
        ids
    };
    for id in ids {
        emit_signal_closed(id, 2);
    }
    wake_ui();
}

pub fn invoke_action(id: u32, action_key: &str) {
    let key = action_key.to_string();
    std::thread::spawn(move || {
        if let Some(conn) = conn_slot().lock().ok().and_then(|g| g.clone()) {
            let obj = conn.object_server();
            if let Ok(iface_ref) =
                obj.interface::<_, NotificationServer>("/org/freedesktop/Notifications")
            {
                let ctxt = iface_ref.signal_emitter();
                let _ = zbus::block_on(NotificationServer::action_invoked(ctxt, id, &key));
            }
        }
    });
}

fn emit_signal_closed(id: u32, reason: u32) {
    std::thread::spawn(move || {
        if let Some(conn) = conn_slot().lock().ok().and_then(|g| g.clone()) {
            let obj = conn.object_server();
            if let Ok(iface_ref) =
                obj.interface::<_, NotificationServer>("/org/freedesktop/Notifications")
            {
                let ctxt = iface_ref.signal_emitter();
                let _ = zbus::block_on(NotificationServer::notification_closed(ctxt, id, reason));
            }
        }
    });
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn prettify_app_name(raw: &str, summary: &str) -> String {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if trimmed.is_empty() || lower == "notify-send" {
        let sl = summary.to_ascii_lowercase();
        if sl.contains("screenshot") || sl.contains("bildschirmfoto") {
            "Screenshots".to_string()
        } else if sl.contains("recording") || sl.contains("aufnahme") {
            "Recorder".to_string()
        } else if sl.contains("mango") {
            "MangoWM".to_string()
        } else if sl.contains("battery") || sl.contains("charging") || sl.contains("power") {
            "Power".to_string()
        } else {
            "System".to_string()
        }
    } else {
        trimmed.to_string()
    }
}

pub fn fallback_glyph(app_name: &str, summary: &str, urgency: Urgency) -> char {
    if urgency == Urgency::Critical {
        return '\u{E002}'; // warning
    }
    let a = app_name.to_ascii_lowercase();
    let s = summary.to_ascii_lowercase();
    if a.contains("screenshot") || s.contains("screenshot") || s.contains("bildschirmfoto") {
        '\u{E412}' // photo_camera
    } else if a.contains("record") || s.contains("recording") {
        '\u{E04B}' // videocam
    } else if a.contains("power") || s.contains("battery") || s.contains("charging") {
        '\u{EA0B}' // bolt
    } else {
        '\u{E7F4}' // notifications
    }
}

#[allow(clippy::too_many_arguments)]
fn ingest_notification(
    app_name: &str,
    replaces_id: u32,
    app_icon: &str,
    summary: &str,
    body: &str,
    actions: Vec<NotifAction>,
    urgency: Urgency,
    sync_key: Option<String>,
    image_data: Option<Vec<u8>>,
    transient: bool,
    expire_timeout: i32,
) -> u32 {
    let clean_summary = strip_markup(summary).trim().to_string();
    let clean_body = strip_markup(body).trim().to_string();
    let clean_app = prettify_app_name(app_name, &clean_summary);

    // Smart interception: synchronous brightness/volume/mute notifications go straight
    // to the liquid HUD instead of spamming notification history.
    if let Some(hud) = intercept_hud(&clean_app, &clean_summary, &clean_body, sync_key.as_deref()) {
        push_hud_event(hud);
        return if replaces_id > 0 {
            replaces_id
        } else {
            0xFFFF_0001
        };
    }

    // History, the banner and the notification panel share the decoded pixels.
    let icon = image_data.or_else(|| resolve_icon_rgba(app_icon, app_name)).map(Arc::from);
    let timeout_ms = resolve_timeout_ms(expire_timeout, urgency);
    let now_u = now_unix();

    let id = {
        let mut st = store().write().unwrap();
        let existing_idx = if replaces_id > 0 {
            st.history.iter().position(|e| e.id == replaces_id)
        } else if let Some(sk) = &sync_key {
            st.history
                .iter()
                .position(|e| e.sync_key.as_deref() == Some(sk.as_str()))
        } else {
            None
        };

        let id = if let Some(idx) = existing_idx {
            let old = st.history.remove(idx);
            old.id
        } else {
            let id = st.next_id;
            st.next_id = st.next_id.wrapping_add(1).max(1);
            id
        };

        let entry = NotifEntry {
            id,
            app_name: clean_app,
            summary: if clean_summary.is_empty() {
                "Notification".to_string()
            } else {
                clean_summary
            },
            body: clean_body,
            urgency,
            sync_key,
            actions,
            timeout_ms,
            icon,
            created_unix: now_u,
            created_at: Instant::now(),
            read: false,
            transient,
        };

        let show = !st.dnd || urgency == Urgency::Critical;
        if !transient {
            st.history.insert(0, entry.clone());
            if st.history.len() > MAX_HISTORY {
                st.history.truncate(MAX_HISTORY);
            }
        }
        if show {
            st.banner_queue.retain(|q| *q != id);
            st.events.push_back(LiquidEvent::Notify(entry));
        }
        st.seq += 1;
        sync_atomics(&st);
        id
    };
    wake_ui();
    id
}

fn resolve_timeout_ms(expire_timeout: i32, urgency: Urgency) -> u64 {
    if expire_timeout > 0 {
        return (expire_timeout as u64).clamp(2200, 9000);
    }
    match urgency {
        Urgency::Low => 2800,
        Urgency::Normal => 4200,
        Urgency::Critical => 6800,
    }
}

fn intercept_hud(
    _app_name: &str,
    summary: &str,
    body: &str,
    sync_key: Option<&str>,
) -> Option<HudEvent> {
    let sk = sync_key.unwrap_or("").to_ascii_lowercase();
    let lower = summary.to_ascii_lowercase();
    if sk.contains("brightness")
        || lower.starts_with("helligkeit")
        || lower.starts_with("brightness")
    {
        if let Some(pct) = extract_first_number(summary).or_else(|| extract_first_number(body)) {
            return Some(HudEvent::Brightness {
                pct: pct.clamp(0.0, 100.0),
            });
        }
    }
    if lower.contains("bildschirm ausgeschaltet")
        || lower.contains("display off")
        || lower.contains("screen off")
    {
        return Some(HudEvent::ScreenOff);
    }
    if sk.contains("volume")
        || lower.starts_with("lautstärke")
        || lower.starts_with("volume")
        || lower.contains("stummgeschaltet")
        || lower == "muted"
    {
        let muted = lower.contains("stumm") || lower.contains("muted");
        let pct = extract_first_number(summary)
            .or_else(|| extract_first_number(body))
            .unwrap_or(0.0);
        return Some(HudEvent::Volume {
            pct: pct.clamp(0.0, 150.0),
            muted,
        });
    }
    None
}

fn extract_first_number(s: &str) -> Option<f32> {
    let mut digits = String::new();
    let mut started = false;
    for ch in s.chars() {
        if ch.is_ascii_digit() || (started && ch == '.' && !digits.contains('.')) {
            digits.push(ch);
            started = true;
        } else if started {
            break;
        }
    }
    if digits.is_empty() {
        None
    } else {
        digits.parse::<f32>().ok()
    }
}

pub fn strip_markup(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '<' {
            let mut tag = String::new();
            let mut closed = false;
            for tc in chars.by_ref() {
                if tc == '>' {
                    closed = true;
                    break;
                }
                tag.push(tc);
                if tag.len() > 64 {
                    break;
                }
            }
            if !closed {
                out.push('<');
                out.push_str(&tag);
            } else {
                let tl = tag.trim().to_ascii_lowercase();
                if tl == "br" || tl == "br/" || tl == "br /" || tl == "/p" {
                    out.push(' ');
                }
            }
        } else if ch == '&' {
            let mut ent = String::new();
            let mut ended = false;
            while let Some(&nc) = chars.peek() {
                if nc == ';' {
                    chars.next();
                    ended = true;
                    break;
                }
                if ent.len() > 8 || nc.is_whitespace() {
                    break;
                }
                ent.push(nc);
                chars.next();
            }
            if ended {
                match ent.as_str() {
                    "amp" => out.push('&'),
                    "lt" => out.push('<'),
                    "gt" => out.push('>'),
                    "quot" => out.push('"'),
                    "apos" | "#39" => out.push('\''),
                    "nbsp" => out.push(' '),
                    _ => {
                        out.push('&');
                        out.push_str(&ent);
                        out.push(';');
                    }
                }
            } else {
                out.push('&');
                out.push_str(&ent);
            }
        } else if ch == '\n' || ch == '\r' || ch == '\t' {
            if !out.ends_with(' ') && !out.is_empty() {
                out.push(' ');
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(v) = u8::from_str_radix(hex, 16) {
                    out.push(v);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Center-crop straight-alpha RGBA8 to a crisp square `dst_sz x dst_sz` without
/// squashing rectangular images like screenshots.
fn crop_square_rgba(src: &[u8], w: usize, h: usize, dst_sz: usize) -> Vec<u8> {
    if w == 0 || h == 0 {
        return vec![0u8; dst_sz * dst_sz * 4];
    }
    let side = w.min(h);
    let ox = (w - side) / 2;
    let oy = (h - side) / 2;
    let mut out = vec![0u8; dst_sz * dst_sz * 4];
    for dy in 0..dst_sz {
        let y0 = oy + (dy * side) / dst_sz;
        let y1 = (oy + ((dy + 1) * side) / dst_sz).max(y0 + 1).min(oy + side);
        for dx in 0..dst_sz {
            let x0 = ox + (dx * side) / dst_sz;
            let x1 = (ox + ((dx + 1) * side) / dst_sz).max(x0 + 1).min(ox + side);
            let mut acc = [0u32; 4];
            let mut n = 0u32;
            // Stride large images slightly so decoding a 2K screenshot icon stays <3ms.
            let sy_step = ((y1 - y0) / 4).max(1);
            let sx_step = ((x1 - x0) / 4).max(1);
            let mut sy = y0;
            while sy < y1 {
                let mut sx = x0;
                while sx < x1 {
                    let si = (sy * w + sx) * 4;
                    acc[0] += src[si] as u32;
                    acc[1] += src[si + 1] as u32;
                    acc[2] += src[si + 2] as u32;
                    acc[3] += src[si + 3] as u32;
                    n += 1;
                    sx += sx_step;
                }
                sy += sy_step;
            }
            let oi = (dy * dst_sz + dx) * 4;
            if n > 0 {
                out[oi] = (acc[0] / n) as u8;
                out[oi + 1] = (acc[1] / n) as u8;
                out[oi + 2] = (acc[2] / n) as u8;
                out[oi + 3] = (acc[3] / n) as u8;
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// D-Bus interface: org.freedesktop.Notifications
// ---------------------------------------------------------------------------

struct NotificationServer;

#[interface(name = "org.freedesktop.Notifications")]
impl NotificationServer {
    fn get_capabilities(&self) -> Vec<&'static str> {
        vec![
            "body",
            "actions",
            "icon-static",
            "persistence",
            "x-canonical-private-synchronous",
        ]
    }

    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> u32 {
        let urgency = parse_urgency(&hints);
        let sync_key = hints
            .get("x-canonical-private-synchronous")
            .and_then(value_as_string)
            .or_else(|| hints.get("synchronous").and_then(value_as_string));
        let transient = hints
            .get("transient")
            .and_then(value_as_bool)
            .unwrap_or(false);
        let image_data = hints
            .get("image-data")
            .or_else(|| hints.get("image_data"))
            .or_else(|| hints.get("icon_data"))
            .and_then(decode_image_data_hint);
        let image_path = hints
            .get("image-path")
            .or_else(|| hints.get("image_path"))
            .and_then(value_as_string);
        let desktop_entry = hints.get("desktop-entry").and_then(value_as_string);
        let icon_name = if let Some(ip) = image_path.filter(|s| !s.is_empty()) {
            ip
        } else if !app_icon.is_empty() {
            app_icon.to_string()
        } else {
            desktop_entry.unwrap_or_default()
        };

        let mut parsed_actions = Vec::new();
        let mut iter = actions.into_iter();
        while let (Some(k), Some(l)) = (iter.next(), iter.next()) {
            parsed_actions.push(NotifAction { key: k, label: l });
        }

        ingest_notification(
            app_name,
            replaces_id,
            &icon_name,
            summary,
            body,
            parsed_actions,
            urgency,
            sync_key,
            image_data,
            transient,
            expire_timeout,
        )
    }

    fn close_notification(&self, id: u32, #[zbus(signal_emitter)] ctxt: SignalEmitter<'_>) {
        let mut st = store().write().unwrap();
        st.history.retain(|e| e.id != id);
        st.banner_queue.retain(|q| *q != id);
        st.events.push_back(LiquidEvent::Close(id));
        st.seq += 1;
        sync_atomics(&st);
        drop(st);
        let _ = zbus::block_on(Self::notification_closed(&ctxt, id, 3));
        wake_ui();
    }

    fn get_server_information(&self) -> (&'static str, &'static str, &'static str, &'static str) {
        ("dynamite-rust", "dynamite", "1.1", "1.2")
    }

    #[zbus(signal)]
    async fn notification_closed(
        ctxt: &SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(
        ctxt: &SignalEmitter<'_>,
        id: u32,
        action_key: &str,
    ) -> zbus::Result<()>;
}

fn value_as_string(v: &OwnedValue) -> Option<String> {
    let val: &Value<'_> = v;
    match val {
        Value::Str(s) => Some(s.to_string()),
        _ => None,
    }
}

fn value_as_bool(v: &OwnedValue) -> Option<bool> {
    let val: &Value<'_> = v;
    match val {
        Value::Bool(b) => Some(*b),
        Value::U8(b) => Some(*b != 0),
        Value::I32(b) => Some(*b != 0),
        _ => None,
    }
}

fn parse_urgency(hints: &HashMap<String, OwnedValue>) -> Urgency {
    let Some(v) = hints.get("urgency") else {
        return Urgency::Normal;
    };
    let val: &Value<'_> = v;
    let u = match val {
        Value::U8(b) => *b as i64,
        Value::I32(i) => *i as i64,
        Value::U32(u) => *u as i64,
        _ => 1,
    };
    match u {
        0 => Urgency::Low,
        2 => Urgency::Critical,
        _ => Urgency::Normal,
    }
}

fn decode_image_data_hint(v: &OwnedValue) -> Option<Vec<u8>> {
    let tup: (i32, i32, i32, bool, i32, i32, Vec<u8>) = v.try_clone().ok()?.try_into().ok()?;
    let (w, h, rowstride, has_alpha, bps, channels, data) = tup;
    if w <= 0 || h <= 0 || w > 2048 || h > 2048 || bps != 8 {
        return None;
    }
    let ch = channels as usize;
    if (has_alpha && ch != 4) || (!has_alpha && ch != 3 && ch != 4) {
        return None;
    }
    let (wu, hu) = (w as usize, h as usize);
    let stride = rowstride.max(0) as usize;
    if stride < wu * ch || data.len() < (hu - 1) * stride + wu * ch {
        return None;
    }
    let mut rgba = vec![0u8; wu * hu * 4];
    for y in 0..hu {
        let src_row = &data[y * stride..y * stride + wu * ch];
        for x in 0..wu {
            let si = x * ch;
            let di = (y * wu + x) * 4;
            rgba[di] = src_row[si];
            rgba[di + 1] = src_row[si + 1];
            rgba[di + 2] = src_row[si + 2];
            rgba[di + 3] = if has_alpha { src_row[si + 3] } else { 255 };
        }
    }
    if wu == ICON_PX && hu == ICON_PX {
        Some(rgba)
    } else {
        Some(crop_square_rgba(&rgba, wu, hu, ICON_PX))
    }
}

fn resolve_icon_rgba(app_icon: &str, app_name: &str) -> Option<Vec<u8>> {
    let icon = app_icon.trim();
    if let Some(path) = icon.strip_prefix("file://") {
        let p = PathBuf::from(percent_decode(path));
        if let Some(img) = decode_icon_file(&p) {
            return Some(img);
        }
    } else if icon.starts_with('/') {
        let p = PathBuf::from(icon);
        if let Some(img) = decode_icon_file(&p) {
            return Some(img);
        }
    }
    let mut candidates = Vec::new();
    if !icon.is_empty() {
        candidates.push(icon.to_string());
    }
    let lower_app = app_name.trim().to_ascii_lowercase();
    if !lower_app.is_empty()
        && lower_app != "notify-send"
        && lower_app != icon.to_ascii_lowercase()
    {
        candidates.push(lower_app.clone());
        candidates.push(lower_app.replace(' ', "-"));
    }
    candidates.dedup();
    for name in candidates {
        for path in crate::tray::theme_icon_candidates(&name) {
            if let Some(img) = decode_icon_file(&path) {
                return Some(img);
            }
        }
    }
    None
}

fn decode_icon_file(path: &PathBuf) -> Option<Vec<u8>> {
    // A theme lookup returns possible paths. Missing SVG variants used to
    // spawn a converter process for each name, delaying the entire banner.
    if !path.is_file() {
        return None;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if ext == "svg" {
        let out = std::process::Command::new("rsvg-convert")
            .args([
                "-w",
                &ICON_PX.to_string(),
                "-h",
                &ICON_PX.to_string(),
                "-f",
                "png",
            ])
            .arg(path)
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let (w, h, rgba) = crate::tray::decode_png_bytes(&out.stdout)?;
        if w == ICON_PX as u32 && h == ICON_PX as u32 {
            return Some(rgba);
        }
        return Some(crop_square_rgba(&rgba, w as usize, h as usize, ICON_PX));
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.len() > 12 * 1024 * 1024 {
        return None;
    }
    if ext == "png" || bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        let (w, h, rgba) = crate::tray::decode_png_bytes(&bytes)?;
        if w == ICON_PX as u32 && h == ICON_PX as u32 {
            return Some(rgba);
        }
        return Some(crop_square_rgba(&rgba, w as usize, h as usize, ICON_PX));
    }
    if ext == "jpg" || ext == "jpeg" || bytes.starts_with(&[0xFF, 0xD8]) {
        let mut dec = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(&bytes));
        dec.decode_headers().ok()?;
        let (w, h) = dec.dimensions()?;
        let px = dec.decode().ok()?;
        let expected = w * h;
        let mut rgba = vec![255u8; expected * 4];
        if px.len() >= expected * 3 {
            for i in 0..expected {
                rgba[i * 4] = px[i * 3];
                rgba[i * 4 + 1] = px[i * 3 + 1];
                rgba[i * 4 + 2] = px[i * 3 + 2];
            }
            return Some(crop_square_rgba(&rgba, w, h, ICON_PX));
        }
    }
    None
}

// ---------------------------------------------------------------------------
// Daemon startup: D-Bus server + AC Power Monitor
// ---------------------------------------------------------------------------

pub fn ensure_notification_daemon() {
    static STARTED: OnceLock<()> = OnceLock::new();
    STARTED.get_or_init(|| {
        std::thread::spawn(|| loop {
            match run_dbus_server() {
                Ok(()) => break,
                Err(e) => {
                    eprintln!("dynamite-rust: notifications dbus error: {e} — retrying in 2s");
                    std::thread::sleep(Duration::from_secs(2));
                }
            }
        });
        std::thread::spawn(|| {
            run_power_monitor();
        });
    });
}

fn run_dbus_server() -> Result<(), String> {
    let conn = zbus::blocking::connection::Builder::session()
        .map_err(|e| format!("session builder: {e}"))?
        .serve_at("/org/freedesktop/Notifications", NotificationServer)
        .map_err(|e| format!("serve_at: {e}"))?
        .build()
        .map_err(|e| format!("build: {e}"))?;

    let flags = zbus::fdo::RequestNameFlags::ReplaceExisting
        | zbus::fdo::RequestNameFlags::DoNotQueue;
    let proxy = zbus::blocking::fdo::DBusProxy::new(&conn)
        .map_err(|e| format!("dbus proxy: {e}"))?;
    let reply = proxy
        .request_name(
            "org.freedesktop.Notifications"
                .try_into()
                .map_err(|e| format!("well-known name: {e}"))?,
            flags,
        )
        .map_err(|e| format!("request_name: {e}"))?;
    eprintln!("dynamite-rust: org.freedesktop.Notifications claimed ({reply:?})");

    *conn_slot().lock().unwrap() = Some(conn.clone());

    loop {
        std::thread::sleep(Duration::from_secs(3600));
        let _ = &conn;
    }
}

#[derive(Clone, Debug)]
pub struct PowerState {
    pub plugged: bool,
    pub pct: u8,
    pub watts: Option<u32>,
    pub status: String,
}

pub fn read_power_state() -> Option<PowerState> {
    let dir = std::fs::read_dir("/sys/class/power_supply").ok()?;
    let entries: Vec<PathBuf> = dir.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    let mut plugged: Option<bool> = None;
    let mut pct: u8 = 0;
    let mut status = String::new();
    let mut watts: Option<u32> = None;

    for p in &entries {
        let typ = std::fs::read_to_string(p.join("type")).unwrap_or_default();
        if typ.trim() == "Mains" {
            if let Ok(s) = std::fs::read_to_string(p.join("online")) {
                if let Ok(v) = s.trim().parse::<u8>() {
                    plugged = Some(v != 0 || plugged.unwrap_or(false));
                }
            }
        }
        let name = p
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if name.starts_with("BAT") {
            if let Ok(s) = std::fs::read_to_string(p.join("capacity")) {
                if let Ok(v) = s.trim().parse::<u8>() {
                    pct = v.min(100);
                }
            }
            if status.is_empty() {
                if let Ok(s) = std::fs::read_to_string(p.join("status")) {
                    status = s.trim().to_string();
                }
            }
            if watts.is_none() {
                if let Ok(s) = std::fs::read_to_string(p.join("power_now")) {
                    if let Ok(uw) = s.trim().parse::<i64>() {
                        if uw >= 0 {
                            watts = Some((uw as f64 / 1_000_000.0).round() as u32);
                        }
                    }
                } else if let (Ok(cs), Ok(vs)) = (
                    std::fs::read_to_string(p.join("current_now")),
                    std::fs::read_to_string(p.join("voltage_now")),
                ) {
                    if let (Ok(c), Ok(v)) = (cs.trim().parse::<i64>(), vs.trim().parse::<i64>()) {
                        if c >= 0 && v >= 0 {
                            watts = Some(((c as f64 * v as f64) / 1e12).round() as u32);
                        }
                    }
                }
            }
        }
    }
    Some(PowerState {
        plugged: plugged?,
        pct,
        watts,
        status,
    })
}

fn run_power_monitor() {
    let mut prev: Option<bool> = read_power_state().map(|p| p.plugged);
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let Some(cur) = read_power_state() else {
            continue;
        };
        if let Some(was) = prev {
            if cur.plugged != was {
                let fresh = if cur.plugged {
                    std::thread::sleep(Duration::from_millis(350));
                    read_power_state().unwrap_or(cur)
                } else {
                    cur
                };
                push_hud_event(HudEvent::Power {
                    plugged: fresh.plugged,
                    pct: fresh.pct,
                    watts: fresh.watts,
                    status: fresh.status,
                });
                prev = Some(fresh.plugged);
                continue;
            }
        }
        prev = Some(cur.plugged);
    }
}

// ---------------------------------------------------------------------------
// Notification Center Panel (IslandState::Notifications)
// Solid black surface #000000, crisp hairline rim, scrollable list
// ---------------------------------------------------------------------------

pub const HDR_H: f32 = 46.0;
const PAD: f32 = 14.0;
const CARD_H: f32 = 62.0;
const CARD_GAP: f32 = 8.0;
const CARD_R: f32 = 14.0;

pub fn center_panel_size() -> (u32, u32) {
    let n = history_len();
    let h = if n == 0 {
        CENTER_MIN_H
    } else {
        let want = (HDR_H + PAD + (n as f32) * (CARD_H + CARD_GAP) + 6.0).ceil() as u32;
        want.clamp(CENTER_MIN_H, CENTER_MAX_H)
    };
    CENTER_HEIGHT_CACHE.store(h, Ordering::Relaxed);
    (CENTER_W, h)
}

/// What the list shows right now.
pub struct CenterView {
    pub items: Vec<NotifEntry>,
    pub dnd: bool,
    pub scroll: f32,
    /// What the pointer is on.
    pub card: Option<u32>,
    pub close: Option<u32>,
    pub on_dnd: bool,
    pub on_clear: bool,
}

pub fn center_view() -> CenterView {
    let st = store().read().unwrap();
    CenterView {
        items: st.history.clone(), dnd: st.dnd, scroll: st.scroll_px,
        card: st.hover_id, close: st.hover_close_id, on_dnd: st.hover_dnd, on_clear: st.hover_clear,
    }
}

/// Card `i` of the list: x, y, width, height.
pub fn card_rect(i: usize, scroll: f32) -> (f32, f32, f32, f32) {
    (PAD, HDR_H + 4.0 + i as f32 * (CARD_H + CARD_GAP) - scroll, CENTER_W as f32 - 2.0 * PAD, CARD_H)
}

pub fn scroll_center(delta_lines: f32) {
    let mut st = store().write().unwrap();
    let h = CENTER_HEIGHT_CACHE.load(Ordering::Relaxed) as f32;
    let body_h = (h - HDR_H - PAD).max(1.0);
    let total = (st.history.len() as f32) * (CARD_H + CARD_GAP);
    let max_scroll = (total - body_h + 6.0).max(0.0);
    st.scroll_px = (st.scroll_px + delta_lines * 36.0).clamp(0.0, max_scroll);
}

pub fn clear_hover() {
    let mut st = store().write().unwrap();
    st.hover_id = None;
    st.hover_close_id = None;
    st.hover_dnd = false;
    st.hover_clear = false;
}

pub fn update_center_hover(px: f32, py: f32) -> bool {
    let hit = center_hit(px, py);
    let mut st = store().write().unwrap();
    let old = (st.hover_id, st.hover_close_id, st.hover_dnd, st.hover_clear);
    st.hover_id = match hit {
        CenterHit::Activate(id) | CenterHit::Dismiss(id) => Some(id),
        _ => None,
    };
    st.hover_close_id = match hit {
        CenterHit::Dismiss(id) => Some(id),
        _ => None,
    };
    st.hover_dnd = matches!(hit, CenterHit::DndToggle);
    st.hover_clear = matches!(hit, CenterHit::ClearAll);
    old != (st.hover_id, st.hover_close_id, st.hover_dnd, st.hover_clear)
}

pub fn dnd_btn_rect(w: f32, has_clear: bool) -> (f32, f32, f32, f32) {
    let bw = 56.0;
    let bh = 22.0;
    let bx = if has_clear {
        w - PAD - 50.0 - 6.0 - bw
    } else {
        w - PAD - bw
    };
    (bx, 13.0, bw, bh)
}

pub fn clear_btn_rect(w: f32) -> (f32, f32, f32, f32) {
    (w - PAD - 50.0, 13.0, 50.0, 22.0)
}

pub fn center_hit(px: f32, py: f32) -> CenterHit {
    let (w_u, h_u) = (CENTER_W, CENTER_HEIGHT_CACHE.load(Ordering::Relaxed));
    let w = w_u as f32;
    let h = h_u as f32;
    if px < 0.0 || py < 0.0 || px >= w || py >= h {
        return CenterHit::None;
    }
    let st = store().read().unwrap();
    let has_clear = !st.history.is_empty();
    let (dx, dy, dw, dh) = dnd_btn_rect(w, has_clear);
    if px >= dx && px < dx + dw && py >= dy && py < dy + dh {
        return CenterHit::DndToggle;
    }
    if has_clear {
        let (cx, cy, cw, ch) = clear_btn_rect(w);
        if px >= cx && px < cx + cw && py >= cy && py < cy + ch {
            return CenterHit::ClearAll;
        }
    }
    if py < HDR_H || py >= h - 6.0 {
        return CenterHit::None;
    }
    let rel_y = py - HDR_H - 4.0 + st.scroll_px;
    if rel_y < 0.0 {
        return CenterHit::None;
    }
    let step = CARD_H + CARD_GAP;
    let idx = (rel_y / step).floor() as isize;
    if idx < 0 || (idx as usize) >= st.history.len() {
        return CenterHit::None;
    }
    let in_card_y = rel_y - (idx as f32) * step;
    if in_card_y > CARD_H || px < PAD || px >= w - PAD {
        return CenterHit::None;
    }
    let entry = &st.history[idx as usize];
    let card_x = PAD;
    let card_w = w - PAD * 2.0;
    let close_cx = card_x + card_w - 19.0;
    let close_cy = CARD_H * 0.5;
    let d2 = (px - close_cx).powi(2) + (in_card_y - close_cy).powi(2);
    if d2 <= 13.5 * 13.5 {
        return CenterHit::Dismiss(entry.id);
    }
    CenterHit::Activate(entry.id)
}

pub fn format_age(created_unix: u64) -> String {
    let now = now_unix();
    let diff = now.saturating_sub(created_unix);
    if diff < 45 {
        "now".to_string()
    } else if diff < 3600 {
        format!("{}m", diff / 60)
    } else if diff < 86400 {
        format!("{}h", diff / 3600)
    } else {
        format!("{}d", diff / 86400)
    }
}

pub fn draw_center_panel(
    canvas: &mut [u8],
    w: u32,
    h: u32,
    font: &fontdue::Font,
    _icon_font: Option<&fontdue::Font>,
) {
    let icon_font = crate::liquid::alert_icon_font();
    let s = w as f32 / CENTER_W as f32;
    let lw = CENTER_W as f32;
    let lh = h as f32 / s;
    let reg = design::ui_regular();

    let (items, dnd, scroll, hover_id, hover_close, hover_dnd, hover_clear) = {
        let st = store().read().unwrap();
        (
            st.history.clone(),
            st.dnd,
            st.scroll_px,
            st.hover_id,
            st.hover_close_id,
            st.hover_dnd,
            st.hover_clear,
        )
    };

    // Header title + count badge
    let title_st = design::Style::new(14.5 * s, [246, 246, 248]);
    let tw = design::text_mid(canvas, w, h, font, "Notifications", PAD * s, 24.0 * s, title_st);
    if !items.is_empty() {
        let cnt_str = items.len().to_string();
        let cnt_st = design::Style::new(10.5 * s, [224, 226, 232]);
        let cw = design::width(font, &cnt_str, cnt_st) + 12.0 * s;
        let ch = 18.0 * s;
        let cx = PAD * s + tw + 8.0 * s;
        let cy = (24.0 - 9.0) * s;
        design::fill_rr_alpha(canvas, w, h, cx, cy, cw, ch, ch * 0.5, [255, 255, 255], 0.12);
        design::text_mid_c(canvas, w, h, font, &cnt_str, cx + cw * 0.5, 24.0 * s, cnt_st);
    }

    // DND pill button
    let (dx, dy, dw, dh) = dnd_btn_rect(lw, !items.is_empty());
    let dnd_a = if dnd {
        0.94
    } else if hover_dnd {
        0.16
    } else {
        0.09
    };
    design::fill_rr_alpha(
        canvas,
        w,
        h,
        dx * s,
        dy * s,
        dw * s,
        dh * s,
        (dh * 0.5) * s,
        [255, 255, 255],
        dnd_a,
    );
    let dnd_ink = if dnd { [8, 8, 10] } else { [220, 222, 228] };
    design::text_mid_c(
        canvas,
        w,
        h,
        font,
        if dnd { "DND on" } else { "DND" },
        (dx + dw * 0.5) * s,
        (dy + dh * 0.5) * s,
        design::Style::new(10.5 * s, dnd_ink),
    );

    // Clear pill button
    if !items.is_empty() {
        let (cx, cy, cw, ch) = clear_btn_rect(lw);
        let ca = if hover_clear { 0.18 } else { 0.09 };
        design::fill_rr_alpha(
            canvas,
            w,
            h,
            cx * s,
            cy * s,
            cw * s,
            ch * s,
            (ch * 0.5) * s,
            [255, 255, 255],
            ca,
        );
        design::text_mid_c(
            canvas,
            w,
            h,
            font,
            "Clear",
            (cx + cw * 0.5) * s,
            (cy + ch * 0.5) * s,
            design::Style::new(10.5 * s, [226, 228, 234]),
        );
    }


    if items.is_empty() {
        let cy = (HDR_H + (lh - HDR_H) * 0.48) * s;
        if let Some(ifont) = icon_font {
            let cp = if dnd { '\u{E7F6}' } else { '\u{E7F5}' };
            draw_glyph_centred(
                canvas,
                w,
                h,
                ifont,
                cp,
                28.0 * s,
                (lw * 0.5) * s,
                cy - 16.0 * s,
                [112, 116, 124],
                1.0,
            );
        }
        design::text_mid_c(
            canvas,
            w,
            h,
            font,
            if dnd { "Alerts silenced" } else { "All caught up" },
            (lw * 0.5) * s,
            cy + 15.0 * s,
            design::Style::new(13.0 * s, [166, 170, 178]),
        );
        return;
    }

    let list_top = (HDR_H + 2.0) * s;
    let list_bot = (lh - 8.0) * s;
    let card_w = (lw - PAD * 2.0) * s;
    let card_x = PAD * s;

    for (idx, entry) in items.iter().enumerate() {
        let y_log = HDR_H + 4.0 + (idx as f32) * (CARD_H + CARD_GAP) - scroll;
        if y_log + CARD_H < HDR_H || y_log > lh - 6.0 {
            continue;
        }
        let y = y_log * s;
        let ch = CARD_H * s;
        let hovered = hover_id == Some(entry.id);
        let fill_a = if hovered { 0.085 } else { 0.048 };
        design::fill_rr_alpha(
            canvas,
            w,
            h,
            card_x,
            y,
            card_w,
            ch,
            CARD_R * s,
            [255, 255, 255],
            fill_a,
        );

        // Critical urgency bar
        if entry.urgency == Urgency::Critical {
            design::fill_rr_alpha(
                canvas,
                w,
                h,
                card_x + 5.0 * s,
                y + ch * 0.5 - 12.0 * s,
                2.5 * s,
                24.0 * s,
                1.25 * s,
                [248, 113, 113],
                0.92,
            );
        }

        // App icon / fallback glyph
        let icon_sz = 36.0 * s;
        let icon_x = card_x + 12.0 * s;
        let icon_y = y + (ch - icon_sz) * 0.5;
        if let Some(rgba) = &entry.icon {
            blit_rgba_rounded_clipped(
                canvas,
                w,
                h,
                rgba,
                ICON_PX as u32,
                ICON_PX as u32,
                icon_x,
                icon_y,
                icon_sz,
                icon_sz,
                9.5 * s,
                list_top,
                list_bot,
                1.0,
            );
        } else {
            design::fill_rr_alpha(
                canvas,
                w,
                h,
                icon_x,
                icon_y,
                icon_sz,
                icon_sz,
                9.5 * s,
                if entry.urgency == Urgency::Critical {
                    [248, 113, 113]
                } else {
                    [255, 255, 255]
                },
                if entry.urgency == Urgency::Critical {
                    0.16
                } else {
                    0.08
                },
            );
            if let Some(ifont) = icon_font {
                let col = if entry.urgency == Urgency::Critical {
                    [248, 113, 113]
                } else {
                    [220, 224, 232]
                };
                let ch_glyph = fallback_glyph(&entry.app_name, &entry.summary, entry.urgency);
                draw_glyph_centred(
                    canvas,
                    w,
                    h,
                    ifont,
                    ch_glyph,
                    18.5 * s,
                    icon_x + icon_sz * 0.5,
                    icon_y + icon_sz * 0.5,
                    col,
                    1.0,
                );
            }
        }

        // Text column
        let tx = icon_x + icon_sz + 11.0 * s;
        let max_tw = (card_x + card_w - 38.0 * s - tx).max(40.0);
        let age = format_age(entry.created_unix);
        let meta = format!("{} · {}", entry.app_name, age);
        let meta_st = design::Style::new(
            10.0 * s,
            if entry.urgency == Urgency::Critical {
                [248, 113, 113]
            } else {
                [140, 146, 156]
            },
        );
        let title_st = design::Style::new(12.5 * s, [246, 246, 248]);
        let body_st = design::Style::new(11.0 * s, [186, 190, 198]);

        let meta_s = design::ellipsize(reg, &meta, max_tw, meta_st);
        let title_s = design::ellipsize(font, &entry.summary, max_tw, title_st);
        let body_s = design::ellipsize(reg, &entry.body, max_tw, body_st);

        if y + 10.0 * s >= list_top - 4.0 * s && y + 52.0 * s <= list_bot + 16.0 * s {
            if body_s.is_empty() {
                design::text_mid(canvas, w, h, reg, &meta_s, tx, y + 21.0 * s, meta_st);
                design::text_mid(canvas, w, h, font, &title_s, tx, y + 38.5 * s, title_st);
            } else {
                design::text_mid(canvas, w, h, reg, &meta_s, tx, y + 14.5 * s, meta_st);
                design::text_mid(canvas, w, h, font, &title_s, tx, y + 30.5 * s, title_st);
                design::text_mid(canvas, w, h, reg, &body_s, tx, y + 46.5 * s, body_st);
            }
        }

        // Per-card dismiss X button
        let cx = card_x + card_w - 19.0 * s;
        let cy = y + ch * 0.5;
        let chov = hover_close == Some(entry.id);
        let bg_a = if chov {
            0.24
        } else if hovered {
            0.11
        } else {
            0.05
        };
        design::fill_rr_alpha(
            canvas,
            w,
            h,
            cx - 10.0 * s,
            cy - 10.0 * s,
            20.0 * s,
            20.0 * s,
            10.0 * s,
            [255, 255, 255],
            bg_a,
        );
        if let Some(ifont) = icon_font {
            let ic_col = if chov {
                [255, 255, 255]
            } else {
                [158, 163, 174]
            };
            draw_glyph_centred(canvas, w, h, ifont, '\u{E5CD}', 12.5 * s, cx, cy, ic_col, 1.0);
        }
    }
}

// ---------------------------------------------------------------------------
// Shared crisp icon / glyph drawing helpers (also used by liquid.rs)
// ---------------------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
pub fn draw_glyph_centred(
    canvas: &mut [u8],
    bw: u32,
    bh: u32,
    font: &fontdue::Font,
    ch: char,
    px: f32,
    cx: f32,
    cy: f32,
    rgb: [u8; 3],
    opacity: f32,
) {
    if opacity <= 0.004 || px <= 1.0 {
        return;
    }
    let (m, cov) = lock_timer::rasterize_cached(font, ch, px);
    let gx0 = (cx - m.width as f32 * 0.5).round() as i32;
    let gy0 = (cy - m.height as f32 * 0.5).round() as i32;
    for gy in 0..m.height as i32 {
        let py = gy0 + gy;
        if py < 0 || py >= bh as i32 {
            continue;
        }
        for gx in 0..m.width as i32 {
            let px_i = gx0 + gx;
            if px_i < 0 || px_i >= bw as i32 {
                continue;
            }
            let a = (cov[(gy as usize) * m.width + gx as usize] as f32 / 255.0) * opacity;
            if a <= 0.002 {
                continue;
            }
            let i = ((py as u32 * bw + px_i as u32) * 4) as usize;
            let inv = 1.0 - a;
            canvas[i] = (canvas[i] as f32 * inv + rgb[2] as f32 * a).round() as u8;
            canvas[i + 1] = (canvas[i + 1] as f32 * inv + rgb[1] as f32 * a).round() as u8;
            canvas[i + 2] = (canvas[i + 2] as f32 * inv + rgb[0] as f32 * a).round() as u8;
            canvas[i + 3] =
                ((a + canvas[i + 3] as f32 / 255.0 * inv) * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn blit_rgba_rounded(
    canvas: &mut [u8],
    bw: u32,
    bh: u32,
    src: &[u8],
    sw: u32,
    sh: u32,
    dx: f32,
    dy: f32,
    dw: f32,
    dh: f32,
    radius: f32,
    opacity: f32,
) {
    blit_rgba_rounded_clipped(
        canvas,
        bw,
        bh,
        src,
        sw,
        sh,
        dx,
        dy,
        dw,
        dh,
        radius,
        0.0,
        bh as f32,
        opacity,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn blit_rgba_rounded_clipped(
    canvas: &mut [u8],
    bw: u32,
    bh: u32,
    src: &[u8],
    sw: u32,
    sh: u32,
    dx: f32,
    dy: f32,
    dw: f32,
    dh: f32,
    radius: f32,
    clip_y0: f32,
    clip_y1: f32,
    opacity: f32,
) {
    if opacity <= 0.004
        || dw <= 1.0
        || dh <= 1.0
        || sw == 0
        || sh == 0
        || src.len() < (sw * sh * 4) as usize
    {
        return;
    }
    let x0 = dx.floor().max(0.0) as i32;
    let y0 = dy.floor().max(clip_y0).max(0.0) as i32;
    let x1 = (dx + dw).ceil().min(bw as f32) as i32;
    let y1 = (dy + dh).ceil().min(clip_y1).min(bh as f32) as i32;
    let r = radius.min(dw * 0.5).min(dh * 0.5);
    let hw = dw * 0.5;
    let hh = dh * 0.5;

    for py in y0..y1 {
        let ly = py as f32 + 0.5 - dy;
        let qy = (ly - hh).abs() - (hh - r);
        let v = (ly / dh * sh as f32 - 0.5).clamp(0.0, (sh - 1) as f32);
        let sy0 = v.floor() as u32;
        let sy1 = (sy0 + 1).min(sh - 1);
        let fy = v - sy0 as f32;

        for px in x0..x1 {
            let lx = px as f32 + 0.5 - dx;
            let qx = (lx - hw).abs() - (hw - r);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r;
            let mask = (0.5 - d).clamp(0.0, 1.0);
            if mask <= 0.002 {
                continue;
            }
            let u = (lx / dw * sw as f32 - 0.5).clamp(0.0, (sw - 1) as f32);
            let sx0 = u.floor() as u32;
            let sx1 = (sx0 + 1).min(sw - 1);
            let fx = u - sx0 as f32;

            let sample = |sx: u32, sy: u32, c: usize| -> f32 {
                src[((sy * sw + sx) * 4) as usize + c] as f32
            };
            let bilerp = |c: usize| -> f32 {
                let top = sample(sx0, sy0, c) * (1.0 - fx) + sample(sx1, sy0, c) * fx;
                let bot = sample(sx0, sy1, c) * (1.0 - fx) + sample(sx1, sy1, c) * fx;
                top * (1.0 - fy) + bot * fy
            };
            let sr = bilerp(0);
            let sg = bilerp(1);
            let sb = bilerp(2);
            let sa = (bilerp(3) / 255.0) * mask * opacity;
            if sa <= 0.002 {
                continue;
            }
            let i = ((py as u32 * bw + px as u32) * 4) as usize;
            let inv = 1.0 - sa;
            canvas[i] = (canvas[i] as f32 * inv + sb * sa).round() as u8;
            canvas[i + 1] = (canvas[i + 1] as f32 * inv + sg * sa).round() as u8;
            canvas[i + 2] = (canvas[i + 2] as f32 * inv + sr * sa).round() as u8;
            canvas[i + 3] =
                ((sa + canvas[i + 3] as f32 / 255.0 * inv) * 255.0).clamp(0.0, 255.0) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_markup_handles_tags_and_entities() {
        assert_eq!(
            strip_markup("<b>Hello</b> &amp; <i>world</i><br/>line2"),
            "Hello & world line2"
        );
    }

    #[test]
    fn prettify_app_name_cleans_notify_send() {
        assert_eq!(prettify_app_name("notify-send", "Screenshot saved"), "Screenshots");
        assert_eq!(prettify_app_name("notify-send", "Update ready"), "System");
        assert_eq!(prettify_app_name("Discord", "New message"), "Discord");
    }

    #[test]
    fn intercept_hud_detects_brightness_and_volume() {
        match intercept_hud("notify-send", "Helligkeit: 45%", "", Some("brightness")) {
            Some(HudEvent::Brightness { pct }) => assert!((pct - 45.0).abs() < 0.01),
            other => panic!("expected brightness hud, got {other:?}"),
        }
        match intercept_hud("notify-send", "Stummgeschaltet", "", Some("volume")) {
            Some(HudEvent::Volume { muted, .. }) => assert!(muted),
            other => panic!("expected muted volume hud, got {other:?}"),
        }
        match intercept_hud("notify-send", "Lautstärke: 75%", "", Some("volume")) {
            Some(HudEvent::Volume { pct, muted }) => {
                assert!(!muted);
                assert!((pct - 75.0).abs() < 0.01);
            }
            other => panic!("expected volume hud, got {other:?}"),
        }
    }
}
