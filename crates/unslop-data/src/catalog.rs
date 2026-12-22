//! Embedded offline League of Legends static game data (champions, skins,
//! runes, stat shards, summoner spells), Turkish-folded search, and optional
//! Data Dragon cache/sync helpers.

use std::path::PathBuf;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use unslop_proto::PositionPref;

use crate::DataError;

/// Default embedded Data Dragon patch version.
pub const DEFAULT_PATCH: &str = "15.1.1";

/// Skin metadata (text-only in UI; no splash art decoding).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkinData {
    pub skin_id: i32,
    pub name: String,
}

/// Champion static catalog entry with precomputed `search_key`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChampionData {
    pub id: i32,
    pub key: &'static str,
    pub name: &'static str,
    pub roles: &'static [PositionPref],
    pub skins: Vec<SkinData>,
    pub search_key: String,
}

impl ChampionData {
    pub fn primary_role(&self) -> PositionPref {
        self.roles.first().copied().unwrap_or(PositionPref::Fill)
    }

    pub fn has_role(&self, role: PositionPref) -> bool {
        if role == PositionPref::Fill || role == PositionPref::Unselected {
            return true;
        }
        self.roles.contains(&role)
    }
}

/// Single rune perk definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PerkData {
    pub id: i32,
    pub name: &'static str,
    pub short_name: &'static str,
}

/// One row of perks inside a rune tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuneRow {
    pub perks: &'static [PerkData],
}

/// Complete rune tree (style ID, keystone row + 3 minor rows).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuneTree {
    pub id: i32,
    pub name: &'static str,
    pub name_tr: &'static str,
    pub color: [u8; 3],
    pub keystones: &'static [PerkData],
    pub rows: [RuneRow; 3],
}

/// Stat shard choice inside a stat shard row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatShard {
    pub id: i32,
    pub label: &'static str,
    pub short: &'static str,
}

/// Summoner spell metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SummonerSpell {
    pub id: i32,
    pub key: &'static str,
    pub name: &'static str,
    pub name_tr: &'static str,
    pub color: [u8; 3],
}

/// Official 3x3 stat shard matrix (Offense, Flex, Defense).
pub const STAT_SHARD_ROWS: [[StatShard; 3]; 3] = [
    [
        StatShard { id: 5005, label: "Saldırı Hızı +10%", short: "AS" },
        StatShard { id: 5008, label: "Değişken Kuvvet +9", short: "AF" },
        StatShard { id: 5007, label: "Yetenek Hızı +8", short: "AH" },
    ],
    [
        StatShard { id: 5008, label: "Değişken Kuvvet +9", short: "AF" },
        StatShard { id: 5010, label: "Hareket Hızı +2%", short: "MS" },
        StatShard { id: 5001, label: "Can +10-180", short: "HP" },
    ],
    [
        StatShard { id: 5011, label: "Can +65", short: "65" },
        StatShard { id: 5013, label: "Sıvışma & Yavaşlatma %10", short: "TN" },
        StatShard { id: 5001, label: "Can +10-180", short: "HP" },
    ],
];

/// Embedded static dataset providing zero-network startup.
#[derive(Debug, Clone)]
pub struct StaticGameData {
    pub patch: String,
    pub champions: Vec<ChampionData>,
    pub rune_trees: &'static [RuneTree],
    pub spells: &'static [SummonerSpell],
}

impl Default for StaticGameData {
    fn default() -> Self {
        Self::embedded()
    }
}

impl StaticGameData {
    /// Load the complete embedded offline dataset.
    pub fn embedded() -> Self {
        let champions = embedded_champions();
        Self {
            patch: DEFAULT_PATCH.to_string(),
            champions,
            rune_trees: RUNE_TREES,
            spells: SUMMONER_SPELLS,
        }
    }

    /// Filter champions into `out` without allocating on the heap (once `out`
    /// has capacity for the catalog).
    pub fn filter_into(&self, query: &str, role: Option<PositionPref>, out: &mut Vec<usize>) {
        out.clear();
        let role_filter = role.filter(|r| *r != PositionPref::Fill && *r != PositionPref::Unselected);

        // Fast path: empty query with no folding needed.
        if query.trim().is_empty() {
            for (idx, champ) in self.champions.iter().enumerate() {
                if role_filter.map_or(true, |r| champ.has_role(r)) {
                    out.push(idx);
                }
            }
            return;
        }

        // Stack-friendly folding into a small buffer to stay allocation-free
        // for typical search queries.
        let mut folded_buf = [0u8; 64];
        let mut len = 0usize;
        for ch in query.chars() {
            if let Some(b) = fold_char_to_ascii(ch) {
                if len < folded_buf.len() {
                    folded_buf[len] = b;
                    len += 1;
                }
            }
        }
        let needle = std::str::from_utf8(&folded_buf[..len]).unwrap_or("");

        for (idx, champ) in self.champions.iter().enumerate() {
            if role_filter.map_or(true, |r| champ.has_role(r))
                && (needle.is_empty() || champ.search_key.contains(needle))
            {
                out.push(idx);
            }
        }
    }

    /// Lookup a champion by Riot champion ID.
    pub fn champion_by_id(&self, id: i32) -> Option<&ChampionData> {
        self.champions.iter().find(|c| c.id == id)
    }

    /// Lookup a rune tree by style ID (e.g. `8000` for Precision).
    pub fn rune_tree_by_id(&self, id: i32) -> Option<&'static RuneTree> {
        self.rune_trees.iter().find(|t| t.id == id)
    }

    /// Lookup a perk name by perk ID across trees and stat shards.
    pub fn perk_name(&self, perk_id: i32) -> Option<&'static str> {
        for tree in self.rune_trees {
            for p in tree.keystones {
                if p.id == perk_id {
                    return Some(p.name);
                }
            }
            for row in &tree.rows {
                for p in row.perks {
                    if p.id == perk_id {
                        return Some(p.name);
                    }
                }
            }
        }
        for row in &STAT_SHARD_ROWS {
            for s in row {
                if s.id == perk_id {
                    return Some(s.label);
                }
            }
        }
        None
    }

    /// Lookup a summoner spell by ID.
    pub fn spell_by_id(&self, id: i32) -> Option<&'static SummonerSpell> {
        self.spells.iter().find(|s| s.id == id)
    }
}

/// Fold a string into a lowercase ASCII search key.
///
/// Maps Turkish characters (`ş/Ş->s`, `ı/I/İ->i`, `ğ/Ğ->g`, `ü/Ü->u`,
/// `ö/Ö->o`, `ç/Ç->c`), strips apostrophes, spaces, and hyphens, and lowercases
/// ASCII letters.
pub fn fold_search_key(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        if let Some(b) = fold_char_to_ascii(ch) {
            out.push(b as char);
        }
    }
    out
}

#[inline]
fn fold_char_to_ascii(ch: char) -> Option<u8> {
    let mapped = match ch {
        'ş' | 'Ş' => 's',
        'ı' | 'I' | 'İ' => 'i',
        'ğ' | 'Ğ' => 'g',
        'ü' | 'Ü' => 'u',
        'ö' | 'Ö' => 'o',
        'ç' | 'Ç' => 'c',
        '\'' | '’' | ' ' | '-' | '_' | '.' => return None,
        c => c.to_ascii_lowercase(),
    };
    if mapped.is_ascii() {
        Some(mapped as u8)
    } else {
        None
    }
}

/// Platform cache directory for Data Dragon icons and the compiled Micro-Atlas.
pub fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from(".cache"))
        .join("unslop-lcu")
}

/// Fetch the latest Data Dragon patch version using standard WebPKI TLS.
pub fn fetch_latest_patch() -> Result<String, DataError> {
    let agent = ureq::Agent::new_with_defaults();
    let body = agent
        .get("https://ddragon.leagueoflegends.com/api/versions.json")
        .config()
        .timeout_global(Some(Duration::from_secs(5)))
        .build()
        .call()
        .map_err(|e| DataError::Http(e.to_string()))?
        .body_mut()
        .read_to_string()
        .map_err(|e| DataError::Http(e.to_string()))?;

    let versions: Vec<String> = serde_json::from_str(&body)?;
    versions
        .into_iter()
        .next()
        .ok_or_else(|| DataError::Http("empty versions.json response".to_string()))
}

// ---------------------------------------------------------------------------
// Embedded Champions (50 iconic champions across all 5 roles)
// ---------------------------------------------------------------------------

fn champ(
    id: i32,
    key: &'static str,
    name: &'static str,
    roles: &'static [PositionPref],
    skin_names: &'static [&'static str],
) -> ChampionData {
    let base_id = id * 1000;
    let skins = skin_names
        .iter()
        .enumerate()
        .map(|(i, s)| SkinData {
            skin_id: base_id + i as i32,
            name: (*s).to_string(),
        })
        .collect();
    ChampionData {
        id,
        key,
        name,
        roles,
        skins,
        search_key: fold_search_key(name),
    }
}

fn embedded_champions() -> Vec<ChampionData> {
    use PositionPref::{Bottom as BOT, Jungle as JGL, Middle as MID, Top as TOP, Utility as SUP};

    vec![
        // TOP (10)
        champ(266, "Aatrox", "Aatrox", &[TOP], &["Default", "Justicar", "Blood Moon", "DRX"]),
        champ(122, "Darius", "Darius", &[TOP], &["Default", "Dunkmaster", "God-King", "High Noon"]),
        champ(86, "Garen", "Garen", &[TOP], &["Default", "Steel Legion", "God-King", "Mecha Kingdoms"]),
        champ(114, "Fiora", "Fiora", &[TOP], &["Default", "PROJECT", "Soaring Sword", "IG"]),
        champ(39, "Irelia", "Irelia", &[TOP, MID], &["Default", "Divine Sword", "Sentinel", "High Noon"]),
        champ(24, "Jax", "Jax", &[TOP, JGL], &["Default", "Temple", "God Staff", "Mecha Kingdoms"]),
        champ(164, "Camille", "Camille", &[TOP], &["Default", "Program", "Coven", "Arcana"]),
        champ(875, "Sett", "Sett", &[TOP, SUP], &["Default", "Mecha Kingdoms", "Obsidian Dragon", "Spirit Blossom"]),
        champ(58, "Renekton", "Renekton", &[TOP], &["Default", "Pool Party", "Renektoy", "PROJECT"]),
        champ(516, "Ornn", "Ornn", &[TOP], &["Default", "Thunder Lord", "Elderwood", "Space Groove"]),
        // JUNGLE (10)
        champ(64, "LeeSin", "Lee Sin", &[JGL], &["Default", "Muay Thai", "God Fist", "Storm Dragon"]),
        champ(254, "Vi", "Vi", &[JGL], &["Default", "Neon Strike", "PROJECT", "Arcane"]),
        champ(121, "Khazix", "Kha'Zix", &[JGL], &["Default", "Mecha", "Dark Star", "Odyssey"]),
        champ(104, "Graves", "Graves", &[JGL], &["Default", "Mafia", "Pool Party", "Sentinel"]),
        champ(141, "Kayn", "Kayn", &[JGL], &["Default", "Soulhunter", "Odyssey", "Nightbringer"]),
        champ(234, "Viego", "Viego", &[JGL], &["Default", "Lunar Beast", "EDG", "Soul Fighter"]),
        champ(59, "JarvanIV", "Jarvan IV", &[JGL], &["Default", "Warring Kingdoms", "Dark Star", "Worlds"]),
        champ(154, "Zac", "Zac", &[JGL], &["Default", "Special Weapon", "Pool Party", "Empyrean"]),
        champ(76, "Nidalee", "Nidalee", &[JGL], &["Default", "Headhunter", "Cosmic Huntress", "DWG"]),
        champ(107, "Rengar", "Rengar", &[JGL, TOP], &["Default", "Headhunter", "Pretty Kitty", "Sentinel"]),
        // MIDDLE (10)
        champ(103, "Ahri", "Ahri", &[MID], &["Default", "Star Guardian", "Spirit Blossom", "Immortalized"]),
        champ(157, "Yasuo", "Yasuo", &[MID, TOP], &["Default", "High Noon", "Nightbringer", "Truth Dragon"]),
        champ(777, "Yone", "Yone", &[MID, TOP], &["Default", "Spirit Blossom", "Dawnbringer", "Inkshadow"]),
        champ(238, "Zed", "Zed", &[MID], &["Default", "Shockblade", "Galaxy Slayer", "PROJECT"]),
        champ(61, "Orianna", "Orianna", &[MID], &["Default", "Winter Wonder", "Dark Star", "T1"]),
        champ(134, "Syndra", "Syndra", &[MID], &["Default", "Atlantean", "Star Guardian", "Withered Rose"]),
        champ(517, "Sylas", "Sylas", &[MID, JGL], &["Default", "Lunar Wraith", "Freljord", "PROJECT"]),
        champ(7, "Leblanc", "LeBlanc", &[MID], &["Default", "Prestigious", "IG", "Coven"]),
        champ(112, "Viktor", "Viktor", &[MID], &["Default", "Creator", "Death Sworn", "High Noon"]),
        champ(268, "Azir", "Azir", &[MID], &["Default", "Galactic", "Warring Kingdoms", "Worlds"]),
        // BOTTOM (10)
        champ(145, "Kaisa", "Kai'Sa", &[BOT], &["Default", "K/DA", "IG", "Inkshadow"]),
        champ(222, "Jinx", "Jinx", &[BOT], &["Default", "Firecracker", "Star Guardian", "Arcane"]),
        champ(81, "Ezreal", "Ezreal", &[BOT], &["Default", "Pulsefire", "Battle Academia", "Porcelain"]),
        champ(51, "Caitlyn", "Caitlyn", &[BOT], &["Default", "Headhunter", "Pulsefire", "Arcane"]),
        champ(67, "Vayne", "Vayne", &[BOT, TOP], &["Default", "Dragonslayer", "PROJECT", "Sentinel"]),
        champ(202, "Jhin", "Jhin", &[BOT], &["Default", "High Noon", "Dark Cosmic", "Shan Hai"]),
        champ(22, "Ashe", "Ashe", &[BOT, SUP], &["Default", "PROJECT", "High Noon", "Lunar Empress"]),
        champ(236, "Lucian", "Lucian", &[BOT], &["Default", "High Noon", "PROJECT", "Victorious"]),
        champ(21, "MissFortune", "Miss Fortune", &[BOT], &["Default", "Gun Goddess", "Battle Bunny", "Ruined"]),
        champ(119, "Draven", "Draven", &[BOT], &["Default", "Gladiator", "Mecha Kingdoms", "Debonair"]),
        // UTILITY / SUPPORT (10)
        champ(412, "Thresh", "Thresh", &[SUP], &["Default", "Dark Star", "High Noon", "Spirit Blossom"]),
        champ(89, "Leona", "Leona", &[SUP], &["Default", "Solar Eclipse", "High Noon", "Battle Academia"]),
        champ(111, "Nautilus", "Nautilus", &[SUP], &["Default", "AstroNautilus", "Shan Hai", "Fright Night"]),
        champ(117, "Lulu", "Lulu", &[SUP], &["Default", "Pool Party", "Star Guardian", "Space Groove"]),
        champ(267, "Nami", "Nami", &[SUP], &["Default", "Koi", "Splendid Staff", "Space Groove"]),
        champ(53, "Blitzcrank", "Blitzcrank", &[SUP], &["Default", "iBlitzcrank", "Space Groove", "Zenith Games"]),
        champ(497, "Rakan", "Rakan", &[SUP], &["Default", "IG", "Elderwood", "Star Guardian"]),
        champ(201, "Braum", "Braum", &[SUP], &["Default", "Dragonslayer", "Santa", "Crime City"]),
        champ(235, "Senna", "Senna", &[SUP, BOT], &["Default", "True Damage", "High Noon", "Lunar Eclipse"]),
        champ(555, "Pyke", "Pyke", &[SUP], &["Default", "Blood Moon", "PROJECT", "Ashen Knight"]),
    ]
}

// ---------------------------------------------------------------------------
// Embedded Rune Trees (all 5 official trees with real Riot perk IDs)
// ---------------------------------------------------------------------------

pub const RUNE_TREES: &[RuneTree] = &[
    RuneTree {
        id: 8000,
        name: "Precision",
        name_tr: "İsabet",
        color: [200, 170, 110],
        keystones: &[
            PerkData { id: 8005, name: "Press the Attack", short_name: "PTA" },
            PerkData { id: 8008, name: "Lethal Tempo", short_name: "LT" },
            PerkData { id: 8021, name: "Fleet Footwork", short_name: "FF" },
            PerkData { id: 8010, name: "Conqueror", short_name: "CONQ" },
        ],
        rows: [
            RuneRow {
                perks: &[
                    PerkData { id: 9101, name: "Absorb Life", short_name: "AL" },
                    PerkData { id: 9111, name: "Triumph", short_name: "TR" },
                    PerkData { id: 8009, name: "Presence of Mind", short_name: "PoM" },
                ],
            },
            RuneRow {
                perks: &[
                    PerkData { id: 9104, name: "Legend: Alacrity", short_name: "ALC" },
                    PerkData { id: 9105, name: "Legend: Haste", short_name: "HST" },
                    PerkData { id: 9103, name: "Legend: Bloodline", short_name: "BL" },
                ],
            },
            RuneRow {
                perks: &[
                    PerkData { id: 8014, name: "Coup de Grace", short_name: "CdG" },
                    PerkData { id: 8017, name: "Cut Down", short_name: "CD" },
                    PerkData { id: 8299, name: "Last Stand", short_name: "LS" },
                ],
            },
        ],
    },
    RuneTree {
        id: 8100,
        name: "Domination",
        name_tr: "Hakimiyet",
        color: [212, 66, 66],
        keystones: &[
            PerkData { id: 8112, name: "Electrocute", short_name: "ELC" },
            PerkData { id: 8128, name: "Dark Harvest", short_name: "DH" },
            PerkData { id: 9923, name: "Hail of Blades", short_name: "HoB" },
        ],
        rows: [
            RuneRow {
                perks: &[
                    PerkData { id: 8126, name: "Cheap Shot", short_name: "CS" },
                    PerkData { id: 8139, name: "Taste of Blood", short_name: "ToB" },
                    PerkData { id: 8143, name: "Sudden Impact", short_name: "SI" },
                ],
            },
            RuneRow {
                perks: &[
                    PerkData { id: 8137, name: "Sixth Sense", short_name: "SS" },
                    PerkData { id: 8140, name: "Grisly Mementos", short_name: "GM" },
                    PerkData { id: 8141, name: "Deep Ward", short_name: "DW" },
                ],
            },
            RuneRow {
                perks: &[
                    PerkData { id: 8135, name: "Treasure Hunter", short_name: "TH" },
                    PerkData { id: 8105, name: "Relentless Hunter", short_name: "RH" },
                    PerkData { id: 8106, name: "Ultimate Hunter", short_name: "UH" },
                ],
            },
        ],
    },
    RuneTree {
        id: 8200,
        name: "Sorcery",
        name_tr: "Büyücülük",
        color: [108, 128, 224],
        keystones: &[
            PerkData { id: 8214, name: "Summon Aery", short_name: "AER" },
            PerkData { id: 8229, name: "Arcane Comet", short_name: "CMT" },
            PerkData { id: 8230, name: "Phase Rush", short_name: "PR" },
        ],
        rows: [
            RuneRow {
                perks: &[
                    PerkData { id: 8224, name: "Axiom Arcanist", short_name: "AX" },
                    PerkData { id: 8226, name: "Manaflow Band", short_name: "MF" },
                    PerkData { id: 8275, name: "Nimbus Cloak", short_name: "NC" },
                ],
            },
            RuneRow {
                perks: &[
                    PerkData { id: 8210, name: "Transcendence", short_name: "TRN" },
                    PerkData { id: 8234, name: "Celerity", short_name: "CEL" },
                    PerkData { id: 8233, name: "Absolute Focus", short_name: "AF" },
                ],
            },
            RuneRow {
                perks: &[
                    PerkData { id: 8237, name: "Scorch", short_name: "SCR" },
                    PerkData { id: 8232, name: "Waterwalking", short_name: "WW" },
                    PerkData { id: 8236, name: "Gathering Storm", short_name: "GS" },
                ],
            },
        ],
    },
    RuneTree {
        id: 8400,
        name: "Resolve",
        name_tr: "Azim",
        color: [98, 198, 108],
        keystones: &[
            PerkData { id: 8437, name: "Grasp of the Undying", short_name: "GRP" },
            PerkData { id: 8439, name: "Aftershock", short_name: "AFT" },
            PerkData { id: 8465, name: "Guardian", short_name: "GRD" },
        ],
        rows: [
            RuneRow {
                perks: &[
                    PerkData { id: 8446, name: "Demolish", short_name: "DML" },
                    PerkData { id: 8463, name: "Font of Life", short_name: "FoL" },
                    PerkData { id: 8401, name: "Shield Bash", short_name: "SB" },
                ],
            },
            RuneRow {
                perks: &[
                    PerkData { id: 8429, name: "Conditioning", short_name: "CND" },
                    PerkData { id: 8444, name: "Second Wind", short_name: "SW" },
                    PerkData { id: 8473, name: "Bone Plating", short_name: "BP" },
                ],
            },
            RuneRow {
                perks: &[
                    PerkData { id: 8451, name: "Overgrowth", short_name: "OG" },
                    PerkData { id: 8453, name: "Revitalize", short_name: "RV" },
                    PerkData { id: 8242, name: "Unflinching", short_name: "UNF" },
                ],
            },
        ],
    },
    RuneTree {
        id: 8300,
        name: "Inspiration",
        name_tr: "İlham",
        color: [73, 180, 200],
        keystones: &[
            PerkData { id: 8351, name: "Glacial Augment", short_name: "GLC" },
            PerkData { id: 8360, name: "Unsealed Spellbook", short_name: "SBK" },
            PerkData { id: 8369, name: "First Strike", short_name: "FS" },
        ],
        rows: [
            RuneRow {
                perks: &[
                    PerkData { id: 8306, name: "Hextech Flashtraption", short_name: "HF" },
                    PerkData { id: 8304, name: "Magical Footwear", short_name: "FW" },
                    PerkData { id: 8321, name: "Cash Back", short_name: "CB" },
                ],
            },
            RuneRow {
                perks: &[
                    PerkData { id: 8313, name: "Triple Tonic", short_name: "TT" },
                    PerkData { id: 8352, name: "Time Warp Tonic", short_name: "TWT" },
                    PerkData { id: 8345, name: "Biscuit Delivery", short_name: "BS" },
                ],
            },
            RuneRow {
                perks: &[
                    PerkData { id: 8347, name: "Cosmic Insight", short_name: "CI" },
                    PerkData { id: 8410, name: "Approach Velocity", short_name: "AV" },
                    PerkData { id: 8316, name: "Jack of All Trades", short_name: "JAT" },
                ],
            },
        ],
    },
];

// ---------------------------------------------------------------------------
// Embedded Summoner Spells
// ---------------------------------------------------------------------------

pub const SUMMONER_SPELLS: &[SummonerSpell] = &[
    SummonerSpell { id: 4, key: "SummonerFlash", name: "Flash", name_tr: "Sıçra", color: [238, 205, 86] },
    SummonerSpell { id: 14, key: "SummonerDot", name: "Ignite", name_tr: "Tutuştur", color: [232, 92, 54] },
    SummonerSpell { id: 11, key: "SummonerSmite", name: "Smite", name_tr: "Çarp", color: [224, 152, 62] },
    SummonerSpell { id: 12, key: "SummonerTeleport", name: "Teleport", name_tr: "Işınlan", color: [158, 96, 228] },
    SummonerSpell { id: 7, key: "SummonerHeal", name: "Heal", name_tr: "Şifa", color: [110, 214, 120] },
    SummonerSpell { id: 21, key: "SummonerBarrier", name: "Barrier", name_tr: "Bariyer", color: [240, 198, 96] },
    SummonerSpell { id: 3, key: "SummonerExhaust", name: "Exhaust", name_tr: "Bitkinlik", color: [190, 134, 72] },
    SummonerSpell { id: 6, key: "SummonerHaste", name: "Ghost", name_tr: "Hayalet", color: [86, 178, 232] },
    SummonerSpell { id: 1, key: "SummonerBoost", name: "Cleanse", name_tr: "Arındır", color: [130, 218, 228] },
    SummonerSpell { id: 13, key: "SummonerMana", name: "Clarity", name_tr: "Berraklık", color: [96, 172, 238] },
    SummonerSpell { id: 32, key: "SummonerSnowball", name: "Mark", name_tr: "İşaret", color: [128, 192, 240] },
];
