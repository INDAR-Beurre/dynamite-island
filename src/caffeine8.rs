//! A session-only lid and display override. No policy files or idle timers change.
use super::{controlcenter_panel, Island, IslandState};
use smithay_client_toolkit::reexports::{
    calloop::{
        channel,
        timer::{TimeoutAction, Timer},
        LoopHandle,
    },
    client::{delegate_noop, globals::GlobalList, QueueHandle},
    protocols::wp::idle_inhibit::zv1::client::{
        zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1 as Manager,
        zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1 as Inhibitor,
    },
};
use smithay_client_toolkit::shell::WaylandSurface;
use std::time::{Duration, Instant};
use zvariant::OwnedFd;

delegate_noop!(Island: ignore Manager);
delegate_noop!(Island: ignore Inhibitor);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Off,
    Starting,
    On,
    Unavailable,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Starting => "Starting…",
            Self::On => "On · Keep awake",
            Self::Unavailable => "Off · Unavailable",
        }
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Switch {
    pub status: Status,
    motion: Option<(Instant, f32)>,
}

impl Switch {
    const SECONDS: f32 = 0.18;
    pub fn position(self, now: Instant) -> f32 {
        let end = if self.status == Status::On { 1.0 } else { 0.0 };
        let Some((start, from)) = self.motion else {
            return end;
        };
        let t = now.duration_since(start).as_secs_f32() / Self::SECONDS;
        if t >= 1.0 {
            return end;
        }
        let p = crate::morph::Easing::spring_at(0.63, 44.0, Self::SECONDS, t);
        from + p * (end - from)
    }
    pub fn moving(self, now: Instant) -> bool {
        self.motion
            .is_some_and(|(start, _)| now.duration_since(start).as_secs_f32() < Self::SECONDS)
    }
    pub fn set(&mut self, status: Status, now: Instant, animate: bool) -> bool {
        let changed = (self.status == Status::On) != (status == Status::On);
        if changed || !animate {
            self.motion = animate.then(|| (now, self.position(now)));
        }
        self.status = status;
        self.moving(now)
    }
}

// Releasing the FD hands the lid back to elogind. Wayland proxies also
// need an explicit destroy when the client stays connected.
struct Lease {
    _lid: OwnedFd,
    display: Inhibitor,
}
impl Drop for Lease {
    fn drop(&mut self) {
        self.display.destroy();
    }
}

fn acquire_lid() -> zbus::Result<OwnedFd> {
    let bus = zbus::blocking::connection::Builder::system()?
        .method_timeout(Duration::from_secs(3))
        .build()?;
    bus.call_method(
        Some("org.freedesktop.login1"),
        "/org/freedesktop/login1",
        Some("org.freedesktop.login1.Manager"),
        "Inhibit",
        &(
            "handle-lid-switch:idle",
            "caffeine8",
            "Keep the Surface awake with the lid closed",
            "block",
        ),
    )?
    .body()
    .deserialize()
}

// At most one D-Bus call can be in flight. A second click cancels the
// intent immediately. A late reply then just drops its file descriptor.
#[derive(Default)]
struct Request {
    wanted: bool,
    pending: bool,
}
impl Request {
    fn toggle(&mut self) -> bool {
        self.set(!self.wanted)
    }
    fn set(&mut self, on: bool) -> bool {
        let start = on && !self.wanted && !self.pending;
        self.wanted = on;
        self.pending |= start;
        start
    }
    fn finish(&mut self, success: bool) -> Status {
        self.pending = false;
        if !self.wanted {
            Status::Off
        } else if success {
            Status::On
        } else {
            self.wanted = false;
            Status::Unavailable
        }
    }
}

pub(super) struct Controller {
    manager: Option<Manager>,
    replies: channel::Sender<zbus::Result<OwnedFd>>,
    request: Request,
    lease: Option<Lease>,
    animating: bool,
}

impl Controller {
    pub fn install(
        globals: &GlobalList,
        qh: &QueueHandle<Island>,
        handle: &LoopHandle<'static, Island>,
    ) -> Self {
        let (replies, rx) = channel::channel();
        handle
            .insert_source(rx, |event, _, island| {
                if let channel::Event::Msg(result) = event {
                    island.caffeine_reply(result);
                }
            })
            .expect("caffeine8 reply channel");
        Self {
            manager: globals.bind::<Manager, _, _>(qh, 1..=1, ()).ok(),
            replies,
            request: Request::default(),
            lease: None,
            animating: false,
        }
    }
    pub fn status(&self) -> Status {
        if self.manager.is_none() {
            Status::Unavailable
        } else if self.lease.is_some() && !self.request.pending {
            Status::On
        } else if self.request.wanted {
            Status::Starting
        } else {
            Status::Off
        }
    }
    fn toggle(&mut self) -> Status {
        self.apply(None)
    }
    fn set_enabled(&mut self, on: bool) -> Status {
        self.apply(Some(on))
    }
    fn apply(&mut self, desired: Option<bool>) -> Status {
        if self.manager.is_none() {
            eprintln!("caffeine8: compositor lacks idle inhibition");
            return Status::Unavailable;
        }
        let start = match desired {
            Some(on) => self.request.set(on),
            None => self.request.toggle(),
        };
        if start {
            let tx = self.replies.clone();
            // No synchronous system-bus round trip on the compositor thread.
            if let Err(err) =
                std::thread::Builder::new()
                    .name("caffeine8".into())
                    .spawn(move || {
                        let _ = tx.send(acquire_lid());
                    })
            {
                eprintln!("caffeine8: {err}");
                return self.request.finish(false);
            }
        }
        if !self.request.wanted {
            self.lease = None;
            Status::Off
        } else if self.lease.is_some() && !self.request.pending {
            Status::On
        } else {
            Status::Starting
        }
    }
}

impl Island {
    pub(crate) fn toggle_caffeine8(&mut self) {
        let status = self.caffeine8.toggle();
        self.show_caffeine8(status);
    }
    pub(crate) fn set_caffeine8_enabled(&mut self, on: bool) {
        let status = self.caffeine8.set_enabled(on);
        self.show_caffeine8(status);
    }
    fn write_caffeine_status(status: Status) {
        let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from) else {
            return;
        };
        let path = dir.join("dynamite-caffeine8.status");
        let word = match status {
            Status::Off => "off",
            Status::Starting => "starting",
            Status::On => "on",
            Status::Unavailable => "unavailable",
        };
        let tmp = dir.join(format!("dynamite-caffeine8.status.{}", std::process::id()));
        if std::fs::write(&tmp, word).is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
    }

    pub(crate) fn show_caffeine8(&mut self, status: Status) {
        Self::write_caffeine_status(status);
        let animate = self.state == IslandState::ControlCenter && super::cfg().anim_ms > 0;
        if !controlcenter_panel::set_caffeine8(status, animate) || self.caffeine8.animating {
            return;
        }
        let frame = Duration::from_millis(16);
        // Retarget the existing animation in place, even if another tap
        // arrives before the switch settles. Nothing ticks while idle.
        self.caffeine8.animating = self
            .loop_handle
            .insert_source(Timer::from_duration(frame), move |_, _, island| {
                let visible = island.state == IslandState::ControlCenter;
                let moving = visible && controlcenter_panel::switch_animating();
                if visible {
                    island.draw_if_ready();
                }
                island.caffeine8.animating = moving;
                if moving {
                    TimeoutAction::ToDuration(frame)
                } else {
                    TimeoutAction::Drop
                }
            })
            .is_ok();
    }

    fn caffeine_reply(&mut self, result: zbus::Result<OwnedFd>) {
        let c = &mut self.caffeine8;
        if let Err(err) = &result {
            eprintln!("caffeine8: could not inhibit lid sleep: {err}");
        }
        c.lease = match (result, self.layer.as_ref(), c.manager.as_ref()) {
            (Ok(lid), Some(layer), Some(manager)) if c.request.wanted => Some(Lease {
                _lid: lid,
                display: manager.create_inhibitor(layer.wl_surface(), &self.qh, ()),
            }),
            _ => None,
        };
        let status = c.request.finish(c.lease.is_some());
        self.show_caffeine8(status);
        if self.state == IslandState::ControlCenter {
            self.draw_if_ready();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn switch_reverses_without_a_jump_and_finishes_exactly() {
        let mut switch = Switch::default();
        let t = Instant::now();
        assert_eq!(switch.position(t), 0.0);
        assert!(switch.set(Status::On, t, true));
        let mid = t + Duration::from_millis(36);
        let x = switch.position(mid);
        assert!(x > 0.0 && x < 1.0);
        assert!(switch.set(Status::Off, mid, true));
        assert_eq!(switch.position(mid), x);
        let end = mid + Duration::from_millis(200);
        assert!(!switch.moving(end));
        assert_eq!(switch.position(end), 0.0);
        assert!(!switch.set(Status::On, end, false));
        assert_eq!(switch.position(end), 1.0);
    }
    #[test]
    fn cancelled_reply_never_turns_the_display_override_back_on() {
        let mut r = Request::default();
        assert!(r.toggle());
        assert!(!r.toggle());
        assert_eq!(r.finish(true), Status::Off);
        assert!(r.toggle());
        assert_eq!(r.finish(false), Status::Unavailable);
        assert!(r.toggle(), "failure can be retried");
    }
    #[test]
    fn rapid_taps_share_one_request_and_respect_last_intent() {
        let mut r = Request::default();
        assert!(r.toggle());
        for _ in 0..100 {
            assert!(!r.toggle());
        }
        assert_eq!(r.finish(true), Status::On);
        assert!(!r.toggle());
        assert!(!r.wanted && !r.pending);
    }
}
