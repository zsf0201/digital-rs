//! 260 ms theme cross-fade state.
//!
//! Switching themes interpolates the 29 color tokens between the previous
//! and the new theme (`ThemeTokens::lerp`, eased with the design contract's
//! `easeStandard` = cubic-bezier(0.2, 0, 0, 1)) without re-laying out the
//! canvas. When the OS asks for reduced motion the caller passes a zero
//! duration and the transition completes immediately.

use std::time::{Duration, Instant};

use digital_ui::{ThemeId, ThemeTokens, theme_spec};

/// Eased progress for `cubic-bezier(0.2, 0, 0, 1)` at linear time `t` in
/// `[0, 1]`. Solves `x(s) = t` with bisection (the curve is monotonic) and
/// evaluates `y(s)`.
pub fn ease_standard(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let x1 = 0.2f64;
    let x2 = 0.0f64;
    let y1 = 0.0f64;
    let y2 = 1.0f64;
    let bx = |s: f64| {
        let u = 1.0 - s;
        3.0 * u * u * s * x1 + 3.0 * u * s * s * x2 + s * s * s
    };
    let by = |s: f64| {
        let u = 1.0 - s;
        3.0 * u * u * s * y1 + 3.0 * u * s * s * y2 + s * s * s
    };
    let target = t as f64;
    let (mut lo, mut hi) = (0.0f64, 1.0f64);
    for _ in 0..28 {
        let mid = 0.5 * (lo + hi);
        if bx(mid) < target {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    by(0.5 * (lo + hi)) as f32
}

#[derive(Clone, Debug)]
pub struct ThemeFade {
    target: ThemeId,
    from: ThemeTokens,
    to: ThemeTokens,
    started: Instant,
    duration: Duration,
    active: bool,
}

impl ThemeFade {
    /// Steady-state fade showing `id` with no transition running.
    pub fn new(id: ThemeId) -> Self {
        let tokens = theme_spec(id).tokens.clone();
        Self {
            target: id,
            from: tokens.clone(),
            to: tokens,
            started: Instant::now(),
            duration: Duration::ZERO,
            active: false,
        }
    }

    pub fn target(&self) -> ThemeId {
        self.target
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Begins a transition from the currently displayed tokens `from` to
    /// `target`. A zero duration (reduced motion) or identical endpoints
    /// completes immediately.
    pub fn begin(&mut self, from: &ThemeTokens, target: ThemeId, duration: Duration) {
        self.from = from.clone();
        self.to = theme_spec(target).tokens.clone();
        self.target = target;
        self.started = Instant::now();
        self.duration = duration;
        self.active = duration > Duration::ZERO && self.from != self.to;
    }

    /// Snaps to the target tokens (transition finished or interrupted).
    pub fn finish(&mut self) {
        self.from = self.to.clone();
        self.active = false;
    }

    /// Eased progress in `[0, 1]` at `now`.
    pub fn progress(&self, now: Instant) -> f32 {
        if !self.active {
            return 1.0;
        }
        let total = self.duration.as_secs_f32();
        if total <= 0.0 {
            return 1.0;
        }
        let elapsed = now.saturating_duration_since(self.started).as_secs_f32();
        ease_standard((elapsed / total).clamp(0.0, 1.0))
    }

    /// Displayed color tokens at `now` (interpolated while active).
    pub fn tokens(&self, now: Instant) -> ThemeTokens {
        if !self.active {
            return self.to.clone();
        }
        let linear = {
            let total = self.duration.as_secs_f32();
            if total <= 0.0 {
                1.0
            } else {
                (now.saturating_duration_since(self.started).as_secs_f32() / total).clamp(0.0, 1.0)
            }
        };
        if linear >= 1.0 {
            return self.to.clone();
        }
        self.from.lerp(&self.to, ease_standard(linear))
    }

    /// True once `now` is at or past the end of the transition.
    pub fn is_done(&self, now: Instant) -> bool {
        !self.active || now.saturating_duration_since(self.started) >= self.duration
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_endpoints_and_monotonicity() {
        assert_eq!(ease_standard(-1.0), 0.0);
        assert_eq!(ease_standard(0.0), 0.0);
        assert_eq!(ease_standard(1.0), 1.0);
        assert_eq!(ease_standard(2.0), 1.0);
        let mut prev = 0.0;
        for i in 1..=20 {
            let v = ease_standard(i as f32 / 20.0);
            assert!(v >= prev, "eased progress must be monotonic");
            prev = v;
        }
        // ease-out flavour: most of the change happens early.
        assert!(ease_standard(0.5) > 0.5);
    }

    #[test]
    fn fade_starts_inactive_at_target() {
        let fade = ThemeFade::new(ThemeId::Inkline);
        assert!(!fade.is_active());
        assert_eq!(fade.target(), ThemeId::Inkline);
        assert_eq!(fade.progress(Instant::now()), 1.0);
        assert_eq!(
            fade.tokens(Instant::now()),
            theme_spec(ThemeId::Inkline).tokens
        );
        assert!(fade.is_done(Instant::now()));
    }

    #[test]
    fn begin_interpolates_between_themes() {
        let from = theme_spec(ThemeId::Inkline).tokens.clone();
        let mut fade = ThemeFade::new(ThemeId::Inkline);
        fade.begin(&from, ThemeId::Graphite, Duration::from_millis(260));
        assert!(fade.is_active());
        assert_eq!(fade.target(), ThemeId::Graphite);
        let now = fade.started + Duration::from_millis(130);
        let mid = fade.tokens(now);
        assert_ne!(mid, from);
        assert_ne!(mid, theme_spec(ThemeId::Graphite).tokens);
        // Channels stay within the endpoint range.
        let to = &theme_spec(ThemeId::Graphite).tokens;
        for (a, b) in [
            (mid.bg.r, (from.bg.r, to.bg.r)),
            (mid.accent.g, (from.accent.g, to.accent.g)),
            (mid.wire_hi.b, (from.wire_hi.b, to.wire_hi.b)),
        ] {
            assert!(a >= b.0.min(b.1) - 1e-6 && a <= b.0.max(b.1) + 1e-6);
        }
        let end = now + Duration::from_millis(300);
        assert_eq!(fade.progress(end), 1.0);
        assert_eq!(fade.tokens(end), *to);
        assert!(fade.is_done(end));
    }

    #[test]
    fn zero_duration_completes_immediately() {
        let from = theme_spec(ThemeId::Inkline).tokens.clone();
        let mut fade = ThemeFade::new(ThemeId::Inkline);
        fade.begin(&from, ThemeId::Phosphor, Duration::ZERO);
        assert!(!fade.is_active());
        assert_eq!(
            fade.tokens(Instant::now()),
            theme_spec(ThemeId::Phosphor).tokens
        );
        assert!(fade.is_done(Instant::now()));
    }

    #[test]
    fn rerouting_mid_fade_starts_from_supplied_tokens() {
        let first = theme_spec(ThemeId::Inkline).tokens.clone();
        let mut fade = ThemeFade::new(ThemeId::Inkline);
        fade.begin(&first, ThemeId::Graphite, Duration::from_millis(260));
        let mid = fade.tokens(Instant::now());
        fade.begin(&mid, ThemeId::Blueprint, Duration::from_millis(260));
        assert_eq!(fade.target(), ThemeId::Blueprint);
        let now = Instant::now();
        let after = now + Duration::from_millis(400);
        assert_eq!(fade.tokens(after), theme_spec(ThemeId::Blueprint).tokens);
        fade.finish();
        assert!(!fade.is_active());
        assert_eq!(fade.tokens(now), theme_spec(ThemeId::Blueprint).tokens);
    }

    #[test]
    fn same_theme_does_not_animate() {
        let from = theme_spec(ThemeId::Graphite).tokens.clone();
        let mut fade = ThemeFade::new(ThemeId::Graphite);
        fade.begin(&from, ThemeId::Graphite, Duration::from_millis(260));
        assert!(!fade.is_active());
    }
}
