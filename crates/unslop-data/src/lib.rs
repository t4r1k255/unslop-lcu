//! Static Data Dragon data, 32x32 RGBA8 Micro-Atlas, fast Turkish-folded
//! champion search, and local `runes.toml` persistence for `unslop-lcu`.

pub mod atlas;
pub mod catalog;
pub mod runes;

use thiserror::Error;

pub use atlas::{
    AtlasManifest, AtlasUv, MicroAtlas, ATLAS_BYTES, ATLAS_SIZE, MAX_TILES, TILES_PER_ROW,
    TILE_SIZE,
};
pub use catalog::{
    cache_dir, fetch_latest_patch, fold_search_key, ChampionData, PerkData, RuneRow, RuneTree,
    SkinData, StatShard, StaticGameData, SummonerSpell, DEFAULT_PATCH, STAT_SHARD_ROWS,
};
pub use runes::{default_runes_path, RuneStore};

/// Errors produced by `unslop-data`.
#[derive(Debug, Error)]
pub enum DataError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("TOML serialization error: {0}")]
    TomlSerialize(#[from] toml::ser::Error),
    #[error("TOML deserialization error: {0}")]
    TomlDeserialize(#[from] toml::de::Error),
    #[error("HTTP error: {0}")]
    Http(String),
    #[error("atlas overflow: exceeded {max} tiles")]
    AtlasFull { max: usize },
    #[error("invalid atlas pixel buffer size: expected {expected}, got {actual}")]
    InvalidAtlasSize { expected: usize, actual: usize },
    #[error("PNG decode error: {0}")]
    Png(#[from] png::DecodingError),
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use unslop_proto::{PositionPref, RuneTemplate};

    fn unique_temp_dir(label: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "unslop_data_{label}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn turkish_folded_search_matches_correctly() {
        assert_eq!(fold_search_key("Kai'Sa"), "kaisa");
        assert_eq!(fold_search_key("Lee Sin"), "leesin");
        assert_eq!(fold_search_key("ŞĞİIÖÜÇşğıöüç"), "sgiioucsgiouc");

        let data = StaticGameData::embedded();
        assert!(data.champions.len() >= 45);

        let mut out = Vec::with_capacity(data.champions.len());
        data.filter_into("kaisa", None, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(data.champions[out[0]].id, 145);

        // Turkish dotted/dotless I folding
        data.filter_into("İRELİA", Some(PositionPref::Top), &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(data.champions[out[0]].name, "Irelia");

        // Role filter isolates champions
        data.filter_into("", Some(PositionPref::Utility), &mut out);
        assert!(!out.is_empty());
        assert!(out
            .iter()
            .all(|&i| data.champions[i].has_role(PositionPref::Utility)));
    }

    #[test]
    fn filter_is_sub_millisecond_over_1000_iterations() {
        let data = StaticGameData::embedded();
        let mut out = Vec::with_capacity(data.champions.len());
        let start = Instant::now();
        for _ in 0..1000 {
            data.filter_into("ka", Some(PositionPref::Bottom), &mut out);
            assert!(!out.is_empty());
        }
        let elapsed = start.elapsed();
        let per_call = elapsed / 1000;
        assert!(
            per_call < Duration::from_millis(1),
            "expected <1ms per filter call, got {per_call:?} (total {elapsed:?})"
        );
    }

    #[test]
    fn micro_atlas_roundtrip_and_take_pixels() {
        let data = StaticGameData::embedded();
        let mut atlas = MicroAtlas::build_from_catalog(&data, None);

        assert_eq!(atlas.pixels().map(|p| p.len()), Some(ATLAS_BYTES));
        assert!(atlas.uv_for_champion(145).is_some()); // Kai'Sa
        assert!(atlas.uv_for_perk(8000).is_some()); // Precision tree
        assert!(atlas.uv_for_perk(8005).is_some()); // PTA keystone
        assert!(atlas.uv_for_perk(5005).is_some()); // AS shard
        assert!(atlas.uv_for_spell(4).is_some()); // Flash

        let dir = unique_temp_dir("atlas");
        atlas.save_to_disk(&dir).expect("save atlas");
        assert!(dir.join("atlas.rgba").exists());
        assert!(dir.join("atlas.json").exists());

        let reloaded = MicroAtlas::load_from_disk(&dir).expect("reload atlas");
        assert_eq!(reloaded.manifest.patch, atlas.manifest.patch);
        assert_eq!(reloaded.uv_for_champion(145), atlas.uv_for_champion(145));
        assert_eq!(reloaded.pixels().map(|p| p.len()), Some(ATLAS_BYTES));

        let taken = atlas.take_pixels();
        assert_eq!(taken.as_ref().map(|v| v.len()), Some(ATLAS_BYTES));
        assert!(atlas.pixels().is_none());
        assert!(atlas.take_pixels().is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rune_store_toml_persistence_and_default_replacement() {
        let dir = unique_temp_dir("runes");
        let path = dir.join("runes.toml");

        // Fresh path seeds starter templates.
        let mut store = RuneStore::load_from_path(&path);
        assert!(!store.templates().is_empty());
        assert!(store.default_for_champion(145).is_some());

        // Insert a new default for Kai'Sa (145) — should clear the old default.
        let new_kaisa = RuneTemplate {
            name: "Kai'Sa — Hail of Blades".to_string(),
            champion_id: Some(145),
            is_default_for_champ: true,
            primary_style_id: 8100,
            sub_style_id: 8000,
            selected_perk_ids: [9923, 8139, 8137, 8135, 9111, 9104, 5005, 5008, 5011],
            preferred_spells: Some((4, 7)),
        };
        store.upsert(new_kaisa.clone());

        let def = store.default_for_champion(145).expect("new default");
        assert_eq!(def.name, "Kai'Sa — Hail of Blades");
        let old_kaisa = store
            .templates()
            .iter()
            .find(|t| t.name == "Kai'Sa — PTA ADC")
            .expect("old template retained");
        assert!(!old_kaisa.is_default_for_champ);

        store.save().expect("save runes.toml");

        // Reload and verify persistence.
        let reloaded = RuneStore::load_from_path(&path);
        assert_eq!(
            reloaded.default_for_champion(145).map(|t| t.name.as_str()),
            Some("Kai'Sa — Hail of Blades")
        );

        let mut mutable = reloaded;
        assert!(mutable.delete("Kai'Sa — Hail of Blades"));
        assert!(!mutable.delete("does not exist"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
