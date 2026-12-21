use std::collections::HashMap;
use unslop_proto::{
    BenchChampionDto, ChampSelectActionDto, ChampSelectChatDetailsDto, ChampSelectPlayerDto,
    ChampSelectSessionDto, ChampSelectTimerDto, ChatMessageDto, EligibleHonorPlayerDto,
    EndOfGameStatsDto, EogPlayerStatsDto, EogTeamDto, FriendDto, GameflowPhase, HonorBallotDto,
    HonorSubmitDto, LobbyDto, LobbyGameConfigDto, LobbyMemberDto, LoginSessionDto,
    MySelectionUpdateDto, PatcherStatusDto, PerkPageDto, ReadyCheckDto, SearchStateDto,
    TradeContractDto, WampEventType,
};

#[derive(Debug, Clone)]
pub struct PendingEvent {
    pub uri: String,
    pub event_type: WampEventType,
    pub data: serde_json::Value,
}

impl PendingEvent {
    pub fn update<T: serde::Serialize>(uri: impl Into<String>, value: &T) -> Self {
        Self {
            uri: uri.into(),
            event_type: WampEventType::Update,
            data: serde_json::to_value(value).unwrap_or(serde_json::Value::Null),
        }
    }
}

pub struct MockState {
    pub login_session: LoginSessionDto,
    pub patcher_status: PatcherStatusDto,
    pub ux_killed: bool,
    pub ux_kill_count: u32,
    pub ux_launch_count: u32,
    pub quit_called: bool,
    pub phase: GameflowPhase,
    pub lobby: Option<LobbyDto>,
    pub search_state: Option<SearchStateDto>,
    pub ready_check: Option<ReadyCheckDto>,
    pub champ_select: Option<ChampSelectSessionDto>,
    pub friends: Vec<FriendDto>,
    pub chat_messages: HashMap<String, Vec<ChatMessageDto>>,
    pub perk_pages: Vec<PerkPageDto>,
    pub next_page_id: i64,
    pub next_msg_id: u64,
    pub honor_ballot: Option<HonorBallotDto>,
    pub submitted_honors: Vec<HonorSubmitDto>,
    pub eog_stats: Option<EndOfGameStatsDto>,
    pub invitations: Vec<u64>,
}

impl MockState {
    pub fn new(initial_phase: GameflowPhase, start_logged_in: bool) -> Self {
        let login_state = if start_logged_in {
            "SUCCEEDED"
        } else {
            "IN_PROGRESS"
        };
        let mut state = Self {
            login_session: LoginSessionDto {
                state: login_state.to_string(),
                summoner_id: 1001,
                account_id: 2001,
                username: "MockPlayer".to_string(),
            },
            patcher_status: PatcherStatusDto {
                is_corrupted: false,
                is_stopped: true,
                is_up_to_date: true,
                is_update_available: false,
                percent_patched: 100.0,
            },
            ux_killed: false,
            ux_kill_count: 0,
            ux_launch_count: 0,
            quit_called: false,
            phase: GameflowPhase::None,
            lobby: None,
            search_state: None,
            ready_check: None,
            champ_select: None,
            friends: default_friends(),
            chat_messages: default_chat_messages(),
            perk_pages: default_perk_pages(),
            next_page_id: 100,
            next_msg_id: 10,
            honor_ballot: None,
            submitted_honors: Vec::new(),
            eog_stats: None,
            invitations: Vec::new(),
        };
        state.apply_phase(initial_phase);
        state
    }

    pub fn apply_phase(&mut self, phase: GameflowPhase) -> Vec<PendingEvent> {
        self.phase = phase;
        let mut events = Vec::new();
        events.push(PendingEvent::update(
            "/lol-gameflow/v1/gameflow-phase",
            &phase,
        ));

        match phase {
            GameflowPhase::None => {
                self.lobby = None;
                self.search_state = None;
                self.ready_check = None;
                self.champ_select = None;
                self.honor_ballot = None;
                self.eog_stats = None;
            }
            GameflowPhase::Lobby => {
                if self.lobby.is_none() {
                    self.lobby = Some(default_lobby(420));
                }
                self.search_state = None;
                self.ready_check = None;
                self.champ_select = None;
                if let Some(ref lobby) = self.lobby {
                    events.push(PendingEvent::update("/lol-lobby/v2/lobby", lobby));
                }
            }
            GameflowPhase::Matchmaking => {
                if self.lobby.is_none() {
                    self.lobby = Some(default_lobby(420));
                }
                let search = SearchStateDto {
                    search_state: "Searching".to_string(),
                    time_in_queue: 1.0,
                    estimated_queue_time: 120.0,
                    is_currently_in_queue: true,
                };
                self.search_state = Some(search.clone());
                self.ready_check = None;
                events.push(PendingEvent::update("/lol-matchmaking/v1/search", &search));
            }
            GameflowPhase::ReadyCheck => {
                let rc = ReadyCheckDto {
                    state: "InProgress".to_string(),
                    player_response: "None".to_string(),
                    timer: 12.0,
                    decliner_ids: Vec::new(),
                };
                self.ready_check = Some(rc.clone());
                events.push(PendingEvent::update("/lol-matchmaking/v1/ready-check", &rc));
            }
            GameflowPhase::ChampSelect => {
                let queue_id = self
                    .lobby
                    .as_ref()
                    .map(|l| l.game_config.queue_id)
                    .unwrap_or(420);
                let cs = default_champ_select(matches!(queue_id, 450 | 2400));
                self.champ_select = Some(cs.clone());
                self.ready_check = None;
                self.search_state = None;
                events.push(PendingEvent::update("/lol-champ-select/v1/session", &cs));
            }
            GameflowPhase::GameStart | GameflowPhase::InProgress | GameflowPhase::Reconnect => {
                // Keep champ select cleared once game starts
                self.ready_check = None;
                self.search_state = None;
            }
            GameflowPhase::WaitingForStats => {
                self.champ_select = None;
            }
            GameflowPhase::PreEndOfGame => {
                self.champ_select = None;
                let ballot = default_honor_ballot();
                let eog = default_eog_stats();
                self.honor_ballot = Some(ballot.clone());
                self.eog_stats = Some(eog.clone());
                events.push(PendingEvent::update("/lol-honor-v2/v1/ballot", &ballot));
                events.push(PendingEvent::update(
                    "/lol-end-of-game/v1/eog-stats-block",
                    &eog,
                ));
            }
            GameflowPhase::EndOfGame => {
                self.champ_select = None;
                if self.eog_stats.is_none() {
                    let eog = default_eog_stats();
                    self.eog_stats = Some(eog.clone());
                    events.push(PendingEvent::update(
                        "/lol-end-of-game/v1/eog-stats-block",
                        &eog,
                    ));
                }
            }
            _ => {}
        }

        events
    }

    pub fn advance_phase(&mut self) -> (GameflowPhase, Vec<PendingEvent>) {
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
            GameflowPhase::Reconnect => GameflowPhase::InProgress,
            GameflowPhase::CheckedIntoTournament => GameflowPhase::Matchmaking,
            GameflowPhase::FailedToLaunch | GameflowPhase::TerminatedInError => {
                GameflowPhase::Lobby
            }
            GameflowPhase::Unknown => GameflowPhase::Lobby,
        };
        let events = self.apply_phase(next);
        (next, events)
    }

    pub fn create_lobby(&mut self, queue_id: i32) -> (LobbyDto, Vec<PendingEvent>) {
        let lobby = default_lobby(queue_id);
        self.lobby = Some(lobby.clone());
        let mut events = self.apply_phase(GameflowPhase::Lobby);
        events.push(PendingEvent::update("/lol-lobby/v2/lobby", &lobby));
        (lobby, events)
    }

    pub fn set_position_prefs(&mut self, first: String, second: String) -> Option<PendingEvent> {
        let lobby = self.lobby.as_mut()?;
        if let Some(ref mut local) = lobby.local_member {
            local.first_position_preference = first.clone();
            local.second_position_preference = second.clone();
        }
        if let Some(member) = lobby.members.iter_mut().find(|m| m.is_leader) {
            member.first_position_preference = first;
            member.second_position_preference = second;
        }
        Some(PendingEvent::update("/lol-lobby/v2/lobby", lobby))
    }

    pub fn update_champ_select_action(
        &mut self,
        action_id: i64,
        champion_id: Option<i32>,
        completed: Option<bool>,
    ) -> Result<PendingEvent, ()> {
        let cs = self.champ_select.as_mut().ok_or(())?;
        let mut found = false;
        let mut completed_pick: Option<(i64, i32)> = None;
        let mut advance_next = false;

        for group in &mut cs.actions {
            for action in group {
                if action.id == action_id {
                    found = true;
                    if let Some(cid) = champion_id {
                        action.champion_id = cid;
                    }
                    if let Some(done) = completed {
                        action.completed = done;
                        if done {
                            action.is_in_progress = false;
                            advance_next = true;
                            if action.action_type.eq_ignore_ascii_case("pick") {
                                completed_pick = Some((action.actor_cell_id, action.champion_id));
                            }
                        }
                    }
                } else if advance_next && !action.completed {
                    action.is_in_progress = true;
                    advance_next = false;
                }
            }
        }

        if !found {
            return Err(());
        }

        if let Some((cell_id, champ_id)) = completed_pick {
            if let Some(player) = cs.my_team.iter_mut().find(|p| p.cell_id == cell_id) {
                player.champion_id = champ_id;
            }
        }

        Ok(PendingEvent::update("/lol-champ-select/v1/session", cs))
    }

    pub fn update_my_selection(
        &mut self,
        upd: MySelectionUpdateDto,
    ) -> Result<PendingEvent, ()> {
        let cs = self.champ_select.as_mut().ok_or(())?;
        let local_cell = cs.local_player_cell_id;
        let player = cs
            .my_team
            .iter_mut()
            .find(|p| p.cell_id == local_cell)
            .ok_or(())?;
        if let Some(s1) = upd.spell1_id {
            player.spell1_id = s1;
        }
        if let Some(s2) = upd.spell2_id {
            player.spell2_id = s2;
        }
        if let Some(skin) = upd.selected_skin_id {
            player.selected_skin_id = skin;
        }
        Ok(PendingEvent::update("/lol-champ-select/v1/session", cs))
    }

    pub fn request_trade(&mut self, trade_id: i64) -> Result<PendingEvent, ()> {
        let cs = self.champ_select.as_mut().ok_or(())?;
        let trade = cs.trades.iter_mut().find(|t| t.id == trade_id).ok_or(())?;
        trade.state = "SENT".to_string();
        Ok(PendingEvent::update("/lol-champ-select/v1/session", cs))
    }

    pub fn bench_swap(&mut self, champ_id: i32) -> Result<PendingEvent, ()> {
        let cs = self.champ_select.as_mut().ok_or(())?;
        let local_cell = cs.local_player_cell_id;
        let idx = cs
            .bench_champions
            .iter()
            .position(|b| b.champion_id == champ_id)
            .ok_or(())?;
        let player = cs
            .my_team
            .iter_mut()
            .find(|p| p.cell_id == local_cell)
            .ok_or(())?;
        let old_champ = player.champion_id;
        player.champion_id = champ_id;
        if old_champ > 0 {
            cs.bench_champions[idx].champion_id = old_champ;
        } else {
            cs.bench_champions.remove(idx);
        }
        Ok(PendingEvent::update("/lol-champ-select/v1/session", cs))
    }

    pub fn add_chat_message(&mut self, conv_id: &str, body: String, msg_type: String) -> (ChatMessageDto, PendingEvent) {
        let id = self.next_msg_id;
        self.next_msg_id += 1;
        let msg = ChatMessageDto {
            id: id.to_string(),
            body,
            from_summoner_name: self.login_session.username.clone(),
            timestamp: "2026-12-19T12:00:00Z".to_string(),
            msg_type,
        };
        self.chat_messages
            .entry(conv_id.to_string())
            .or_default()
            .push(msg.clone());
        let evt = PendingEvent::update(
            format!("/lol-chat/v1/conversations/{conv_id}/messages"),
            &msg,
        );
        (msg, evt)
    }

    pub fn create_perk_page(&mut self, mut page: PerkPageDto) -> (PerkPageDto, PendingEvent) {
        page.id = self.next_page_id;
        self.next_page_id += 1;
        page.is_editable = true;
        page.is_deletable = true;
        page.is_temporary = false;
        if page.current || page.is_active {
            for p in &mut self.perk_pages {
                p.current = false;
                p.is_active = false;
            }
            page.current = true;
            page.is_active = true;
        }
        self.perk_pages.push(page.clone());
        let evt = PendingEvent::update("/lol-perks/v1/pages", &self.perk_pages);
        (page, evt)
    }

    pub fn update_perk_page(&mut self, id: i64, mut upd: PerkPageDto) -> Option<(PerkPageDto, PendingEvent)> {
        let idx = self.perk_pages.iter().position(|p| p.id == id)?;
        if upd.current || upd.is_active {
            for p in &mut self.perk_pages {
                p.current = false;
                p.is_active = false;
            }
            upd.current = true;
            upd.is_active = true;
        }
        upd.id = id;
        upd.is_editable = true;
        upd.is_deletable = true;
        upd.is_temporary = false;
        self.perk_pages[idx] = upd.clone();
        let evt = PendingEvent::update("/lol-perks/v1/pages", &self.perk_pages);
        Some((upd, evt))
    }

    pub fn delete_perk_page(&mut self, id: i64) -> Option<PendingEvent> {
        let idx = self.perk_pages.iter().position(|p| p.id == id)?;
        self.perk_pages.remove(idx);
        Some(PendingEvent::update("/lol-perks/v1/pages", &self.perk_pages))
    }
}

fn default_lobby(queue_id: i32) -> LobbyDto {
    let local = LobbyMemberDto {
        summoner_id: 1001,
        summoner_name: "MockPlayer".to_string(),
        is_leader: true,
        ready: true,
        first_position_preference: "MIDDLE".to_string(),
        second_position_preference: "TOP".to_string(),
        allowed_invite_others: true,
    };
    LobbyDto {
        party_id: "mock-party-1".to_string(),
        game_config: LobbyGameConfigDto { queue_id },
        members: vec![local.clone()],
        local_member: Some(local),
        can_start_activity: true,
    }
}

fn default_friends() -> Vec<FriendDto> {
    vec![
        FriendDto {
            summoner_id: 2002,
            summoner_name: "AhriMain".to_string(),
            game_name: "AhriMain".to_string(),
            game_tag: "TR1".to_string(),
            pid: "friend-1@pvp.net".to_string(),
            availability: "chat".to_string(),
            status_message: "Duo aranıyor".to_string(),
        },
        FriendDto {
            summoner_id: 2003,
            summoner_name: "SupportGod".to_string(),
            game_name: "SupportGod".to_string(),
            game_tag: "EUW".to_string(),
            pid: "friend-2@pvp.net".to_string(),
            availability: "offline".to_string(),
            status_message: "".to_string(),
        },
    ]
}

fn default_chat_messages() -> HashMap<String, Vec<ChatMessageDto>> {
    let mut map = HashMap::new();
    map.insert(
        "champ-select-mock-chat".to_string(),
        vec![ChatMessageDto {
            id: "1".to_string(),
            body: "Selam, mid alabilir miyim?".to_string(),
            from_summoner_name: "AhriMain".to_string(),
            timestamp: "2026-12-19T11:55:00Z".to_string(),
            msg_type: "groupchat".to_string(),
        }],
    );
    map
}

fn default_perk_pages() -> Vec<PerkPageDto> {
    vec![PerkPageDto {
        id: 1,
        name: "Varsayılan Sayfa".to_string(),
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

fn default_champ_select(bench_enabled: bool) -> ChampSelectSessionDto {
    ChampSelectSessionDto {
        queue_id: if bench_enabled { 450 } else { 420 },
        allow_subset_champion_picks: bench_enabled,
        game_id: 99001,
        actions: vec![
            vec![ChampSelectActionDto {
                id: 1,
                actor_cell_id: 0,
                champion_id: 0,
                completed: false,
                is_ally_action: true,
                is_in_progress: true,
                action_type: "ban".to_string(),
            }],
            vec![ChampSelectActionDto {
                id: 2,
                actor_cell_id: 0,
                champion_id: 0,
                completed: false,
                is_ally_action: true,
                is_in_progress: false,
                action_type: "pick".to_string(),
            }],
        ],
        my_team: vec![
            ChampSelectPlayerDto {
                cell_id: 0,
                champion_id: 103, // Ahri
                champion_pick_intent: 103,
                assigned_position: "middle".to_string(),
                summoner_id: 1001,
                spell1_id: 4,
                spell2_id: 14,
                selected_skin_id: 103000,
                display_name: "MockPlayer".to_string(),
            },
            ChampSelectPlayerDto {
                cell_id: 1,
                champion_id: 64, // Lee Sin
                champion_pick_intent: 64,
                assigned_position: "jungle".to_string(),
                summoner_id: 2002,
                spell1_id: 4,
                spell2_id: 11,
                selected_skin_id: 64000,
                display_name: "AhriMain".to_string(),
            },
        ],
        their_team: vec![ChampSelectPlayerDto {
            cell_id: 5,
            champion_id: 238, // Zed
            champion_pick_intent: 0,
            assigned_position: "middle".to_string(),
            summoner_id: 3001,
            spell1_id: 4,
            spell2_id: 14,
            selected_skin_id: 238000,
            display_name: "EnemyMid".to_string(),
        }],
        timer: ChampSelectTimerDto {
            phase: "BAN_PICK".to_string(),
            adjusted_time_left_in_phase: 28000,
            total_time_in_phase: 30000,
            is_infinite: false,
        },
        chat_details: ChampSelectChatDetailsDto {
            multi_user_chat_id: "champ-select-mock-chat".to_string(),
        },
        bench_enabled,
        bench_champions: vec![
            BenchChampionDto {
                champion_id: 157, // Yasuo
                is_priority: false,
            },
            BenchChampionDto {
                champion_id: 84, // Akali
                is_priority: false,
            },
        ],
        trades: vec![TradeContractDto {
            id: 10,
            cell_id: 1,
            state: "AVAILABLE".to_string(),
        }],
        local_player_cell_id: 0,
    }
}

fn default_honor_ballot() -> HonorBallotDto {
    HonorBallotDto {
        game_id: 99001,
        eligible_players: vec![
            EligibleHonorPlayerDto {
                summoner_id: 2002,
                puuid: "puuid-2002".to_string(),
                summoner_name: "AhriMain".to_string(),
                champion_name: "Lee Sin".to_string(),
                champion_id: 64,
            },
            EligibleHonorPlayerDto {
                summoner_id: 2003,
                puuid: "puuid-2003".to_string(),
                summoner_name: "SupportGod".to_string(),
                champion_name: "Thresh".to_string(),
                champion_id: 412,
            },
        ],
    }
}

fn default_eog_stats() -> EndOfGameStatsDto {
    EndOfGameStatsDto {
        game_id: 99001,
        game_length: 1842,
        game_mode: "CLASSIC".to_string(),
        queue_type: "RANKED_SOLO_5x5".to_string(),
        teams: vec![
            EogTeamDto {
                team_id: 100,
                is_winning_team: true,
                players: vec![
                    EogPlayerStatsDto {
                        summoner_id: 1001,
                        summoner_name: "MockPlayer".to_string(),
                        champion_id: 103,
                        champion_name: "Ahri".to_string(),
                        team_id: 100,
                        kills: 9,
                        deaths: 2,
                        assists: 11,
                        total_damage_to_champions: 28400,
                        gold_earned: 14500,
                        minions_killed: 210,
                        win: true,
                    },
                    EogPlayerStatsDto {
                        summoner_id: 2002,
                        summoner_name: "AhriMain".to_string(),
                        champion_id: 64,
                        champion_name: "Lee Sin".to_string(),
                        team_id: 100,
                        kills: 6,
                        deaths: 3,
                        assists: 14,
                        total_damage_to_champions: 19200,
                        gold_earned: 12800,
                        minions_killed: 165,
                        win: true,
                    },
                ],
            },
            EogTeamDto {
                team_id: 200,
                is_winning_team: false,
                players: vec![EogPlayerStatsDto {
                    summoner_id: 3001,
                    summoner_name: "EnemyMid".to_string(),
                    champion_id: 238,
                    champion_name: "Zed".to_string(),
                    team_id: 200,
                    kills: 4,
                    deaths: 7,
                    assists: 3,
                    total_damage_to_champions: 16500,
                    gold_earned: 10900,
                    minions_killed: 185,
                    win: false,
                }],
            },
        ],
    }
}
