//! Transient status toasts (bottom-right, above the status bar): at most one
//! at a time, auto-dismissed after 3.5 s, optionally carrying an "Undo"
//! action. Pure state so it can be unit tested without a window.

use std::time::{Duration, Instant};

pub const TOAST_TTL: Duration = Duration::from_millis(3500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastTone {
    Info,
    Ok,
    Warn,
    Err,
}

/// What the optional action button does when clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastAction {
    None,
    Undo,
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub message: String,
    pub tone: ToastTone,
    pub action: ToastAction,
    pub shown_at: Instant,
    pub ttl: Duration,
}

impl Toast {
    pub fn new(message: impl Into<String>, tone: ToastTone, now: Instant) -> Self {
        Self {
            message: message.into(),
            tone,
            action: ToastAction::None,
            shown_at: now,
            ttl: TOAST_TTL,
        }
    }

    pub fn with_undo(mut self) -> Self {
        self.action = ToastAction::Undo;
        self
    }

    pub fn with_ttl(mut self, ttl: Duration) -> Self {
        self.ttl = ttl;
        self
    }

    pub fn elapsed(&self, now: Instant) -> Duration {
        now.saturating_duration_since(self.shown_at)
    }

    pub fn is_expired(&self, now: Instant) -> bool {
        self.elapsed(now) >= self.ttl
    }

    /// Opacity of the entrance/exit fade (180 ms in, 90 ms out) at `now`.
    pub fn opacity(&self, now: Instant) -> f32 {
        let elapsed = self.elapsed(now).as_secs_f32();
        let fade_in = 0.18f32;
        let fade_out = 0.09f32;
        let remaining = self.ttl.as_secs_f32() - elapsed;
        if elapsed < fade_in {
            (elapsed / fade_in).clamp(0.0, 1.0)
        } else if remaining < fade_out {
            (remaining / fade_out).clamp(0.0, 1.0)
        } else {
            1.0
        }
    }

    /// Slide-in offset in pixels (4 px up → 0 over 180 ms) at `now`.
    pub fn slide_px(&self, now: Instant) -> f32 {
        let elapsed = self.elapsed(now).as_secs_f32();
        let t = (elapsed / 0.18).clamp(0.0, 1.0);
        4.0 * (1.0 - crate::theme_fade::ease_standard(t))
    }
}

#[derive(Clone, Debug, Default)]
pub struct Toasts {
    current: Option<Toast>,
}

impl Toasts {
    pub fn new() -> Self {
        Self { current: None }
    }

    /// Replaces any visible toast (at most one is shown).
    pub fn show(&mut self, toast: Toast) {
        self.current = Some(toast);
    }

    pub fn current(&self) -> Option<&Toast> {
        self.current.as_ref()
    }

    pub fn current_mut(&mut self) -> Option<&mut Toast> {
        self.current.as_mut()
    }

    pub fn dismiss(&mut self) {
        self.current = None;
    }

    /// Removes the toast once its TTL elapsed. Returns `true` when something
    /// was removed so the caller can stop requesting frames.
    pub fn tick(&mut self, now: Instant) -> bool {
        if self.current.as_ref().is_some_and(|t| t.is_expired(now)) {
            self.current = None;
            true
        } else {
            false
        }
    }

    pub fn is_animating(&self, now: Instant) -> bool {
        self.current.as_ref().is_some_and(|t| {
            let e = t.elapsed(now).as_secs_f32();
            e < 0.18 || t.ttl.as_secs_f32() - e < 0.09
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_replaces_previous_and_expires_after_ttl() {
        let t0 = Instant::now();
        let mut toasts = Toasts::new();
        toasts.show(Toast::new("已保存", ToastTone::Ok, t0));
        assert_eq!(toasts.current().unwrap().message, "已保存");
        let t1 = t0 + Duration::from_millis(100);
        toasts.show(Toast::new("已打开", ToastTone::Info, t1));
        assert_eq!(toasts.current().unwrap().message, "已打开");
        assert_eq!(toasts.current().unwrap().shown_at, t1);
        let almost = t1 + TOAST_TTL - Duration::from_millis(1);
        assert!(!toasts.tick(almost));
        assert!(toasts.current().is_some());
        let end = t1 + TOAST_TTL;
        assert!(toasts.tick(end));
        assert!(toasts.current().is_none());
        assert!(!toasts.tick(end));
    }

    #[test]
    fn undo_action_and_dismiss() {
        let t0 = Instant::now();
        let mut toasts = Toasts::new();
        toasts.show(Toast::new("已删除", ToastTone::Warn, t0).with_undo());
        assert_eq!(toasts.current().unwrap().action, ToastAction::Undo);
        assert_eq!(t0, toasts.current().unwrap().shown_at);
        toasts.dismiss();
        assert!(toasts.current().is_none());
    }

    #[test]
    fn entrance_and_exit_motion_are_bounded() {
        let t0 = Instant::now();
        let toast = Toast::new("x", ToastTone::Info, t0);
        assert_eq!(toast.opacity(t0), 0.0);
        assert!((toast.slide_px(t0) - 4.0).abs() < 1e-4);
        assert_eq!(toast.opacity(t0 + Duration::from_millis(200)), 1.0);
        assert_eq!(toast.slide_px(t0 + Duration::from_millis(200)), 0.0);
        let fade = toast.opacity(t0 + TOAST_TTL - Duration::from_millis(45));
        assert!(fade > 0.0 && fade < 1.0);
        assert_eq!(toast.opacity(t0 + TOAST_TTL), 0.0);
        assert!(toast.is_expired(t0 + TOAST_TTL));
        let mut toasts = Toasts::new();
        toasts.show(toast);
        assert!(toasts.is_animating(t0));
        assert!(!toasts.is_animating(t0 + Duration::from_millis(500)));
    }

    #[test]
    fn custom_ttl_is_respected() {
        let t0 = Instant::now();
        let toast = Toast::new("x", ToastTone::Err, t0).with_ttl(Duration::from_millis(500));
        assert!(!toast.is_expired(t0 + Duration::from_millis(400)));
        assert!(toast.is_expired(t0 + Duration::from_millis(500)));
    }
}
