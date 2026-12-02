//! Table-driven device parameters: every instrument and effect is described by a list of
//! `ParamDef`s and stores its values in a flat `Vec<f32>` (choices are stored as their index).
//! This gives validation, catalogs, presets and automation for free.

use serde_json::{json, Map, Value};
use std::collections::BTreeMap;

pub struct ParamDef {
    pub name: &'static str,
    pub def: f32,
    pub min: f32,
    pub max: f32,
    pub choices: &'static [&'static str],
    pub doc: &'static str,
}

pub const fn p(name: &'static str, def: f32, min: f32, max: f32, doc: &'static str) -> ParamDef {
    ParamDef { name, def, min, max, choices: &[], doc }
}
pub const fn c(name: &'static str, def: usize, choices: &'static [&'static str], doc: &'static str) -> ParamDef {
    ParamDef { name, def: def as f32, min: 0.0, max: (choices.len() - 1) as f32, choices, doc }
}

pub type Preset = (&'static str, &'static [(&'static str, f32)]);

pub struct Kind {
    pub name: &'static str,
    pub doc: &'static str,
    pub params: &'static [ParamDef],
    pub presets: &'static [Preset],
}

impl Kind {
    pub fn index(&self, name: &str) -> Option<usize> {
        self.params.iter().position(|d| d.name == name)
    }
    fn names(&self) -> String {
        self.params.iter().map(|d| d.name).collect::<Vec<_>>().join(", ")
    }
    pub fn value(&self, idx: usize, v: &Value) -> Result<f32, String> {
        let d = &self.params[idx];
        if !d.choices.is_empty() {
            if let Some(s) = v.as_str() {
                return d
                    .choices
                    .iter()
                    .position(|c| c.eq_ignore_ascii_case(s))
                    .map(|i| i as f32)
                    .ok_or_else(|| format!("{}.{}: '{}' is not one of [{}]", self.name, d.name, s, d.choices.join(", ")));
            }
            if let Some(b) = v.as_bool() {
                if d.choices == ["off", "on"] {
                    return Ok(if b { 1.0 } else { 0.0 });
                }
            }
            if let Some(n) = v.as_f64() {
                if n >= 0.0 && n <= d.max as f64 && n.fract() == 0.0 {
                    return Ok(n as f32);
                }
            }
            return Err(format!("{}.{}: expected one of [{}]", self.name, d.name, d.choices.join(", ")));
        }
        let n = v
            .as_f64()
            .ok_or_else(|| format!("{}.{}: expected a number {}..{}", self.name, d.name, d.min, d.max))? as f32;
        if !n.is_finite() || n < d.min - 1e-6 || n > d.max + 1e-6 {
            return Err(format!("{}.{}={} is out of range {}..{}", self.name, d.name, n, d.min, d.max));
        }
        Ok(n.clamp(d.min, d.max))
    }
    /// defaults <- preset <- explicit params
    pub fn resolve(&self, preset: Option<&str>, map: &BTreeMap<String, Value>) -> Result<Vec<f32>, String> {
        let mut vals: Vec<f32> = self.params.iter().map(|d| d.def).collect();
        if let Some(pn) = preset {
            let pr = self
                .presets
                .iter()
                .find(|(n, _)| n.eq_ignore_ascii_case(pn))
                .ok_or_else(|| {
                    format!(
                        "{}: unknown preset '{}'. Presets: {}",
                        self.name,
                        pn,
                        self.presets.iter().map(|p| p.0).collect::<Vec<_>>().join(", ")
                    )
                })?;
            for (k, v) in pr.1 {
                let i = self.index(k).unwrap_or_else(|| panic!("bad preset key {}.{}", self.name, k));
                vals[i] = *v;
            }
        }
        for (k, v) in map {
            let i = self
                .index(k)
                .ok_or_else(|| format!("{}: unknown parameter '{}'. Parameters: {}", self.name, k, self.names()))?;
            vals[i] = self.value(i, v)?;
        }
        Ok(vals)
    }
    pub fn describe(&self) -> Value {
        let mut params = Map::new();
        for d in self.params {
            let s = if d.choices.is_empty() {
                format!("{} [{}..{}] {}", d.def, d.min, d.max, d.doc)
            } else {
                format!("{} [{}] {}", d.choices[d.def as usize], d.choices.join("|"), d.doc)
            };
            params.insert(d.name.to_string(), Value::String(s));
        }
        json!({
            "doc": self.doc,
            "presets": self.presets.iter().map(|p| p.0).collect::<Vec<_>>(),
            "params": params,
        })
    }
}
