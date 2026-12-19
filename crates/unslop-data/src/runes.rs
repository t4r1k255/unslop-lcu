//! Local `runes.toml` persistence and per-champion default rune templates.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use unslop_proto::RuneTemplate;

use crate::DataError;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct RuneFile {
    #[serde(default)]
    templates: Vec<RuneTemplate>,
}

/// Manages local rune templates persisted in `runes.toml`.
#[derive(Debug, Clone)]
pub struct RuneStore {
    path: PathBuf,
    templates: Vec<RuneTemplate>,
}

/// Platform default config path (`<config_dir>/unslop-lcu/runes.toml`).
pub fn default_runes_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("unslop-lcu")
        .join("runes.toml")
}

impl RuneStore {
    /// Load `runes.toml` from the default config path (seeding starter meta
    /// templates if the file does not exist).
    pub fn load_default() -> Self {
        Self::load_from_path(default_runes_path())
    }

    /// Load `runes.toml` from a specific path (seeding starter meta templates
    /// if the file does not exist or cannot be parsed).
    pub fn load_from_path(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let templates = fs::read_to_string(&path)
            .ok()
            .and_then(|raw| toml::from_str::<RuneFile>(&raw).ok())
            .map(|f| f.templates)
            .filter(|t| !t.is_empty())
            .unwrap_or_else(starter_templates);
        Self { path, templates }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn templates(&self) -> &[RuneTemplate] {
        &self.templates
    }

    /// Find the default rune template assigned to `champ_id`, if any.
    pub fn default_for_champion(&self, champ_id: i32) -> Option<&RuneTemplate> {
        self.templates
            .iter()
            .find(|t| t.champion_id == Some(champ_id) && t.is_default_for_champ)
    }

    /// Insert or update a rune template by `name`. If
    /// `template.is_default_for_champ` is `true` and `champion_id` is `Some`,
    /// clears `is_default_for_champ` on any previous default for that champion.
    pub fn upsert(&mut self, template: RuneTemplate) {
        if template.is_default_for_champ {
            if let Some(cid) = template.champion_id {
                for existing in &mut self.templates {
                    if existing.champion_id == Some(cid) && existing.name != template.name {
                        existing.is_default_for_champ = false;
                    }
                }
            }
        }
        if let Some(slot) = self.templates.iter_mut().find(|t| t.name == template.name) {
            *slot = template;
        } else {
            self.templates.push(template);
        }
    }

    /// Delete a template by exact `name`. Returns `true` if removed.
    pub fn delete(&mut self, name: &str) -> bool {
        let before = self.templates.len();
        self.templates.retain(|t| t.name != name);
        self.templates.len() != before
    }

    /// Persist all templates to `self.path` as TOML.
    pub fn save(&self) -> Result<(), DataError> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let file = RuneFile {
            templates: self.templates.clone(),
        };
        let encoded = toml::to_string_pretty(&file)?;
        fs::write(&self.path, encoded)?;
        Ok(())
    }
}

/// Sensible starter meta templates seeded on first launch.
pub fn starter_templates() -> Vec<RuneTemplate> {
    vec![
        RuneTemplate {
            name: "Kai'Sa — PTA ADC".to_string(),
            champion_id: Some(145),
            is_default_for_champ: true,
            primary_style_id: 8000, // Precision
            sub_style_id: 8300,     // Inspiration
            selected_perk_ids: [8005, 9111, 9103, 8014, 8304, 8345, 5005, 5008, 5011],
            preferred_spells: Some((4, 21)),
        },
        RuneTemplate {
            name: "Lee Sin — Conqueror Jungle".to_string(),
            champion_id: Some(64),
            is_default_for_champ: true,
            primary_style_id: 8000, // Precision
            sub_style_id: 8300,     // Inspiration
            selected_perk_ids: [8010, 9111, 9104, 8014, 8304, 8347, 5005, 5008, 5011],
            preferred_spells: Some((4, 11)),
        },
        RuneTemplate {
            name: "Ahri — Electrocute Mid".to_string(),
            champion_id: Some(103),
            is_default_for_champ: true,
            primary_style_id: 8100, // Domination
            sub_style_id: 8200,     // Sorcery
            selected_perk_ids: [8112, 8139, 8137, 8106, 8226, 8210, 5005, 5008, 5011],
            preferred_spells: Some((4, 14)),
        },
        RuneTemplate {
            name: "Thresh — Aftershock Support".to_string(),
            champion_id: Some(412),
            is_default_for_champ: true,
            primary_style_id: 8400, // Resolve
            sub_style_id: 8300,     // Inspiration
            selected_perk_ids: [8439, 8463, 8473, 8242, 8306, 8347, 5007, 5001, 5011],
            preferred_spells: Some((4, 14)),
        },
        RuneTemplate {
            name: "Darius — Conqueror Top".to_string(),
            champion_id: Some(122),
            is_default_for_champ: true,
            primary_style_id: 8000, // Precision
            sub_style_id: 8400,     // Resolve
            selected_perk_ids: [8010, 9111, 9104, 8299, 8444, 8451, 5005, 5008, 5011],
            preferred_spells: Some((4, 6)),
        },
    ]
}
