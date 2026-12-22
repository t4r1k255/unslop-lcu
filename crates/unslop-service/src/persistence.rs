//! Atomic persistence for durable `unslop-service` state.
//!
//! Volatile timers are deliberately excluded; reboots never replay commands
//! (no automatic accept or pick on startup).

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::Path;

use serde::{Deserialize, Serialize};
use unslop_proto::{
    ChampSelectSessionDto, EndOfGameStatsDto, GameflowPhase, HonorBallotDto, LobbyDto, PerkPageDto,
};

use crate::backend::QueueScenario;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PersistedServiceState {
    pub scenario: QueueScenario,
    pub phase: GameflowPhase,
    pub lobby: Option<LobbyDto>,
    pub in_search: bool,
    pub ready_check_accepted: bool,
    pub champ_select: Option<ChampSelectSessionDto>,
    pub offered_cards: Option<(u64, i64, Vec<i32>)>,
    pub selected_card: Option<i32>,
    pub perk_pages: Vec<PerkPageDto>,
    pub honor_ballot: Option<HonorBallotDto>,
    pub end_of_game: Option<EndOfGameStatsDto>,
}

impl Default for PersistedServiceState {
    fn default() -> Self {
        Self {
            scenario: QueueScenario::Aram,
            phase: GameflowPhase::None,
            lobby: None,
            in_search: false,
            ready_check_accepted: false,
            champ_select: None,
            offered_cards: None,
            selected_card: None,
            perk_pages: Vec::new(),
            honor_ballot: None,
            end_of_game: None,
        }
    }
}

/// Write `state` atomically via `<path>.tmp`, fsync, and rename.
pub fn save_atomic(path: &Path, state: &PersistedServiceState) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let tmp_path = path.with_extension(format!(
        "{}.tmp",
        path.extension()
            .and_then(|e| e.to_str())
            .unwrap_or("state")
    ));
    let bytes = serde_json::to_vec(state)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    {
        let mut file = File::create(&tmp_path)?;
        file.write_all(&bytes)?;
        file.sync_all()?;
    }
    fs::rename(&tmp_path, path)?;
    Ok(())
}

/// Load persisted state if present and valid; returns `None` if missing or corrupt.
pub fn load_if_exists(path: &Path) -> Option<PersistedServiceState> {
    let bytes = fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}
