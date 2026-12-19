//! User-facing configuration and the quality-knob model shared with C++ and Luau.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Settings {
    pub target_fps: u32,
    pub unlock_fps: bool,
    pub adaptive_scale: bool,
    pub render_scale: f32,
    pub min_scale: f32,
    pub max_scale: f32,
    pub quality_tier: u8,
    /// When set, the user's tier wins over the governor's scale-derived tier.
    #[serde(default)]
    pub quality_lock: bool,
    pub shaders: bool,
    pub thermal_guard: bool,
    pub bloom: bool,
    pub ssao: bool,
    pub sharpen: bool,
    pub fxaa: bool,
    pub reduce_motion: bool,
    pub budget_ms: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            target_fps: 60,
            unlock_fps: true,
            adaptive_scale: true,
            render_scale: 1.0,
            min_scale: 0.5,
            max_scale: 1.0,
            quality_tier: 3,
            quality_lock: false,
            shaders: true,
            thermal_guard: true,
            bloom: true,
            ssao: true,
            sharpen: true,
            fxaa: true,
            reduce_motion: false,
            budget_ms: 6.0,
        }
    }
}

impl Settings {
    pub fn clamp(&mut self) {
        self.target_fps = self.target_fps.clamp(30, 240);
        self.render_scale = self.render_scale.clamp(0.35, 1.0);
        self.min_scale = self.min_scale.clamp(0.35, 1.0);
        self.max_scale = self.max_scale.clamp(self.min_scale, 1.0);
        self.quality_tier = self.quality_tier.min(3);
        self.budget_ms = self.budget_ms.clamp(0.5, 16.0);
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }

    pub fn from_json(s: &str) -> Option<Self> {
        serde_json::from_str(s).ok()
    }
}

/// A named performance profile the launcher exposes as a one-tap preset.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Profile {
    pub id: String,
    pub name: String,
    pub target_fps: u32,
    pub render_scale: f32,
    pub quality_tier: u8,
    pub shaders: bool,
}

pub fn builtin_profiles() -> Vec<Profile> {
    vec![
        Profile {
            id: "balanced".into(),
            name: "Balanced".into(),
            target_fps: 60,
            render_scale: 1.0,
            quality_tier: 3,
            shaders: true,
        },
        Profile {
            id: "max".into(),
            name: "Max performance".into(),
            target_fps: 120,
            render_scale: 0.7,
            quality_tier: 1,
            shaders: false,
        },
        Profile {
            id: "battery".into(),
            name: "Battery saver".into(),
            target_fps: 30,
            render_scale: 0.6,
            quality_tier: 1,
            shaders: false,
        },
        Profile {
            id: "cinematic".into(),
            name: "Cinematic".into(),
            target_fps: 60,
            render_scale: 1.0,
            quality_tier: 3,
            shaders: true,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_keeps_ranges_sane() {
        let mut s = Settings {
            target_fps: 999,
            render_scale: 4.0,
            min_scale: 0.9,
            max_scale: 0.2,
            quality_tier: 9,
            budget_ms: 100.0,
            ..Default::default()
        };
        s.clamp();
        assert_eq!(s.target_fps, 240);
        assert_eq!(s.render_scale, 1.0);
        assert!(s.min_scale <= s.max_scale);
        assert_eq!(s.quality_tier, 3);
        assert!(s.budget_ms <= 16.0);
    }

    #[test]
    fn json_round_trip() {
        let s = Settings::default();
        let back = Settings::from_json(&s.to_json()).unwrap();
        assert_eq!(back.target_fps, s.target_fps);
        assert_eq!(back.quality_tier, s.quality_tier);
    }

    #[test]
    fn profiles_have_unique_ids() {
        let p = builtin_profiles();
        let mut ids: Vec<_> = p.iter().map(|x| x.id.clone()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), p.len());
    }
}
