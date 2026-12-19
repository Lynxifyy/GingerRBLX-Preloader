//! Module manifests and the in-memory registry.
//!
//! A module is a manifest plus Luau source. Built-ins ship in the APK assets;
//! user modules live in the app's files directory. The registry is pure data —
//! it never runs a script; `Vm` owns execution and tags tasks by module id.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModuleManifest {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub author: String,
    #[serde(default = "one")]
    pub version: String,
    #[serde(default = "utility")]
    pub category: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub builtin: bool,
    #[serde(default)]
    pub default_enabled: bool,
    #[serde(default)]
    pub requires: Vec<String>,
}

fn one() -> String {
    "1.0.0".into()
}
fn utility() -> String {
    "Utility".into()
}

impl ModuleManifest {
    pub fn from_json(s: &str) -> Result<Self, String> {
        serde_json::from_str(s).map_err(|e| e.to_string())
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.id.is_empty() {
            return Err("module id is empty".into());
        }
        if !self
            .id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.')
        {
            return Err(format!("module id '{}' has illegal characters", self.id));
        }
        if self.name.is_empty() {
            return Err(format!("module '{}' has no name", self.id));
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Module {
    pub manifest: ModuleManifest,
    pub source: String,
    pub enabled: bool,
}

pub struct Registry {
    modules: Vec<Module>,
}

impl Registry {
    pub fn new() -> Self {
        Self {
            modules: Vec::new(),
        }
    }

    pub fn insert(&mut self, manifest: ModuleManifest, source: String) -> Result<(), String> {
        manifest.validate()?;
        if self.modules.iter().any(|m| m.manifest.id == manifest.id) {
            return Err(format!("module '{}' already registered", manifest.id));
        }
        let enabled = manifest.default_enabled;
        self.modules.push(Module {
            manifest,
            source,
            enabled,
        });
        Ok(())
    }

    pub fn get(&self, id: &str) -> Option<&Module> {
        self.modules.iter().find(|m| m.manifest.id == id)
    }

    pub fn get_mut(&mut self, id: &str) -> Option<&mut Module> {
        self.modules.iter_mut().find(|m| m.manifest.id == id)
    }

    pub fn remove(&mut self, id: &str) -> bool {
        let before = self.modules.len();
        self.modules.retain(|m| m.manifest.id != id);
        self.modules.len() != before
    }

    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> Result<(), String> {
        match self.get_mut(id) {
            Some(m) => {
                m.enabled = enabled;
                Ok(())
            }
            None => Err(format!("unknown module '{}'", id)),
        }
    }

    pub fn enabled(&self) -> impl Iterator<Item = &Module> {
        self.modules.iter().filter(|m| m.enabled)
    }

    pub fn enabled_count(&self) -> usize {
        self.modules.iter().filter(|m| m.enabled).count()
    }

    pub fn len(&self) -> usize {
        self.modules.len()
    }

    pub fn is_empty(&self) -> bool {
        self.modules.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Module> {
        self.modules.iter()
    }

    pub fn to_json(&self) -> String {
        let items: Vec<_> = self
            .modules
            .iter()
            .map(|m| {
                serde_json::json!({
                    "id": m.manifest.id,
                    "name": m.manifest.name,
                    "author": m.manifest.author,
                    "version": m.manifest.version,
                    "category": m.manifest.category,
                    "description": m.manifest.description,
                    "builtin": m.manifest.builtin,
                    "enabled": m.enabled,
                })
            })
            .collect();
        serde_json::to_string(&items).unwrap_or_else(|_| "[]".into())
    }
}

impl Default for Registry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn man(id: &str, def: bool) -> ModuleManifest {
        ModuleManifest {
            id: id.into(),
            name: id.to_uppercase(),
            author: "t".into(),
            version: "1.0.0".into(),
            category: "Utility".into(),
            description: String::new(),
            builtin: true,
            default_enabled: def,
            requires: vec![],
        }
    }

    #[test]
    fn insert_and_toggle() {
        let mut r = Registry::new();
        r.insert(man("a", true), "print('a')".into()).unwrap();
        r.insert(man("b", false), "print('b')".into()).unwrap();
        assert_eq!(r.enabled_count(), 1);
        r.set_enabled("b", true).unwrap();
        assert_eq!(r.enabled_count(), 2);
        r.set_enabled("a", false).unwrap();
        assert_eq!(r.enabled_count(), 1);
    }

    #[test]
    fn rejects_duplicate_and_bad_ids() {
        let mut r = Registry::new();
        r.insert(man("a", false), "".into()).unwrap();
        assert!(r.insert(man("a", false), "".into()).is_err());
        let mut bad = man("bad id!", false);
        bad.id = "bad id!".into();
        assert!(bad.validate().is_err());
    }

    #[test]
    fn manifest_parses_with_defaults() {
        let m = ModuleManifest::from_json(r#"{"id":"x","name":"X"}"#).unwrap();
        assert_eq!(m.version, "1.0.0");
        assert_eq!(m.category, "Utility");
        assert!(!m.enabled_default());
    }

    #[test]
    fn json_export_lists_enabled_state() {
        let mut r = Registry::new();
        r.insert(man("a", true), "".into()).unwrap();
        let j = r.to_json();
        assert!(j.contains("\"enabled\":true"));
        assert!(j.contains("\"id\":\"a\""));
    }

    impl ModuleManifest {
        fn enabled_default(&self) -> bool {
            self.default_enabled
        }
    }
}
