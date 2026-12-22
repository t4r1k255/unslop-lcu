//! Shared protocol types, WAMP 1.0 codec, Lockfile parser, DTOs, and
//! worker channel contracts for `unslop-lcu`.
//!
//! Zero networking, zero UI, and zero OS process-inspection dependencies.

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

/// Prefix of the single dedicated editable rune page managed by `unslop-lcu`.
pub const UNSLOP_RUNE_PAGE_NAME: &str = "[Unslop]";

/// Errors produced when parsing lockfiles or WAMP frames.
#[derive(Debug, Error)]
pub enum ProtoError {
    #[error("invalid lockfile format (expected 5 colon-separated fields): {0}")]
    InvalidLockfile(String),
    #[error("invalid lockfile port: {0}")]
    InvalidPort(String),
    #[error("invalid lockfile pid: {0}")]
    InvalidPid(String),
    #[error("invalid WAMP JSON frame: {0}")]
    InvalidWamp(String),
}

// ---------------------------------------------------------------------------
// Lockfile
// ---------------------------------------------------------------------------

/// Parsed League Client lockfile (`<process>:<pid>:<port>:<token>:<protocol>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockfileInfo {
    pub process_name: String,
    pub pid: u32,
    pub port: u16,
    pub token: String,
    pub protocol: String,
}

impl LockfileInfo {
    /// Parse a raw lockfile string.
    pub fn parse(raw: &str) -> Result<Self, ProtoError> {
        let trimmed = raw.trim();
        let parts: Vec<&str> = trimmed.split(':').collect();
        if parts.len() != 5 {
            return Err(ProtoError::InvalidLockfile(trimmed.to_string()));
        }
        let pid = parts[1]
            .parse::<u32>()
            .map_err(|_| ProtoError::InvalidPid(parts[1].to_string()))?;
        let port = parts[2]
            .parse::<u16>()
            .map_err(|_| ProtoError::InvalidPort(parts[2].to_string()))?;
        if parts[3].is_empty() {
            return Err(ProtoError::InvalidLockfile("empty token".to_string()));
        }
        Ok(Self {
            process_name: parts[0].to_string(),
            pid,
            port,
            token: parts[3].to_string(),
            protocol: parts[4].to_string(),
        })
    }

    /// Format back into canonical lockfile format.
    pub fn to_lockfile_string(&self) -> String {
        format!(
            "{}:{}:{}:{}:{}",
            self.process_name, self.pid, self.port, self.token, self.protocol
        )
    }

    /// HTTP Basic Authorization header value (`Basic <base64("riot:<token>")>`).
    pub fn basic_auth_header(&self) -> String {
        let encoded = BASE64.encode(format!("riot:{}", self.token));
        format!("Basic {encoded}")
    }

    /// Base HTTPS URL bound strictly to loopback `127.0.0.1`.
    pub fn base_https_url(&self) -> String {
        format!("https://127.0.0.1:{}", self.port)
    }

    /// Base WSS URL bound strictly to loopback `127.0.0.1`.
    pub fn base_wss_url(&self) -> String {
        format!("wss://127.0.0.1:{}/", self.port)
    }
}

// ---------------------------------------------------------------------------
// WAMP 1.0 Codec
// ---------------------------------------------------------------------------

/// Event type reported by LCU WAMP `OnJsonApiEvent`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum WampEventType {
    Create,
    Update,
    Delete,
    #[serde(other)]
    Unknown,
}

/// Decoded WAMP 1.0 event payload (`[8, "OnJsonApiEvent", { uri, eventType, data, instanceId?, revision? }]`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WampEvent {
    pub uri: String,
    pub event_type: WampEventType,
    #[serde(default)]
    pub data: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instance_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<u64>,
}

/// WAMP 1.0 subscribe frame for all LCU JSON API events.
pub fn wamp_subscribe_frame() -> String {
    r#"[5,"OnJsonApiEvent"]"#.to_string()
}

/// Encode a WAMP 1.0 event frame (used by `mock-lcu`).
pub fn encode_wamp_event(uri: &str, event_type: WampEventType, data: &Value) -> String {
    let payload = WampEvent {
        uri: uri.to_string(),
        event_type,
        data: data.clone(),
        instance_id: None,
        revision: None,
    };
    serde_json::to_string(&(8u8, "OnJsonApiEvent", payload))
        .expect("serializing WAMP frame cannot fail")
}

/// Encode a WAMP 1.0 event frame tagged with `unslop-service` instance & revision.
pub fn encode_service_wamp_event(
    uri: &str,
    event_type: WampEventType,
    data: &Value,
    instance_id: &str,
    revision: u64,
) -> String {
    let payload = WampEvent {
        uri: uri.to_string(),
        event_type,
        data: data.clone(),
        instance_id: Some(instance_id.to_string()),
        revision: Some(revision),
    };
    serde_json::to_string(&(8u8, "OnJsonApiEvent", payload))
        .expect("serializing service WAMP frame cannot fail")
}

/// Parse an incoming WAMP 1.0 text frame.
///
/// Returns `Ok(Some(event))` for `[8, "OnJsonApiEvent", {...}]`,
/// `Ok(None)` for empty/heartbeat/non-event frames, or `Err` on malformed JSON.
pub fn parse_wamp_event(text: &str) -> Result<Option<WampEvent>, ProtoError> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let arr: Value =
        serde_json::from_str(trimmed).map_err(|e| ProtoError::InvalidWamp(e.to_string()))?;
    let Value::Array(mut items) = arr else {
        return Ok(None);
    };
    if items.len() < 3 {
        return Ok(None);
    }
    if items[0].as_u64() != Some(8) {
        return Ok(None);
    }
    if items[1].as_str() != Some("OnJsonApiEvent") {
        return Ok(None);
    }
    let event: WampEvent = serde_json::from_value(items.swap_remove(2))
        .map_err(|e| ProtoError::InvalidWamp(e.to_string()))?;
    Ok(Some(event))
}

// ---------------------------------------------------------------------------
// Gameflow / Session / Patcher / UX Lifecycle
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum GameflowPhase {
    #[default]
    None,
    Lobby,
    Matchmaking,
    CheckedIntoTournament,
    ReadyCheck,
    ChampSelect,
    GameStart,
    FailedToLaunch,
    InProgress,
    Reconnect,
    WaitingForStats,
    PreEndOfGame,
    EndOfGame,
    TerminatedInError,
    #[serde(other)]
    Unknown,
}

impl GameflowPhase {
    /// Returns `true` when killing `LeagueClient.exe` could break an active or
    /// launching match (`GameStart`, `InProgress`, `Reconnect`).
    pub fn is_quit_locked(&self) -> bool {
        matches!(
            self,
            GameflowPhase::GameStart | GameflowPhase::InProgress | GameflowPhase::Reconnect
        )
    }

    /// Returns `true` when a live countdown timer should tick at 1 Hz in the UI.
    pub fn has_countdown_timer(&self) -> bool {
        matches!(self, GameflowPhase::ReadyCheck | GameflowPhase::ChampSelect)
    }

    /// Concise Turkish display label.
    pub fn label_tr(&self) -> &'static str {
        match self {
            GameflowPhase::None => "Boşta",
            GameflowPhase::Lobby => "Lobide",
            GameflowPhase::Matchmaking => "Sırada",
            GameflowPhase::CheckedIntoTournament => "Turnuva",
            GameflowPhase::ReadyCheck => "Maç Bulundu",
            GameflowPhase::ChampSelect => "Şampiyon Seçimi",
            GameflowPhase::GameStart => "Oyun Başlıyor",
            GameflowPhase::FailedToLaunch => "Başlatılamadı",
            GameflowPhase::InProgress => "Oyunda",
            GameflowPhase::Reconnect => "Yeniden Bağlan",
            GameflowPhase::WaitingForStats => "İstatistik Bekleniyor",
            GameflowPhase::PreEndOfGame => "Takdir Ekranı",
            GameflowPhase::EndOfGame => "Maç Sonu",
            GameflowPhase::TerminatedInError => "Hata",
            GameflowPhase::Unknown => "Bilinmiyor",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LoginSessionDto {
    pub state: String,
    pub summoner_id: u64,
    pub account_id: u64,
    pub username: String,
}

impl LoginSessionDto {
    pub fn is_succeeded(&self) -> bool {
        self.state.eq_ignore_ascii_case("SUCCEEDED")
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PatcherStatusDto {
    pub is_corrupted: bool,
    pub is_stopped: bool,
    pub is_up_to_date: bool,
    pub is_update_available: bool,
    pub percent_patched: f32,
}

impl PatcherStatusDto {
    /// Safe to kill UX only when the patcher is not actively downloading/updating.
    pub fn is_idle(&self) -> bool {
        !self.is_corrupted && !self.is_update_available && (self.is_up_to_date || self.is_stopped)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UxState {
    Unknown,
    Running,
    Killed,
    Quit,
    ShowMain,
    MinimizeAll,
}

/// Safe 3-choice exit behavior when closing `unslop-lcu`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExitAction {
    /// Restore original Riot Chromium UX via `POST /riotclient/launch-ux` and exit.
    RestoreUxAndExit,
    /// Quit `LeagueClient.exe` completely via `POST /process-control/v1/process/quit`.
    /// Blocked when `GameflowPhase::is_quit_locked()` is `true`.
    QuitLeagueCompletely,
    /// Exit only this UI, leaving headless `LeagueClient.exe` running in background.
    LeaveHeadlessAndExit,
}

// ---------------------------------------------------------------------------
// Lobby, Queues, Friends & ReadyCheck
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum QueueId {
    #[default]
    SoloDuo,
    Flex,
    Aram,
    Quickplay,
    Custom,
    Other(i32),
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct QueueDto {
    pub id: i32,
    pub map_id: i32,
    pub name: String,
    pub game_mode: String,
    pub queue_availability: String,
    pub is_enabled: Option<bool>,
    pub show_quick_play_slot_selection: bool,
    pub game_select_category: String,
    pub is_custom: bool,
    pub is_visible: Option<bool>,
    pub show_position_selector: Option<bool>,
}

impl QueueDto {
    pub fn available(&self) -> bool {
        self.is_enabled != Some(false) && self.queue_availability.eq_ignore_ascii_case("Available")
    }

    pub fn label(&self) -> String {
        let map = match self.map_id {
            11 => "Sihirdar Vadisi".to_owned(),
            12 => "Sonsuz Uçurum".to_owned(),
            21 => "Nexus Blitz".to_owned(),
            22 => "TFT".to_owned(),
            453 => "Classic Rift".to_owned(),
            30 => "Arena".to_owned(),
            id => format!("Harita {id}"),
        };
        let name = if self.name.trim().is_empty() {
            &self.game_mode
        } else {
            &self.name
        };
        let bots = if self.game_select_category == "kVersusAI" {
            "Bot · "
        } else {
            ""
        };
        format!("{map} · {bots}{name} (#{})", self.id)
    }
}

impl QueueId {
    pub const ALL: [QueueId; 4] = [
        QueueId::SoloDuo,
        QueueId::Flex,
        QueueId::Aram,
        QueueId::Quickplay,
    ];

    pub fn as_i32(self) -> i32 {
        match self {
            Self::SoloDuo => 420,
            Self::Flex => 440,
            Self::Aram => 450,
            Self::Quickplay => 490,
            Self::Custom => 0,
            Self::Other(id) => id,
        }
    }

    pub fn from_i32(id: i32) -> Self {
        match id {
            420 => QueueId::SoloDuo,
            440 => QueueId::Flex,
            450 => QueueId::Aram,
            490 => QueueId::Quickplay,
            0 => QueueId::Custom,
            _ => QueueId::Other(id),
        }
    }

    pub fn label_tr(self) -> &'static str {
        match self {
            QueueId::SoloDuo => "Dereceli Tek/Çift",
            QueueId::Flex => "Dereceli Esnek",
            QueueId::Aram => "ARAM",
            QueueId::Quickplay => "Hızlı Oyun",
            QueueId::Custom => "Özel",
            QueueId::Other(_) => "Diğer",
        }
    }

    pub fn uses_position_prefs(self) -> bool {
        matches!(self, QueueId::SoloDuo | QueueId::Flex | QueueId::Quickplay)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PositionPref {
    Top,
    Jungle,
    Middle,
    Bottom,
    Utility,
    #[default]
    Fill,
    Unselected,
}

impl PositionPref {
    pub const SELECTABLE: [PositionPref; 6] = [
        PositionPref::Top,
        PositionPref::Jungle,
        PositionPref::Middle,
        PositionPref::Bottom,
        PositionPref::Utility,
        PositionPref::Fill,
    ];

    pub fn label_tr(self) -> &'static str {
        match self {
            PositionPref::Top => "Üst",
            PositionPref::Jungle => "Orman",
            PositionPref::Middle => "Orta",
            PositionPref::Bottom => "Alt",
            PositionPref::Utility => "Destek",
            PositionPref::Fill => "Doldur",
            PositionPref::Unselected => "Seçilmedi",
        }
    }

    pub fn short_label(self) -> &'static str {
        match self {
            PositionPref::Top => "TOP",
            PositionPref::Jungle => "JGL",
            PositionPref::Middle => "MID",
            PositionPref::Bottom => "ADC",
            PositionPref::Utility => "SUP",
            PositionPref::Fill => "FILL",
            PositionPref::Unselected => "-",
        }
    }

    pub fn from_lcu_str(s: &str) -> Self {
        match s.to_ascii_uppercase().as_str() {
            "TOP" => PositionPref::Top,
            "JUNGLE" => PositionPref::Jungle,
            "MIDDLE" | "MID" => PositionPref::Middle,
            "BOTTOM" | "BOT" | "ADC" => PositionPref::Bottom,
            "UTILITY" | "SUPPORT" | "SUP" => PositionPref::Utility,
            "FILL" => PositionPref::Fill,
            _ => PositionPref::Unselected,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LobbyGameConfigDto {
    pub queue_id: i32,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LobbyMemberDto {
    pub summoner_id: u64,
    pub summoner_name: String,
    pub is_leader: bool,
    pub ready: bool,
    pub first_position_preference: String,
    pub second_position_preference: String,
    pub allowed_invite_others: bool,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct LobbyDto {
    pub party_id: String,
    pub game_config: LobbyGameConfigDto,
    pub members: Vec<LobbyMemberDto>,
    pub local_member: Option<LobbyMemberDto>,
    pub can_start_activity: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct InvitationRequestDto {
    pub to_summoner_id: u64,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SearchStateDto {
    pub search_state: String,
    pub time_in_queue: f64,
    #[serde(alias = "estimatedTimeInQueue")]
    pub estimated_queue_time: f64,
    pub is_currently_in_queue: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FriendDto {
    pub summoner_id: u64,
    pub summoner_name: String,
    pub game_name: String,
    pub game_tag: String,
    pub pid: String,
    pub availability: String,
    pub status_message: String,
}

impl<'de> Deserialize<'de> for FriendDto {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let row = Value::deserialize(deserializer)?;
        if !row.is_object() {
            return Err(serde::de::Error::custom("expected a friend object"));
        }
        let text = |key: &str| row[key].as_str().unwrap_or_default().trim().to_owned();
        let id = &row["summonerId"];
        let mut summoner_name = text("summonerName");
        if summoner_name.is_empty() {
            summoner_name = text("name");
        }
        Ok(Self {
            summoner_id: id.as_u64().or_else(|| id.as_str()?.parse().ok()).unwrap_or(0),
            summoner_name,
            game_name: text("gameName"),
            game_tag: text("gameTag"),
            pid: text("pid"),
            availability: text("availability"),
            status_message: text("statusMessage"),
        })
    }
}

impl FriendDto {
    pub fn display_name(&self) -> String {
        if !self.game_name.is_empty() {
            if !self.game_tag.is_empty() {
                format!("{}#{}", self.game_name, self.game_tag)
            } else {
                self.game_name.clone()
            }
        } else if !self.summoner_name.is_empty() {
            self.summoner_name.clone()
        } else {
            "İsimsiz arkadaş".to_owned()
        }
    }

    pub fn is_online(&self) -> bool {
        !self.availability.eq_ignore_ascii_case("offline") && !self.availability.is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ReadyCheckDto {
    pub state: String,
    pub player_response: String,
    pub timer: f64,
    pub decliner_ids: Vec<u64>,
}

impl ReadyCheckDto {
    pub fn pending(&self) -> bool {
        self.state.eq_ignore_ascii_case("InProgress")
            && self.player_response.eq_ignore_ascii_case("None")
    }
}

// ---------------------------------------------------------------------------
// Champ Select & Chat
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChampSelectActionDto {
    pub id: i64,
    pub actor_cell_id: i64,
    pub champion_id: i32,
    pub completed: bool,
    pub is_ally_action: bool,
    pub is_in_progress: bool,
    #[serde(rename = "type")]
    pub action_type: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChampSelectPlayerDto {
    pub cell_id: i64,
    pub champion_id: i32,
    pub champion_pick_intent: i32,
    pub assigned_position: String,
    pub summoner_id: u64,
    pub spell1_id: i32,
    pub spell2_id: i32,
    pub selected_skin_id: i32,
    pub display_name: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChampSelectTimerDto {
    pub phase: String,
    pub adjusted_time_left_in_phase: i64,
    pub total_time_in_phase: i64,
    pub is_infinite: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChampSelectChatDetailsDto {
    pub multi_user_chat_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BenchChampionDto {
    pub champion_id: i32,
    pub is_priority: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TradeContractDto {
    pub id: i64,
    pub cell_id: i64,
    pub state: String,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChampSelectSessionDto {
    pub queue_id: i32,
    pub allow_subset_champion_picks: bool,
    pub game_id: u64,
    pub actions: Vec<Vec<ChampSelectActionDto>>,
    pub my_team: Vec<ChampSelectPlayerDto>,
    pub their_team: Vec<ChampSelectPlayerDto>,
    pub timer: ChampSelectTimerDto,
    pub chat_details: ChampSelectChatDetailsDto,
    pub bench_enabled: bool,
    pub bench_champions: Vec<BenchChampionDto>,
    #[serde(rename = "championSwaps", alias = "trades")]
    pub trades: Vec<TradeContractDto>,
    pub local_player_cell_id: i64,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct ChampionSummary {
    pub id: i32,
    pub name: String,
    pub alias: String,
}

impl ChampSelectSessionDto {
    pub fn is_aram_session(&self) -> bool {
        self.allow_subset_champion_picks || self.bench_enabled || matches!(self.queue_id, 450 | 2400)
    }

    pub fn card_pick(&self) -> Option<(u64, i64)> {
        if !(self.allow_subset_champion_picks || matches!(self.queue_id, 450 | 2400))
            || self.local_player()?.champion_id > 0 {
            return None;
        }
        let action = self.local_active_action()?;
        action.action_type.eq_ignore_ascii_case("pick").then_some((self.game_id, action.id))
    }

    pub fn can_swap_bench(&self, id: i32) -> bool {
        self.bench_enabled
            && id > 0
            && !self.timer.phase.eq_ignore_ascii_case("GAME_STARTING")
            && self.local_player().is_some_and(|p| p.champion_id != id)
            && self.bench_champions.iter().any(|b| b.champion_id == id)
    }

    pub fn available_trade(&self, id: i64) -> bool {
        !self.timer.phase.eq_ignore_ascii_case("GAME_STARTING")
            && self.trades.iter().any(|t| {
                t.id == id
                    && t.cell_id != self.local_player_cell_id
                    && t.state.eq_ignore_ascii_case("AVAILABLE")
                    && self
                        .my_team
                        .iter()
                        .any(|p| p.cell_id == t.cell_id && p.champion_id > 0)
            })
    }

    /// Returns the currently active local action (ban or pick) if any.
    pub fn local_active_action(&self) -> Option<&ChampSelectActionDto> {
        self.actions.iter().flatten().find(|a| {
            a.actor_cell_id == self.local_player_cell_id && a.is_in_progress && !a.completed
        })
    }

    /// Returns the local player's slot in `my_team`.
    pub fn local_player(&self) -> Option<&ChampSelectPlayerDto> {
        self.my_team
            .iter()
            .find(|p| p.cell_id == self.local_player_cell_id)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MySelectionUpdateDto {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spell1_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spell2_id: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub selected_skin_id: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChatMessageDto {
    pub id: String,
    pub body: String,
    pub from_summoner_name: String,
    pub timestamp: String,
    #[serde(rename = "type")]
    pub msg_type: String,
}

// ---------------------------------------------------------------------------
// Runes / Perks
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct PerkPageDto {
    pub id: i64,
    pub name: String,
    pub primary_style_id: i32,
    pub sub_style_id: i32,
    pub selected_perk_ids: Vec<i32>,
    pub is_editable: bool,
    pub is_deletable: bool,
    pub is_active: bool,
    pub is_temporary: bool,
    pub current: bool,
}

/// Local TOML-serializable rune template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuneTemplate {
    pub name: String,
    pub champion_id: Option<i32>,
    #[serde(default)]
    pub is_default_for_champ: bool,
    pub primary_style_id: i32,
    pub sub_style_id: i32,
    /// Order: [keystone, p1, p2, p3, s1, s2, shard1, shard2, shard3].
    pub selected_perk_ids: [i32; 9],
    pub preferred_spells: Option<(i32, i32)>,
}

impl Default for RuneTemplate {
    fn default() -> Self {
        Self {
            name: "Varsayılan İsabet".to_string(),
            champion_id: None,
            is_default_for_champ: false,
            primary_style_id: 8000, // Precision
            sub_style_id: 8400,     // Resolve
            selected_perk_ids: [8010, 9111, 9104, 8299, 8444, 8451, 5005, 5008, 5001],
            preferred_spells: Some((4, 14)),
        }
    }
}

// ---------------------------------------------------------------------------
// Post-Game Honor & Scoreboard
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EligibleHonorPlayerDto {
    pub summoner_id: u64,
    pub puuid: String,
    pub summoner_name: String,
    pub champion_name: String,
    pub champion_id: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HonorBallotDto {
    pub game_id: u64,
    pub eligible_players: Vec<EligibleHonorPlayerDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HonorSubmitDto {
    pub game_id: u64,
    pub honor_category: String,
    pub summoner_id: u64,
    pub puuid: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EogPlayerStatsDto {
    pub summoner_id: u64,
    pub summoner_name: String,
    pub champion_id: i32,
    pub champion_name: String,
    pub team_id: i32,
    pub kills: i32,
    pub deaths: i32,
    pub assists: i32,
    pub total_damage_to_champions: i32,
    pub gold_earned: i32,
    pub minions_killed: i32,
    pub win: bool,
}

impl<'de> Deserialize<'de> for EogPlayerStatsDto {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let row = Value::deserialize(deserializer)?;
        let stats = row.get("stats").and_then(Value::as_object);
        let i32_at = |top: &str, nested: &str| -> i32 {
            row.get(top)
                .and_then(Value::as_i64)
                .or_else(|| stats.and_then(|s| s.get(nested)).and_then(Value::as_i64))
                .unwrap_or(0) as i32
        };
        let summoner_name = row
            .get("summonerName")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let game_name = row
                    .get("riotIdGameName")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim();
                let tag = row
                    .get("riotIdTagLine")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim();
                if !game_name.is_empty() && !tag.is_empty() {
                    format!("{game_name}#{tag}")
                } else {
                    game_name.to_owned()
                }
            });
        let minions_killed = row
            .get("minionsKilled")
            .and_then(Value::as_i64)
            .map(|v| v as i32)
            .unwrap_or_else(|| {
                let lane = stats
                    .and_then(|s| s.get("MINIONS_KILLED"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0) as i32;
                let neutral = stats
                    .and_then(|s| s.get("NEUTRAL_MINIONS_KILLED"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0) as i32;
                lane + neutral
            });
        let win = row
            .get("win")
            .and_then(Value::as_bool)
            .unwrap_or_else(|| {
                stats
                    .and_then(|s| s.get("WIN"))
                    .and_then(Value::as_i64)
                    .is_some_and(|v| v == 1)
            });
        Ok(Self {
            summoner_id: row
                .get("summonerId")
                .and_then(Value::as_u64)
                .unwrap_or(0),
            summoner_name,
            champion_id: row.get("championId").and_then(Value::as_i64).unwrap_or(0) as i32,
            champion_name: row
                .get("championName")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            team_id: row.get("teamId").and_then(Value::as_i64).unwrap_or(0) as i32,
            kills: i32_at("kills", "CHAMPIONS_KILLED"),
            deaths: i32_at("deaths", "NUM_DEATHS"),
            assists: i32_at("assists", "ASSISTS"),
            total_damage_to_champions: i32_at(
                "totalDamageToChampions",
                "TOTAL_DAMAGE_DEALT_TO_CHAMPIONS",
            ),
            gold_earned: i32_at("goldEarned", "GOLD_EARNED"),
            minions_killed,
            win,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EogTeamDto {
    pub team_id: i32,
    pub is_winning_team: bool,
    pub players: Vec<EogPlayerStatsDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EndOfGameStatsDto {
    pub game_id: u64,
    pub game_length: i64,
    pub game_mode: String,
    pub queue_type: String,
    pub teams: Vec<EogTeamDto>,
}

// ---------------------------------------------------------------------------
// Standalone `unslop-service` Snapshot + Revision Protocol
// ---------------------------------------------------------------------------

/// Authoritative full state returned by `GET /unslop-service/v1/snapshot`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ServiceSnapshotState {
    pub phase: GameflowPhase,
    pub lobby: Option<LobbyDto>,
    pub search_state: Option<SearchStateDto>,
    pub ready_check: Option<ReadyCheckDto>,
    pub champ_select: Option<ChampSelectSessionDto>,
    pub aram_cards: Option<(u64, i64, Vec<i32>)>,
    pub queues: Vec<QueueDto>,
    pub friends: Vec<FriendDto>,
    pub perk_pages: Vec<PerkPageDto>,
    pub honor_ballot: Option<HonorBallotDto>,
    pub end_of_game: Option<EndOfGameStatsDto>,
}

/// Envelope returned by `GET /unslop-service/v1/snapshot`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ServiceSnapshotEnvelope {
    pub instance_id: String,
    pub revision: u64,
    pub state: ServiceSnapshotState,
}

// ---------------------------------------------------------------------------
// Worker Channel Contracts (`unslop-ui` <-> `unslop-lcu`)
// ---------------------------------------------------------------------------

/// Commands sent asynchronously from UI thread to the LCU REST worker thread.
#[derive(Debug, Clone)]
pub enum LcuCommand {
    /// Override lockfile path and trigger immediate reconnect.
    SetLockfilePath(Option<std::path::PathBuf>),
    /// Refresh core session snapshots (`login`, `patcher`, `gameflow`, `lobby`, `friends`, `pages`).
    RefreshAll,
    RefreshQueues,
    RefreshFriends,
    RefreshUx,
    RefreshSearch,
    RefreshChampions,
    RefreshCards(u64, i64),
    PickCard { game_id: u64, action_id: i64, champion_id: i32 },
    AutoCloseUx,
    /// Wake the REST worker to recompute a deadline after a WAMP timer change.
    UxDeadlineChanged,
    /// Toggle automatic `kill-ux` after login succeeds and patcher is idle.
    SetAutoKillUx(bool),
    /// Toggle automatic `ReadyCheck` accept.
    SetAutoAccept(bool),
    /// Manually request `POST /riotclient/kill-ux` (still checks login/patcher safety).
    KillUx,
    /// Manually request `POST /riotclient/launch-ux`.
    LaunchUx,
    /// Create a lobby for the given queue.
    CreateLobby(QueueId),
    /// Leave the current lobby (`DELETE /lol-lobby/v2/lobby`).
    LeaveLobby,
    /// Update primary/secondary position preferences in lobby.
    SetPositionPreferences {
        first: PositionPref,
        second: PositionPref,
    },
    /// Invite a friend to the current lobby.
    InviteFriend(u64),
    /// Start matchmaking search.
    StartSearch,
    /// Cancel matchmaking search.
    CancelSearch,
    /// Accept ready check.
    AcceptReadyCheck,
    /// Decline ready check.
    DeclineReadyCheck,
    /// Hover or complete a Champ Select action (`ban` or `pick`).
    ChampSelectAction {
        action_id: i64,
        champion_id: i32,
        completed: bool,
    },
    /// Update local spells and/or selected skin in Champ Select.
    UpdateMySelection(MySelectionUpdateDto),
    /// Swap with an ARAM bench champion.
    BenchSwap(i32),
    /// Request a champion trade.
    RequestTrade(i64),
    /// Send a chat message to the active Champ Select conversation.
    SendChatMessage {
        conversation_id: String,
        body: String,
    },
    /// Sync the given rune template into the single editable `[Unslop]` LCU page.
    PushRuneTemplate(RuneTemplate),
    /// Submit honor for a teammate.
    SubmitHonor(HonorSubmitDto),
    /// Skip honor screen (client-side transition hint).
    SkipHonor,
    /// Return to lobby after EndOfGame (`POST /lol-lobby/v2/play-again`).
    PlayAgain,
    /// Execute one of the 3 safe exit options.
    ExecuteExit(ExitAction),
    /// Dev helper for `mock-lcu`: calls `POST /__mock/advance`.
    MockAdvancePhase,
    /// Cleanly stop worker threads.
    Shutdown,
}

/// Events pushed from LCU worker threads back to the UI thread.
#[derive(Debug, Clone)]
pub enum LcuEvent {
    Disconnected(String),
    Connected(LockfileInfo),
    ServiceSnapshot(ServiceSnapshotEnvelope),
    LoginSession(LoginSessionDto),
    PatcherStatus(PatcherStatusDto),
    UxState(UxState),
    Queues(Vec<QueueDto>),
    Champions(Vec<ChampionSummary>),
    AramCards(u64, i64, Vec<i32>),
    GameflowPhase(GameflowPhase),
    Lobby(Option<LobbyDto>),
    SearchState(Option<SearchStateDto>),
    Friends(Vec<FriendDto>),
    FriendsUnavailable,
    ReadyCheck(Option<ReadyCheckDto>),
    ChampSelect(Option<ChampSelectSessionDto>),
    ChatMessage(ChatMessageDto),
    ChatHistory(Vec<ChatMessageDto>),
    PerkPages(Vec<PerkPageDto>),
    HonorBallot(Option<HonorBallotDto>),
    EndOfGame(Option<EndOfGameStatsDto>),
    Toast { is_error: bool, message: String },
    ExitCompleted(ExitAction),
}

// ---------------------------------------------------------------------------
// Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friend_presence_survives_optional_fields_and_mixed_ids() {
        let rows: Vec<FriendDto> = serde_json::from_value(serde_json::json!([
            {"summonerId":"123","gameName":"A","gameTag":"TR","availability":"dnd","statusMessage":null},
            {"summonerId":null,"summonerName":null,"name":"B","availability":"mobile"},
            {"summonerId":-1,"availability":"OFFLINE"}
        ])).unwrap();
        assert_eq!(rows.iter().filter(|row| row.is_online()).count(), 2);
        assert_eq!(rows[0].display_name(), "A#TR");
        assert_eq!(rows[0].summoner_id, 123);
        assert_eq!(rows[1].display_name(), "B");
        assert_eq!(rows[1].summoner_id, 0);
        assert_eq!(rows[2].summoner_id, 0);
    }

    #[test]
    fn eog_player_stats_parses_live_nested_and_flat_shapes() {
        let live: EogPlayerStatsDto = serde_json::from_value(serde_json::json!({
            "summonerId": 77,
            "riotIdGameName": "Tester",
            "riotIdTagLine": "EUW",
            "championId": 145,
            "championName": "Kai'Sa",
            "teamId": 100,
            "stats": {
                "CHAMPIONS_KILLED": 12,
                "NUM_DEATHS": 3,
                "ASSISTS": 9,
                "TOTAL_DAMAGE_DEALT_TO_CHAMPIONS": 28450,
                "GOLD_EARNED": 14200,
                "MINIONS_KILLED": 150,
                "NEUTRAL_MINIONS_KILLED": 22,
                "WIN": 1
            }
        }))
        .expect("live EOG shape");
        assert_eq!(live.summoner_name, "Tester#EUW");
        assert_eq!(live.kills, 12);
        assert_eq!(live.deaths, 3);
        assert_eq!(live.assists, 9);
        assert_eq!(live.total_damage_to_champions, 28450);
        assert_eq!(live.gold_earned, 14200);
        assert_eq!(live.minions_killed, 172);
        assert!(live.win);

        let flat: EogPlayerStatsDto = serde_json::from_value(serde_json::json!({
            "summonerId": 1,
            "summonerName": "MockPlayer",
            "championId": 103,
            "championName": "Ahri",
            "teamId": 200,
            "kills": 5,
            "deaths": 4,
            "assists": 11,
            "totalDamageToChampions": 19000,
            "goldEarned": 11000,
            "minionsKilled": 60,
            "win": false
        }))
        .expect("flat mock EOG shape");
        assert_eq!(flat.summoner_name, "MockPlayer");
        assert_eq!(flat.kills, 5);
        assert_eq!(flat.minions_killed, 60);
        assert!(!flat.win);
    }

    #[test]
    fn service_wamp_event_preserves_instance_and_revision() {
        let data = serde_json::json!("ReadyCheck");
        let frame = encode_service_wamp_event(
            "/lol-gameflow/v1/gameflow-phase",
            WampEventType::Update,
            &data,
            "inst-abc",
            42,
        );
        let parsed = parse_wamp_event(&frame).expect("valid frame").expect("event");
        assert_eq!(parsed.instance_id.as_deref(), Some("inst-abc"));
        assert_eq!(parsed.revision, Some(42));
        assert_eq!(parsed.data, data);

        // Legacy frames without instance/revision continue to parse as None.
        let legacy = encode_wamp_event("/lol-gameflow/v1/gameflow-phase", WampEventType::Update, &data);
        let parsed_legacy = parse_wamp_event(&legacy).expect("valid").expect("event");
        assert_eq!(parsed_legacy.instance_id, None);
        assert_eq!(parsed_legacy.revision, None);
    }

    #[test]
    fn parse_valid_lockfile() {
        let raw = "LeagueClient:12345:54321:abc_TOKEN-99:https\n";
        let info = LockfileInfo::parse(raw).expect("valid lockfile");
        assert_eq!(info.process_name, "LeagueClient");
        assert_eq!(info.pid, 12345);
        assert_eq!(info.port, 54321);
        assert_eq!(info.token, "abc_TOKEN-99");
        assert_eq!(info.protocol, "https");
        assert_eq!(info.base_https_url(), "https://127.0.0.1:54321");
        assert_eq!(info.base_wss_url(), "wss://127.0.0.1:54321/");
        assert!(info.basic_auth_header().starts_with("Basic "));
        assert_eq!(info.to_lockfile_string(), raw.trim());
    }

    #[test]
    fn reject_invalid_lockfile() {
        assert!(LockfileInfo::parse("bad:format").is_err());
        assert!(LockfileInfo::parse("LeagueClient:abc:1234:tok:https").is_err());
        assert!(LockfileInfo::parse("LeagueClient:1:99999:tok:https").is_err());
        assert!(LockfileInfo::parse("LeagueClient:1:1234::https").is_err());
    }

    #[test]
    fn wamp_roundtrip() {
        assert_eq!(wamp_subscribe_frame(), r#"[5,"OnJsonApiEvent"]"#);
        let data = serde_json::json!("ChampSelect");
        let frame = encode_wamp_event("/lol-gameflow/v1/gameflow-phase", WampEventType::Update, &data);
        let parsed = parse_wamp_event(&frame).expect("valid frame").expect("event");
        assert_eq!(parsed.uri, "/lol-gameflow/v1/gameflow-phase");
        assert_eq!(parsed.event_type, WampEventType::Update);
        assert_eq!(parsed.data, data);
    }

    #[test]
    fn quit_lock_rules() {
        assert!(!GameflowPhase::None.is_quit_locked());
        assert!(!GameflowPhase::Lobby.is_quit_locked());
        assert!(!GameflowPhase::ChampSelect.is_quit_locked());
        assert!(GameflowPhase::GameStart.is_quit_locked());
        assert!(GameflowPhase::InProgress.is_quit_locked());
        assert!(GameflowPhase::Reconnect.is_quit_locked());
        assert!(!GameflowPhase::EndOfGame.is_quit_locked());
    }
}
