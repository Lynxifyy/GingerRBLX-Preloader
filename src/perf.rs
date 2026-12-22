//! Adaptive performance governor.
//!
//! Inputs: per-frame CPU/GPU frame time (ms) and Android thermal status.
//! Outputs: a resolution scale, an FPS cap, and a quality tier.
//!
//! The controller is deliberately simple and deterministic so it can be unit
//! tested without a GPU: it drives the 95th-percentile frame time toward the
//! deadline implied by `target_fps`, with hysteresis so it does not oscillate.

use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GovernorOutput {
    pub resolution_scale: f32,
    pub fps_cap: u32,
    pub quality_tier: u8,
}

#[derive(Clone, Copy, Debug)]
pub struct GovernorConfig {
    pub target_fps: u32,
    pub min_scale: f32,
    pub max_scale: f32,
    pub window: usize,
    /// Fraction of the deadline we treat as "we have headroom" (raise scale).
    pub raise_margin: f32,
    /// Fraction of the deadline we treat as "we are over budget" (drop scale).
    pub drop_margin: f32,
    /// Deadline (Hz) used while FPS is unlocked. 360 gives aggressive burst pacing
    /// on high-refresh panels while still leaving the renderer headroom to breathe.
    pub burst_hz: u32,
}

impl Default for GovernorConfig {
    fn default() -> Self {
        Self {
            target_fps: 60,
            min_scale: 0.5,
            max_scale: 1.0,
            window: 90,
            raise_margin: 0.80,
            drop_margin: 1.05,
            burst_hz: 360,
        }
    }
}

pub struct Governor {
    cfg: GovernorConfig,
    samples: VecDeque<f32>,
    ewma: f32,
    scale: f32,
    quality: u8,
    thermal: i32,
    last: GovernorOutput,
    /// Consecutive good/bad frames, used for hysteresis.
    good: u32,
    bad: u32,
    /// Reused percentile scratch, so `step()` does not allocate per frame.
    scratch: Vec<f32>,
    /// p95 computed by the last `step()`; read lock-free by stats.
    p95_cached: f32,
    /// Frame-time jitter as standard deviation (ms) over the sample window.
    jitter_ms: f32,
    /// 0..100 stability score from jitter vs the pacing deadline.
    smoothness: u32,
    /// Reused jitter scratch, so `step()` does not allocate.
    jitter_scratch: Vec<f32>,
}

impl Governor {
    pub fn new(cfg: GovernorConfig) -> Self {
        let scale = cfg.max_scale.clamp(cfg.min_scale, 1.0);
        let out = GovernorOutput {
            resolution_scale: scale,
            fps_cap: cfg.target_fps,
            quality_tier: 3,
        };
        Self {
            samples: VecDeque::with_capacity(cfg.window.max(8)),
            ewma: 16.0,
            scale,
            quality: 3,
            thermal: 0,
            last: out,
            good: 0,
            bad: 0,
            scratch: Vec::with_capacity(cfg.window.max(8)),
            p95_cached: 0.0,
            jitter_ms: 0.0,
            smoothness: 100,
            jitter_scratch: Vec::with_capacity(cfg.window.max(8)),
            cfg,
        }
    }

    pub fn set_target_fps(&mut self, fps: u32) {
        // 0 is a real "uncapped" request; the governor still budgets against 240 Hz
        // so a fast device raises resolution instead of chasing an impossible deadline.
        self.cfg.target_fps = if fps == 0 { 0 } else { fps.clamp(30, 360) };
        self.last.fps_cap = self.cfg.target_fps;
    }

    pub fn target_fps(&self) -> u32 {
        self.cfg.target_fps
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn thermal(&self) -> i32 {
        self.thermal
    }

    /// Pin the render scale from outside the controller (manual override).
    pub fn set_scale(&mut self, scale: f32) {
        self.scale = scale.clamp(self.cfg.min_scale, self.cfg.max_scale);
        self.last.resolution_scale = self.scale;
    }

    /// Feed one frame. `frame_ms` is the measured frame time, `thermal` is the
    /// Android `PowerManager` thermal status (0 none .. 3 severe).
    pub fn report_frame(&mut self, frame_ms: f32, thermal: i32) {
        if !frame_ms.is_finite() || frame_ms <= 0.0 {
            return;
        }
        if self.samples.len() == self.cfg.window {
            self.samples.pop_front();
        }
        self.samples.push_back(frame_ms);
        self.ewma = if self.ewma <= 0.0 {
            frame_ms
        } else {
            self.ewma * 0.9 + frame_ms * 0.1
        };
        self.jitter_ms = self.jitter_ms * 0.9 + (frame_ms - self.ewma).abs() * 0.1;
        self.thermal = thermal.clamp(0, 6);
    }

    /// Update thermal pressure without a frame sample (sampled ~1 Hz).
    pub fn set_thermal(&mut self, thermal: i32) {
        self.thermal = thermal.clamp(0, 6);
    }

    /// 95th-percentile frame time. O(n) selection, no per-call allocation.
    pub fn p95(&mut self) -> f32 {
        self.percentile(0.95)
    }

    /// 99th-percentile frame time, for the worst-case stutter budget.
    pub fn p99(&mut self) -> f32 {
        self.percentile(0.99)
    }

    /// p95 from the most recent `step()`, without touching the sample window.
    pub fn p95_cached(&self) -> f32 {
        self.p95_cached
    }

    fn compute_jitter(&mut self) -> f32 {
        if self.samples.is_empty() {
            return 0.0;
        }
        self.jitter_scratch.clear();
        self.jitter_scratch.extend(self.samples.iter().copied());
        let mean = self.jitter_scratch.iter().sum::<f32>() / self.jitter_scratch.len() as f32;
        let var = self
            .jitter_scratch
            .iter()
            .map(|x| (x - mean) * (x - mean))
            .sum::<f32>()
            / self.jitter_scratch.len() as f32;
        var.sqrt()
    }

    fn percentile(&mut self, q: f32) -> f32 {
        if self.samples.is_empty() {
            return 0.0;
        }
        self.scratch.clear();
        self.scratch.extend(self.samples.iter().copied());
        let idx = (((self.scratch.len() - 1) as f32) * q).round() as usize;
        let idx = idx.min(self.scratch.len() - 1);
        let (_, nth, _) = self.scratch.select_nth_unstable_by(idx, |a, b| {
            a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)
        });
        *nth
    }

    pub fn ewma(&self) -> f32 {
        self.ewma
    }

    /// EWMA of frame-time deviation from the running mean (ms).
    pub fn jitter_ms(&self) -> f32 {
        self.jitter_ms
    }

    /// 0..100 stability score. 100 = perfectly paced, 0 = stuttering.
    pub fn smoothness(&self) -> u32 {
        self.smoothness
    }

    /// True when the renderer is inside the pacing budget with jitter to spare,
    /// i.e. there is room to raise resolution without hurting smoothness.
    /// Deliberately independent of the good-frame counter so a scale-upscale
    /// cycle cannot snap it off mid-run.
    pub fn has_headroom(&self) -> bool {
        self.smoothness >= 90
    }

    /// Recompute the outputs. Call once per tick, not once per frame.
    pub fn step(&mut self) -> GovernorOutput {
        let pacing_hz = if self.cfg.target_fps == 0 { self.cfg.burst_hz } else { self.cfg.target_fps };
        let target_ms = 1000.0 / pacing_hz as f32;
        let p95 = self.p95();
        self.p95_cached = p95;
        self.jitter_ms = self.compute_jitter();
        // Stability: jitter that stays well under the deadline is smooth; jitter
        // pushing past the deadline is a stutter. Clamp-light mapping into 0..100.
        let deadline_room = (target_ms - self.jitter_ms.max(0.0)).max(0.0) / target_ms.max(0.001);
        self.smoothness = (100.0 * deadline_room.clamp(0.0, 1.0)) as u32;

        if p95 > 0.0 {
            if p95 > target_ms * self.cfg.drop_margin {
                self.bad = self.bad.saturating_add(1);
                self.good = 0;
            } else if p95 < target_ms * self.cfg.raise_margin {
                self.good = self.good.saturating_add(1);
                self.bad = 0;
            } else {
                self.good = 0;
                self.bad = 0;
            }
        }

        // Proportional correction, gated by hysteresis (2 bad / 30 good frames).
        if self.bad >= 2 {
            let ratio = (target_ms / p95.max(0.01)).clamp(0.55, 1.0);
            let step = 0.85 + 0.15 * ratio; // never collapse in one frame
            self.scale = (self.scale * step).clamp(self.cfg.min_scale, self.cfg.max_scale);
            self.bad = 0;
        } else if self.good >= 30 {
            self.scale = (self.scale + 0.02).clamp(self.cfg.min_scale, self.cfg.max_scale);
            self.good = 0;
        }

        // Thermal pressure caps the scale and quality even if frame time is fine.
        let thermal_cap = match self.thermal {
            0 | 1 => self.cfg.max_scale,
            2 => self.cfg.max_scale * 0.85,
            3 => self.cfg.max_scale * 0.70,
            _ => self.cfg.max_scale * 0.55,
        };
        let effective_scale = self.scale.min(thermal_cap);

        self.quality = quality_for(effective_scale, self.thermal);
        self.last = GovernorOutput {
            resolution_scale: effective_scale,
            fps_cap: self.cfg.target_fps,
            quality_tier: self.quality,
        };
        self.last
    }

    pub fn output(&self) -> GovernorOutput {
        self.last
    }

    /// Override the tier reported by the last step (used by manual quality lock).
    pub fn set_output_quality(&mut self, tier: u8) {
        self.last.quality_tier = tier.min(3);
        self.quality = self.last.quality_tier;
    }
}

/// Quality tier 0..3: 3 = full post stack, 0 = bare minimum.
fn quality_for(scale: f32, thermal: i32) -> u8 {
    let base: u8 = if scale >= 0.90 {
        3
    } else if scale >= 0.75 {
        2
    } else if scale >= 0.60 {
        1
    } else {
        0
    };
    let thermal_penalty = match thermal {
        0 | 1 => 0,
        2 => 1,
        3 => 2,
        _ => 3,
    };
    base.saturating_sub(thermal_penalty)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> GovernorConfig {
        GovernorConfig {
            target_fps: 120,
            min_scale: 0.5,
            max_scale: 1.0,
            window: 30,
            ..Default::default()
        }
    }


    #[test]
    fn zero_means_uncapped_not_thirty() {
        let mut g = Governor::new(cfg());
        g.set_target_fps(0);
        assert_eq!(g.target_fps(), 0);
        assert_eq!(g.output().fps_cap, 0);
    }

    #[test]
    fn starts_at_max_scale() {
        let g = Governor::new(cfg());
        assert!((g.scale() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn drops_scale_when_over_budget() {
        let mut g = Governor::new(cfg());
        // 120 fps => 8.33 ms deadline. Feed 20 ms frames.
        for _ in 0..40 {
            g.report_frame(20.0, 0);
            g.step();
        }
        assert!(g.scale() < 1.0, "scale should drop, got {}", g.scale());
        assert!(g.scale() >= 0.5);
    }

    #[test]
    fn raises_scale_with_headroom() {
        let mut g = Governor::new(GovernorConfig {
            max_scale: 1.0,
            window: 30,
            ..cfg()
        });
        for _ in 0..60 {
            g.report_frame(20.0, 0);
            g.step();
        }
        let dropped = g.scale();
        assert!(dropped < 1.0, "should have dropped first, got {dropped}");
        // Now feed very fast frames for a while.
        for _ in 0..2000 {
            g.report_frame(2.0, 0);
            g.step();
        }
        assert!(
            g.scale() > dropped,
            "scale should recover: {} -> {}",
            dropped,
            g.scale()
        );
    }

    #[test]
    fn set_thermal_without_a_frame_is_reported() {
        let mut g = Governor::new(GovernorConfig::default());
        g.set_thermal(2);
        assert_eq!(g.thermal(), 2);
        let out = g.step();
        assert!(out.resolution_scale <= g.cfg.max_scale * 0.85 + 1e-6);
    }

    #[test]
    fn thermal_caps_scale() {
        let mut g = Governor::new(cfg());
        for _ in 0..20 {
            g.report_frame(5.0, 3); // severe thermal, but fast frames
            g.step();
        }
        assert!(
            g.output().resolution_scale <= 0.71,
            "thermal cap not applied: {}",
            g.output().resolution_scale
        );
        assert!(g.output().quality_tier <= 2);
    }

    #[test]
    fn p95_is_robust_to_outliers() {
        let mut g = Governor::new(GovernorConfig {
            window: 100,
            ..cfg()
        });
        for i in 0..100 {
            g.report_frame(if i == 99 { 1000.0 } else { 8.0 }, 0);
        }
        // one huge frame out of 100 is the 95th percentile boundary; ensure finite
        assert!(g.p95() >= 8.0);
        assert!(g.p95() <= 1000.0);
    }

    #[test]
    fn quality_tiers_are_ordered() {
        assert!(quality_for(1.0, 0) >= quality_for(0.8, 0));
        assert!(quality_for(0.8, 0) >= quality_for(0.65, 0));
        assert!(quality_for(0.65, 0) >= quality_for(0.55, 0));
        assert_eq!(quality_for(1.0, 4), 0);
    }

    #[test]
    fn ignores_bad_samples() {
        let mut g = Governor::new(cfg());
        g.report_frame(f32::NAN, 0);
        g.report_frame(0.0, 0);
        g.report_frame(-5.0, 0);
        assert_eq!(g.p95(), 0.0);
    }

    #[test]
    fn uncapped_uses_burst_hz_deadline() {
        // Unlocking fps must not relax the pacing deadline: with burst_hz 360 the
        // governor still sees a 2.78 ms target and drops scale for 8 ms frames.
        let mut g = Governor::new(GovernorConfig {
            target_fps: 0,
            burst_hz: 360,
            window: 40,
            min_scale: 0.5,
            max_scale: 1.0,
            ..Default::default()
        });
        for _ in 0..60 {
            g.report_frame(8.0, 0);
            g.step();
        }
        assert!(g.scale() < 0.9, "uncapped must still pace: scale {}", g.scale());
        assert_eq!(g.output().fps_cap, 0);
    }

    #[test]
    fn jitter_and_smoothness_track_stability() {
        let mut g = Governor::new(GovernorConfig {
            target_fps: 60,
            window: 40,
            ..Default::default()
        });
        for i in 0..240 {
            // Alternating 14/28 ms frames sit far apart from the 16.7 ms mean.
            g.report_frame(if i % 2 == 0 { 14.0 } else { 28.0 }, 0);
            g.step();
        }
        // The mixed window is jittery; stability must be clearly below 100.
        assert!(g.jitter_ms() > 0.5, "jitter not tracked: {}", g.jitter_ms());
        assert!(g.smoothness() < 100, "smoothness must drop under jitter: {}", g.smoothness());

        // Fast, perfectly paced frames recover to near-perfect smoothness and
        // cross the "good" hysteresis threshold so headroom is reportable.
        for _ in 0..400 {
            g.report_frame(8.0, 0);
            g.step();
        }
        assert!(
            g.has_headroom(),
            "steady fast frames should report headroom: jitter={} smoothness={} good={}",
            g.jitter_ms(),
            g.smoothness(),
            g.good
        );
    }
}
