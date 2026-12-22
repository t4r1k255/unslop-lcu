//! Pluggable `Backend` trait and `MockBackend` supporting Normal ARAM (`450`)
//! and ARAM Mayhem (`2400`) scenarios.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;
use unslop_proto::{
    BenchChampionDto, ChampSelectActionDto, ChampSelectChatDetailsDto, ChampSelectPlayerDto,
    ChampSelectSessionDto, ChampSelectTimerDto, EndOfGameStatsDto, EogPlayerStatsDto, EogTeamDto,
    FriendDto, GameflowPhase, HonorBallotDto, EligibleHonorPlayerDto, LobbyDto, LobbyGameConfigDto,
    LobbyMemberDto, PerkPageDto, QueueDto, ReadyCheckDto, SearchStateDto, ServiceSnapshotState,
    WampEventType,
};

use crate::persistence::{self, PersistedServiceState};

#[derive(Debug, Error)]
pub enum BackendError {
    #[error("bad request: {0}")]
    BadRequest(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("conflict: {0}")]
    Conflict(String),
}

/// Event produced by a backend mutation, to be tagged with `(instance_id, revision)`
/// and broadcast over WAMP.
#[derive(Debug, Clone)]
pub struct BackendEvent {
    pub uri: String,
    pub event_type: WampEventType,
    pub data: Value,
}

impl BackendEvent {
    pub fn update<T: Serialize>(uri: &str, data: &T) -> Self {
        Self {
            uri: uri.to_string(),
            event_type: WampEventType::Update,
            data: serde_json::to_value(data).unwrap_or(Value::Null),
        }
    }

    pub fn delete(uri: &str) -> Self {
        Self {
            uri: uri.to_string(),
            event_type: WampEventType::Delete,
            data: Value::Null,
        }
    }
}

/// Queue scenario fixtures supported by `MockBackend`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum QueueScenario {
    /// Normal ARAM (queue `450`): assigned champion + bench swaps.
    #[default]
    Aram,
    /// ARAM Mayhem (queue `2400`): 2–3 offered cards, user picks one.
    Mayhem,
}

impl QueueScenario {
    pub fn queue_id(self) -> i32 {
        match self {
            QueueScenario::Aram => 450,
            QueueScenario::Mayhem => 2400,
        }
    }

    pub fn from_queue_id(id: i32) -> Self {
        match id {
            2400 => QueueScenario::Mayhem,
            _ => QueueScenario::Aram,
        }
    }

    pub fn from_cli(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "aram" | "450" => Some(QueueScenario::Aram),
            "mayhem" | "2400" => Some(QueueScenario::Mayhem),
            _ => None,
        }
    }
}

/// Abstract service backend. `MockBackend` is implemented now; a `LiveBackend`
/// can plug in later only once an authorized integration exists.
pub trait Backend: Send + Sync {
    fn snapshot_state(&self) -> ServiceSnapshotState;
    fn create_lobby(&mut self, queue_id: i32) -> Result<(LobbyDto, Vec<BackendEvent>), BackendError>;
    fn leave_lobby(&mut self) -> Result<Vec<BackendEvent>, BackendError>;
    fn start_search(&mut self) -> Result<Vec<BackendEvent>, BackendError>;
    fn cancel_search(&mut self) -> Result<Vec<BackendEvent>, BackendError>;
    fn accept_ready_check(&mut self) -> Result<Vec<BackendEvent>, BackendError>;
    fn decline_ready_check(&mut self) -> Result<Vec<BackendEvent>, BackendError>;
    fn pick_card(&mut self, champion_id: i32) -> Result<Vec<BackendEvent>, BackendError>;
    fn bench_swap(&mut self, champion_id: i32) -> Result<Vec<BackendEvent>, BackendError>;
    fn reconnect(&mut self) -> Vec<BackendEvent>;
    fn advance_phase(&mut self) -> (GameflowPhase, Vec<BackendEvent>);
    fn set_phase(&mut self, phase: GameflowPhase) -> Vec<BackendEvent>;
    fn perk_pages(&self) -> Vec<PerkPageDto>;
    fn upsert_perk_page(&mut self, page: PerkPageDto) -> (PerkPageDto, Vec<BackendEvent>);
}

/// Local deterministic mock backend implementing both Normal ARAM (`450`) and
/// ARAM Mayhem (`2400`) with optional atomic state persistence.
pub struct MockBackend {
    state_path: Option<PathBuf>,
    scenario: QueueScenario,
    phase: GameflowPhase,
    lobby: Option<LobbyDto>,
    in_search: bool,
    ready_check: Option<ReadyCheckDto>,
    champ_select: Option<ChampSelectSessionDto>,
    offered_cards: Option<(u64, i64, Vec<i32>)>,
    selected_card: Option<i32>,
    perk_pages: Vec<PerkPageDto>,
    honor_ballot: Option<HonorBallotDto>,
    end_of_game: Option<EndOfGameStatsDto>,
    queues: Vec<QueueDto>,
    friends: Vec<FriendDto>,
    game_id: u64,
}

impl MockBackend {
    pub fn new(scenario: QueueScenario, state_path: Option<PathBuf>) -> Self {
        let mut backend = Self {
            state_path,
            scenario,
            phase: GameflowPhase::None,
            lobby: None,
            in_search: false,
            ready_check: None,
            champ_select: None,
            offered_cards: None,
            selected_card: None,
            perk_pages: default_perk_pages(),
            honor_ballot: None,
            end_of_game: None,
            queues: default_queues(),
            friends: default_friends(),
            game_id: 900_001,
        };

        if let Some(ref path) = backend.state_path.clone() {
            if let Some(saved) = persistence::load_if_exists(path) {
                backend.restore_from_persisted(saved);
            }
        }
        backend
    }

    fn restore_from_persisted(&mut self, saved: PersistedServiceState) {
        self.scenario = saved.scenario;
        self.phase = saved.phase;
        self.lobby = saved.lobby;
        self.in_search = saved.in_search;
        self.champ_select = saved.champ_select;
        self.offered_cards = saved.offered_cards;
        self.selected_card = saved.selected_card;
        if !saved.perk_pages.is_empty() {
            self.perk_pages = saved.perk_pages;
        }
        self.honor_ballot = saved.honor_ballot;
        self.end_of_game = saved.end_of_game;
        if self.phase == GameflowPhase::ReadyCheck {
            self.ready_check = Some(ReadyCheckDto {
                state: "InProgress".to_string(),
                player_response: if saved.ready_check_accepted {
                    "Accepted".to_string()
                } else {
                    "None".to_string()
                },
                timer: 12.0,
                decliner_ids: Vec::new(),
            });
        }
    }

    fn persist(&self) {
        let Some(ref path) = self.state_path else {
            return;
        };
        let persisted = PersistedServiceState {
            scenario: self.scenario,
            phase: self.phase,
            lobby: self.lobby.clone(),
            in_search: self.in_search,
            ready_check_accepted: self
                .ready_check
                .as_ref()
                .is_some_and(|rc| rc.player_response.eq_ignore_ascii_case("Accepted")),
            champ_select: self.champ_select.clone(),
            offered_cards: self.offered_cards.clone(),
            selected_card: self.selected_card,
            perk_pages: self.perk_pages.clone(),
            honor_ballot: self.honor_ballot.clone(),
            end_of_game: self.end_of_game.clone(),
        };
        if let Err(err) = persistence::save_atomic(path, &persisted) {
            log::warn!("unslop-service: failed to persist state to {}: {err}", path.display());
        }
    }

    fn build_champ_select_fixture(&mut self) {
        let (assigned_champ, bench, cards) = match self.scenario {
            QueueScenario::Aram => (
                22, // Ashe
                vec![
                    BenchChampionDto { champion_id: 145, is_priority: false }, // Kai'Sa
                    BenchChampionDto { champion_id: 103, is_priority: false }, // Ahri
                    BenchChampionDto { champion_id: 412, is_priority: false }, // Thresh
                ],
                None,
            ),
            QueueScenario::Mayhem => (
                0, // Unassigned until user picks one of the offered cards
                Vec::new(),
                Some((self.game_id, 1, vec![145, 103, 222])), // Kai'Sa, Ahri, Jinx
            ),
        };

        let is_mayhem = self.scenario == QueueScenario::Mayhem;
        let action = ChampSelectActionDto {
            id: 1,
            actor_cell_id: 0,
            champion_id: assigned_champ,
            completed: !is_mayhem,
            is_ally_action: true,
            is_in_progress: is_mayhem,
            action_type: "pick".to_string(),
        };

        self.champ_select = Some(ChampSelectSessionDto {
            game_id: self.game_id,
            queue_id: self.scenario.queue_id(),
            allow_subset_champion_picks: is_mayhem,
            actions: vec![vec![action]],
            my_team: vec![
                ChampSelectPlayerDto {
                    cell_id: 0,
                    champion_id: assigned_champ,
                    champion_pick_intent: 0,
                    assigned_position: String::new(),
                    summoner_id: 1,
                    spell1_id: 4,
                    spell2_id: 32,
                    selected_skin_id: if assigned_champ > 0 { assigned_champ * 1000 } else { 0 },
                    display_name: "UnslopTester".to_string(),
                },
                ChampSelectPlayerDto {
                    cell_id: 1,
                    champion_id: 89,
                    summoner_id: 2,
                    display_name: "AllySupport".to_string(),
                    ..Default::default()
                },
            ],
            their_team: vec![ChampSelectPlayerDto {
                cell_id: 5,
                champion_id: 157,
                summoner_id: 6,
                display_name: "RivalMid".to_string(),
                ..Default::default()
            }],
            timer: ChampSelectTimerDto {
                phase: if is_mayhem { "BAN_PICK" } else { "FINALIZATION" }.to_string(),
                adjusted_time_left_in_phase: 30_000,
                total_time_in_phase: 30_000,
                is_infinite: false,
            },
            chat_details: ChampSelectChatDetailsDto {
                multi_user_chat_id: format!("aram-{}", self.game_id),
            },
            bench_enabled: !is_mayhem,
            bench_champions: bench,
            trades: Vec::new(),
            local_player_cell_id: 0,
        });
        self.offered_cards = cards;
        self.selected_card = None;
    }

    fn apply_phase_internal(&mut self, phase: GameflowPhase) -> Vec<BackendEvent> {
        let mut events = Vec::new();
        self.phase = phase;
        events.push(BackendEvent::update("/lol-gameflow/v1/gameflow-phase", &phase));

        match phase {
            GameflowPhase::None => {
                self.in_search = false;
                self.ready_check = None;
                self.champ_select = None;
                self.offered_cards = None;
                self.lobby = None;
                events.push(BackendEvent::delete("/lol-lobby/v2/lobby"));
                events.push(BackendEvent::delete("/lol-matchmaking/v1/ready-check"));
                events.push(BackendEvent::delete("/lol-champ-select/v1/session"));
            }
            GameflowPhase::Lobby => {
                self.in_search = false;
                self.ready_check = None;
                self.champ_select = None;
                self.offered_cards = None;
                if self.lobby.is_none() {
                    self.lobby = Some(build_lobby(self.scenario.queue_id()));
                }
                if let Some(ref lobby) = self.lobby {
                    events.push(BackendEvent::update("/lol-lobby/v2/lobby", lobby));
                }
                events.push(BackendEvent::delete("/lol-lobby/v2/lobby/matchmaking/search-state"));
                events.push(BackendEvent::delete("/lol-matchmaking/v1/ready-check"));
                events.push(BackendEvent::delete("/lol-champ-select/v1/session"));
            }
            GameflowPhase::Matchmaking => {
                self.in_search = true;
                self.ready_check = None;
                let ss = SearchStateDto {
                    search_state: "Searching".to_string(),
                    time_in_queue: 1.0,
                    estimated_queue_time: 12.0,
                    is_currently_in_queue: true,
                };
                events.push(BackendEvent::update(
                    "/lol-lobby/v2/lobby/matchmaking/search-state",
                    &ss,
                ));
                events.push(BackendEvent::delete("/lol-matchmaking/v1/ready-check"));
            }
            GameflowPhase::ReadyCheck => {
                self.in_search = false;
                let rc = ReadyCheckDto {
                    state: "InProgress".to_string(),
                    player_response: "None".to_string(),
                    timer: 12.0,
                    decliner_ids: Vec::new(),
                };
                self.ready_check = Some(rc.clone());
                events.push(BackendEvent::update("/lol-matchmaking/v1/ready-check", &rc));
            }
            GameflowPhase::ChampSelect => {
                self.in_search = false;
                self.ready_check = None;
                events.push(BackendEvent::delete("/lol-matchmaking/v1/ready-check"));
                if self.champ_select.is_none() {
                    self.build_champ_select_fixture();
                }
                if let Some(ref cs) = self.champ_select {
                    events.push(BackendEvent::update("/lol-champ-select/v1/session", cs));
                }
            }
            GameflowPhase::GameStart | GameflowPhase::InProgress | GameflowPhase::Reconnect => {
                self.in_search = false;
                self.ready_check = None;
            }
            GameflowPhase::PreEndOfGame => {
                let ballot = HonorBallotDto {
                    game_id: self.game_id,
                    eligible_players: vec![EligibleHonorPlayerDto {
                        summoner_id: 2,
                        puuid: "ally-2".to_string(),
                        summoner_name: "AllySupport".to_string(),
                        champion_name: "Leona".to_string(),
                        champion_id: 89,
                    }],
                };
                self.honor_ballot = Some(ballot.clone());
                events.push(BackendEvent::update("/lol-honor-v2/v1/ballot", &ballot));
            }
            GameflowPhase::EndOfGame => {
                let eog = build_eog(self.game_id, self.scenario);
                self.end_of_game = Some(eog.clone());
                events.push(BackendEvent::update(
                    "/lol-end-of-game/v1/eog-stats-block",
                    &eog,
                ));
            }
            _ => {}
        }

        self.persist();
        events
    }
}

impl Backend for MockBackend {
    fn snapshot_state(&self) -> ServiceSnapshotState {
        let search_state = self.in_search.then(|| SearchStateDto {
            search_state: "Searching".to_string(),
            time_in_queue: 1.0,
            estimated_queue_time: 12.0,
            is_currently_in_queue: true,
        });
        ServiceSnapshotState {
            phase: self.phase,
            lobby: self.lobby.clone(),
            search_state,
            ready_check: self.ready_check.clone(),
            champ_select: self.champ_select.clone(),
            aram_cards: self.offered_cards.clone(),
            queues: self.queues.clone(),
            friends: self.friends.clone(),
            perk_pages: self.perk_pages.clone(),
            honor_ballot: self.honor_ballot.clone(),
            end_of_game: self.end_of_game.clone(),
        }
    }

    fn create_lobby(&mut self, queue_id: i32) -> Result<(LobbyDto, Vec<BackendEvent>), BackendError> {
        self.scenario = QueueScenario::from_queue_id(queue_id);
        let lobby = build_lobby(queue_id);
        self.lobby = Some(lobby.clone());
        self.in_search = false;
        self.ready_check = None;
        self.champ_select = None;
        self.offered_cards = None;
        self.phase = GameflowPhase::Lobby;
        let events = vec![
            BackendEvent::update("/lol-lobby/v2/lobby", &lobby),
            BackendEvent::update("/lol-gameflow/v1/gameflow-phase", &self.phase),
        ];
        self.persist();
        Ok((lobby, events))
    }

    fn leave_lobby(&mut self) -> Result<Vec<BackendEvent>, BackendError> {
        Ok(self.apply_phase_internal(GameflowPhase::None))
    }

    fn start_search(&mut self) -> Result<Vec<BackendEvent>, BackendError> {
        if self.lobby.is_none() {
            return Err(BackendError::NotFound("No active lobby".to_string()));
        }
        Ok(self.apply_phase_internal(GameflowPhase::Matchmaking))
    }

    fn cancel_search(&mut self) -> Result<Vec<BackendEvent>, BackendError> {
        if self.lobby.is_none() {
            return Err(BackendError::NotFound("No active lobby".to_string()));
        }
        Ok(self.apply_phase_internal(GameflowPhase::Lobby))
    }

    fn accept_ready_check(&mut self) -> Result<Vec<BackendEvent>, BackendError> {
        let Some(ref mut rc) = self.ready_check else {
            return Err(BackendError::NotFound("Not in ready check".to_string()));
        };
        rc.player_response = "Accepted".to_string();
        let rc_evt = BackendEvent::update("/lol-matchmaking/v1/ready-check", rc);
        let mut events = vec![rc_evt];
        self.champ_select = None;
        events.extend(self.apply_phase_internal(GameflowPhase::ChampSelect));
        Ok(events)
    }

    fn decline_ready_check(&mut self) -> Result<Vec<BackendEvent>, BackendError> {
        let Some(ref mut rc) = self.ready_check else {
            return Err(BackendError::NotFound("Not in ready check".to_string()));
        };
        rc.player_response = "Declined".to_string();
        let rc_evt = BackendEvent::update("/lol-matchmaking/v1/ready-check", rc);
        let mut events = vec![rc_evt];
        events.extend(self.apply_phase_internal(GameflowPhase::Lobby));
        Ok(events)
    }

    fn pick_card(&mut self, champion_id: i32) -> Result<Vec<BackendEvent>, BackendError> {
        let Some((_, _, ref cards)) = self.offered_cards else {
            return Err(BackendError::BadRequest(
                "No ARAM Mayhem cards are currently offered".to_string(),
            ));
        };
        if !cards.contains(&champion_id) {
            return Err(BackendError::BadRequest(format!(
                "Champion {champion_id} is not among the offered cards {cards:?}"
            )));
        }
        let Some(ref mut cs) = self.champ_select else {
            return Err(BackendError::NotFound("Not in champ select".to_string()));
        };
        if let Some(local) = cs.my_team.iter_mut().find(|p| p.cell_id == cs.local_player_cell_id) {
            local.champion_id = champion_id;
            local.selected_skin_id = champion_id * 1000;
        }
        if let Some(action) = cs
            .actions
            .iter_mut()
            .flatten()
            .find(|a| a.actor_cell_id == cs.local_player_cell_id)
        {
            action.champion_id = champion_id;
            action.completed = true;
            action.is_in_progress = false;
        }
        self.selected_card = Some(champion_id);
        let evt = BackendEvent::update("/lol-champ-select/v1/session", cs);
        self.persist();
        Ok(vec![evt])
    }

    fn bench_swap(&mut self, champion_id: i32) -> Result<Vec<BackendEvent>, BackendError> {
        let Some(ref mut cs) = self.champ_select else {
            return Err(BackendError::NotFound("Not in champ select".to_string()));
        };
        if !cs.bench_enabled {
            return Err(BackendError::BadRequest("Bench swap is not enabled".to_string()));
        }
        let Some(pos) = cs.bench_champions.iter().position(|b| b.champion_id == champion_id) else {
            return Err(BackendError::BadRequest(format!(
                "Champion {champion_id} is not on the ARAM bench"
            )));
        };
        let old_champ = cs
            .my_team
            .iter()
            .find(|p| p.cell_id == cs.local_player_cell_id)
            .map(|p| p.champion_id)
            .unwrap_or(0);
        cs.bench_champions.remove(pos);
        if old_champ > 0 {
            cs.bench_champions.push(BenchChampionDto {
                champion_id: old_champ,
                is_priority: false,
            });
        }
        if let Some(local) = cs.my_team.iter_mut().find(|p| p.cell_id == cs.local_player_cell_id) {
            local.champion_id = champion_id;
            local.selected_skin_id = champion_id * 1000;
        }
        let evt = BackendEvent::update("/lol-champ-select/v1/session", cs);
        self.persist();
        Ok(vec![evt])
    }

    fn reconnect(&mut self) -> Vec<BackendEvent> {
        vec![BackendEvent::update("/lol-gameflow/v1/gameflow-phase", &self.phase)]
    }

    fn advance_phase(&mut self) -> (GameflowPhase, Vec<BackendEvent>) {
        let next = match self.phase {
            GameflowPhase::None => GameflowPhase::Lobby,
            GameflowPhase::Lobby => GameflowPhase::Matchmaking,
            GameflowPhase::Matchmaking => GameflowPhase::ReadyCheck,
            GameflowPhase::ReadyCheck => GameflowPhase::ChampSelect,
            GameflowPhase::ChampSelect => GameflowPhase::GameStart,
            GameflowPhase::GameStart => GameflowPhase::InProgress,
            GameflowPhase::InProgress => GameflowPhase::WaitingForStats,
            GameflowPhase::WaitingForStats => GameflowPhase::PreEndOfGame,
            GameflowPhase::PreEndOfGame => GameflowPhase::EndOfGame,
            GameflowPhase::EndOfGame => GameflowPhase::Lobby,
            _ => GameflowPhase::Lobby,
        };
        let events = self.apply_phase_internal(next);
        (next, events)
    }

    fn set_phase(&mut self, phase: GameflowPhase) -> Vec<BackendEvent> {
        self.apply_phase_internal(phase)
    }

    fn perk_pages(&self) -> Vec<PerkPageDto> {
        self.perk_pages.clone()
    }

    fn upsert_perk_page(&mut self, mut page: PerkPageDto) -> (PerkPageDto, Vec<BackendEvent>) {
        if page.id <= 0 {
            page.id = self.perk_pages.iter().map(|p| p.id).max().unwrap_or(100) + 1;
        }
        if let Some(existing) = self.perk_pages.iter_mut().find(|p| p.id == page.id) {
            *existing = page.clone();
        } else {
            self.perk_pages.push(page.clone());
        }
        let evt = BackendEvent::update("/lol-perks/v1/pages", &self.perk_pages);
        self.persist();
        (page, vec![evt])
    }
}

fn build_lobby(queue_id: i32) -> LobbyDto {
    let local = LobbyMemberDto {
        summoner_id: 1,
        summoner_name: "UnslopTester".to_string(),
        is_leader: true,
        ready: true,
        first_position_preference: "FILL".to_string(),
        second_position_preference: "UNSELECTED".to_string(),
        allowed_invite_others: true,
    };
    LobbyDto {
        party_id: "unslop-party-1".to_string(),
        game_config: LobbyGameConfigDto { queue_id },
        members: vec![local.clone()],
        local_member: Some(local),
        can_start_activity: true,
    }
}

fn default_queues() -> Vec<QueueDto> {
    vec![
        QueueDto {
            id: 450,
            map_id: 12,
            name: "ARAM".to_string(),
            game_mode: "ARAM".to_string(),
            queue_availability: "Available".to_string(),
            is_enabled: Some(true),
            is_visible: Some(true),
            show_position_selector: Some(false),
            ..Default::default()
        },
        QueueDto {
            id: 2400,
            map_id: 12,
            name: "ARAM: Mayhem".to_string(),
            game_mode: "ARAM".to_string(),
            queue_availability: "Available".to_string(),
            is_enabled: Some(true),
            is_visible: Some(true),
            show_position_selector: Some(false),
            ..Default::default()
        },
    ]
}

fn default_friends() -> Vec<FriendDto> {
    vec![FriendDto {
        summoner_id: 42,
        summoner_name: "TestFriend".to_string(),
        game_name: "TestFriend".to_string(),
        game_tag: "EUW".to_string(),
        pid: "friend-42".to_string(),
        availability: "chat".to_string(),
        status_message: "ARAM?".to_string(),
    }]
}

fn default_perk_pages() -> Vec<PerkPageDto> {
    vec![PerkPageDto {
        id: 101,
        name: "[Unslop]".to_string(),
        primary_style_id: 8000,
        sub_style_id: 8400,
        selected_perk_ids: vec![8010, 9111, 9104, 8299, 8444, 8451, 5005, 5008, 5001],
        is_editable: true,
        is_deletable: true,
        is_active: true,
        is_temporary: false,
        current: true,
    }]
}

fn build_eog(game_id: u64, scenario: QueueScenario) -> EndOfGameStatsDto {
    EndOfGameStatsDto {
        game_id,
        game_length: 980,
        game_mode: "ARAM".to_string(),
        queue_type: match scenario {
            QueueScenario::Aram => "ARAM_UNRANKED_5x5".to_string(),
            QueueScenario::Mayhem => "KIWI".to_string(),
        },
        teams: vec![EogTeamDto {
            team_id: 100,
            is_winning_team: true,
            players: vec![EogPlayerStatsDto {
                summoner_id: 1,
                summoner_name: "UnslopTester".to_string(),
                champion_id: 145,
                champion_name: "Kai'Sa".to_string(),
                team_id: 100,
                kills: 11,
                deaths: 4,
                assists: 18,
                total_damage_to_champions: 34_200,
                gold_earned: 14_500,
                minions_killed: 72,
                win: true,
            }],
        }],
    }
}
