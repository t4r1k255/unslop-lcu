//! Application state, LCU event reduction, offline fallback catalog,
//! Turkish-folded search, Micro-Atlas texture slot, and 9-slot rune editor.

use std::collections::HashMap;
use std::path::PathBuf;

use crossbeam_channel::{Receiver, Sender};
use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, TextureOptions, Pos2};
use unslop_data::{
    cache_dir, default_runes_path, fold_search_key, MicroAtlas, RuneStore, StaticGameData,
    ATLAS_SIZE, STAT_SHARD_ROWS,
};
use unslop_proto::{
    ChampSelectSessionDto, ChatMessageDto, EndOfGameStatsDto, FriendDto, GameflowPhase,
    HonorBallotDto, LcuCommand, LcuEvent, LobbyDto, LockfileInfo, LoginSessionDto,
    MySelectionUpdateDto, PatcherStatusDto, PerkPageDto, PositionPref, QueueId, ReadyCheckDto,
    RuneTemplate, SearchStateDto, UxState,
};

// ---------------------------------------------------------------------------
// Turkish-Folded Zero-Allocation Search Helper
// ---------------------------------------------------------------------------

/// Lowercase ASCII folding with Turkish diacritic normalization:
/// `ş/Ş -> s`, `ı/I/İ -> i`, `ğ/Ğ -> g`, `ü/Ü -> u`, `ö/Ö -> o`, `ç/Ç -> c`.
/// Punctuation such as `'`, `.`, `-`, and spaces are stripped so `kaisa`
/// matches `Kai'Sa` and `jarvaniv` matches `Jarvan IV`.
pub fn fold_turkish(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            'ş' | 'Ş' => out.push('s'),
            'ı' | 'I' | 'İ' => out.push('i'),
            'ğ' | 'Ğ' => out.push('g'),
            'ü' | 'Ü' => out.push('u'),
            'ö' | 'Ö' => out.push('o'),
            'ç' | 'Ç' => out.push('c'),
            '\'' | '.' | '-' | ' ' | '_' => {}
            c => {
                for lc in c.to_lowercase() {
                    out.push(lc);
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Offline Adapter Catalog Types (Coordinator swaps in `unslop-data` later)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoleFilter {
    All,
    Top,
    Jungle,
    Middle,
    Bottom,
    Utility,
}

impl RoleFilter {
    pub const ALL: [RoleFilter; 6] = [
        RoleFilter::All,
        RoleFilter::Top,
        RoleFilter::Jungle,
        RoleFilter::Middle,
        RoleFilter::Bottom,
        RoleFilter::Utility,
    ];

    pub fn label_tr(self) -> &'static str {
        match self {
            RoleFilter::All => "Tümü",
            RoleFilter::Top => "Üst",
            RoleFilter::Jungle => "Orman",
            RoleFilter::Middle => "Orta",
            RoleFilter::Bottom => "Alt",
            RoleFilter::Utility => "Destek",
        }
    }
}

#[derive(Debug, Clone)]
pub struct SkinEntry {
    pub id: i32,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct ChampionEntry {
    pub id: i32,
    pub name: String,
    pub search_key: String,
    pub roles: Vec<RoleFilter>,
    pub skins: Vec<SkinEntry>,
    pub accent_rgb: [u8; 3],
}

#[derive(Debug, Clone)]
pub struct SpellEntry {
    pub id: i32,
    pub name: String,
    pub short: String,
}

#[derive(Debug, Clone)]
pub struct RunePerk {
    pub id: i32,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct RuneTree {
    pub id: i32,
    pub name: String,
    pub color: Color32,
    pub keystones: Vec<RunePerk>,
    pub rows: [Vec<RunePerk>; 3],
}

#[derive(Debug, Clone, Copy)]
pub struct AtlasUvRect {
    pub rect: Rect,
}

/// Self-contained offline fallback catalog so `unslop-ui` compiles and renders
/// cleanly without requiring live Data Dragon downloads.
#[derive(Debug, Clone)]
pub struct OfflineCatalog {
    pub champions: Vec<ChampionEntry>,
    pub spells: Vec<SpellEntry>,
    pub rune_trees: Vec<RuneTree>,
    pub stat_shards: [Vec<RunePerk>; 3],
}

impl OfflineCatalog {
    pub fn from_static_data(data: &StaticGameData) -> Self {
        let champions = data
            .champions
            .iter()
            .map(|c| {
                let roles: Vec<RoleFilter> = c
                    .roles
                    .iter()
                    .filter_map(|r| match r {
                        PositionPref::Top => Some(RoleFilter::Top),
                        PositionPref::Jungle => Some(RoleFilter::Jungle),
                        PositionPref::Middle => Some(RoleFilter::Middle),
                        PositionPref::Bottom => Some(RoleFilter::Bottom),
                        PositionPref::Utility => Some(RoleFilter::Utility),
                        _ => None,
                    })
                    .collect();
                let accent_rgb = match c.primary_role() {
                    PositionPref::Top => [0xB3, 0x4A, 0x4A],
                    PositionPref::Jungle => [0x3D, 0x99, 0x70],
                    PositionPref::Middle => [0x8E, 0x62, 0xC9],
                    PositionPref::Bottom => [0xD9, 0x9E, 0x36],
                    PositionPref::Utility => [0x0A, 0xB5, 0xB9],
                    _ => [0x70, 0x7A, 0x8C],
                };
                let skins = c
                    .skins
                    .iter()
                    .map(|s| SkinEntry {
                        id: s.skin_id,
                        name: s.name.clone(),
                    })
                    .collect();
                ChampionEntry {
                    id: c.id,
                    name: c.name.to_string(),
                    search_key: fold_search_key(c.name),
                    roles,
                    skins,
                    accent_rgb,
                }
            })
            .collect();

        let spells = data
            .spells
            .iter()
            .map(|s| SpellEntry {
                id: s.id,
                name: format!("{} ({})", s.name_tr, s.name),
                short: s.name.to_string(),
            })
            .collect();

        let rune_trees = data
            .rune_trees
            .iter()
            .map(|t| {
                let map_perk = |p: &unslop_data::PerkData| RunePerk {
                    id: p.id,
                    name: p.name.to_string(),
                };
                RuneTree {
                    id: t.id,
                    name: t.name_tr.to_string(),
                    color: Color32::from_rgb(t.color[0], t.color[1], t.color[2]),
                    keystones: t.keystones.iter().map(map_perk).collect(),
                    rows: [
                        t.rows[0].perks.iter().map(map_perk).collect(),
                        t.rows[1].perks.iter().map(map_perk).collect(),
                        t.rows[2].perks.iter().map(map_perk).collect(),
                    ],
                }
            })
            .collect();

        let map_shard = |s: &unslop_data::StatShard| RunePerk {
            id: s.id,
            name: s.label.to_string(),
        };
        let stat_shards = [
            STAT_SHARD_ROWS[0].iter().map(map_shard).collect(),
            STAT_SHARD_ROWS[1].iter().map(map_shard).collect(),
            STAT_SHARD_ROWS[2].iter().map(map_shard).collect(),
        ];

        Self {
            champions,
            spells,
            rune_trees,
            stat_shards,
        }
    }

    pub fn built_in() -> Self {
        let data = StaticGameData::embedded();
        Self::from_static_data(&data)
    }

    pub fn champion_by_id(&self, id: i32) -> Option<&ChampionEntry> {
        self.champions.iter().find(|c| c.id == id)
    }

    pub fn champion_name(&self, id: i32) -> &str {
        self.champion_by_id(id)
            .map(|c| c.name.as_str())
            .unwrap_or("—")
    }

    pub fn spell_name(&self, id: i32) -> &str {
        self.spells
            .iter()
            .find(|s| s.id == id)
            .map(|s| s.name.as_str())
            .unwrap_or("Seçilmedi")
    }

    pub fn tree_by_id(&self, id: i32) -> Option<&RuneTree> {
        self.rune_trees.iter().find(|t| t.id == id)
    }
}

// ---------------------------------------------------------------------------
// 9-Slot Interactive Rune Editor State
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct RuneEditorState {
    pub primary_style_id: i32,
    pub sub_style_id: i32,
    /// Order: [keystone, p1, p2, p3, s1, s2, shard1, shard2, shard3].
    pub selected_perk_ids: [i32; 9],
    pub templates: Vec<RuneTemplate>,
    pub selected_template_idx: usize,
    pub template_name_input: String,
    pub lcu_pages: Vec<PerkPageDto>,
}

impl Default for RuneEditorState {
    fn default() -> Self {
        let default_tpl = RuneTemplate::default();
        let ahri_tpl = RuneTemplate {
            name: "Ahri Elektrik Ver".to_string(),
            champion_id: Some(103),
            is_default_for_champ: true,
            primary_style_id: 8100,
            sub_style_id: 8200,
            selected_perk_ids: [8112, 8143, 8137, 8106, 8226, 8210, 5005, 5008, 5011],
            preferred_spells: Some((4, 14)),
        };
        let kaisa_tpl = RuneTemplate {
            name: "Kai'Sa Keskin Sağanak".to_string(),
            champion_id: Some(145),
            is_default_for_champ: true,
            primary_style_id: 8100,
            sub_style_id: 8000,
            selected_perk_ids: [9923, 8139, 8140, 8135, 9111, 9104, 5005, 5008, 5011],
            preferred_spells: Some((4, 21)),
        };
        Self {
            primary_style_id: default_tpl.primary_style_id,
            sub_style_id: default_tpl.sub_style_id,
            selected_perk_ids: default_tpl.selected_perk_ids,
            template_name_input: default_tpl.name.clone(),
            templates: vec![default_tpl, ahri_tpl, kaisa_tpl],
            selected_template_idx: 0,
            lcu_pages: Vec::new(),
        }
    }
}

impl RuneEditorState {
    fn for_champion(&mut self, id: i32, name: &str) {
        if let Some((index, template)) = self.templates.iter().enumerate()
            .filter(|(_, t)| t.champion_id == Some(id))
            .max_by_key(|(_, t)| t.is_default_for_champ)
            .map(|(i,t)| (i,t.clone())) {
            self.selected_template_idx = index;
            self.load_template(&template);
        } else {
            // An unsaved draft must not point at another champion's template.
            self.selected_template_idx = self.templates.len();
            self.load_template(&RuneTemplate::default());
            self.template_name_input = format!("{name} ARAM");
        }
    }

    pub fn load_template(&mut self, tpl: &RuneTemplate) {
        self.primary_style_id = tpl.primary_style_id;
        self.sub_style_id = tpl.sub_style_id;
        self.selected_perk_ids = tpl.selected_perk_ids;
        self.template_name_input = tpl.name.clone();
    }

    pub fn to_template(
        &self,
        champion_id: Option<i32>,
        is_default_for_champ: bool,
        preferred_spells: Option<(i32, i32)>,
    ) -> RuneTemplate {
        let name = if self.template_name_input.trim().is_empty() {
            "Yeni Şablon".to_string()
        } else {
            self.template_name_input.trim().to_string()
        };
        RuneTemplate {
            name,
            champion_id,
            is_default_for_champ,
            primary_style_id: self.primary_style_id,
            sub_style_id: self.sub_style_id,
            selected_perk_ids: self.selected_perk_ids,
            preferred_spells,
        }
    }

    /// Save current editor state into templates (overwriting matching name).
    pub fn save_current_template(
        &mut self,
        champion_id: Option<i32>,
        preferred_spells: Option<(i32, i32)>,
    ) -> RuneTemplate {
        let tpl = self.to_template(champion_id, false, preferred_spells);
        if let Some(idx) = self.templates.iter().position(|t| t.name == tpl.name) {
            let keep_default = self.templates[idx].is_default_for_champ;
            let mut updated = tpl.clone();
            updated.is_default_for_champ = keep_default;
            self.templates[idx] = updated.clone();
            self.selected_template_idx = idx;
            return updated;
        }
        self.templates.push(tpl.clone());
        self.selected_template_idx = self.templates.len() - 1;
        tpl
    }

    /// Mark the currently selected/named template as default for `champion_id`.
    pub fn mark_default_for_champion(&mut self, champion_id: i32) {
        for tpl in &mut self.templates {
            if tpl.champion_id == Some(champion_id) {
                tpl.is_default_for_champ = false;
            }
        }
        if let Some(tpl) = self.templates.get_mut(self.selected_template_idx) {
            tpl.champion_id = Some(champion_id);
            tpl.is_default_for_champ = true;
        }
    }
}

// ---------------------------------------------------------------------------
// Complete UI AppState
// ---------------------------------------------------------------------------

pub struct AppState {
    // Connection & lifecycle
    pub connected: bool,
    pub lockfile_info: Option<LockfileInfo>,
    pub lockfile_path_input: String,
    pub connection_status: String,
    pub login_session: LoginSessionDto,
    pub patcher_status: PatcherStatusDto,
    pub ux_state: UxState,
    pub auto_accept: bool,
    pub auto_kill_ux: bool,
    pub manual_ux_open: bool,

    // Phase & Lobby
    pub phase: GameflowPhase,
    pub lobby: Option<LobbyDto>,
    pub search_state: Option<SearchStateDto>,
    queue_started: Option<std::time::Instant>,
    pub friends: Vec<FriendDto>,
    pub friends_unavailable: bool,
    pub friends_loaded: bool,
    pub ready_check: Option<ReadyCheckDto>,
    pub queues: Option<Vec<unslop_proto::QueueDto>>,
    pub selected_queue: QueueId,
    pub first_position: PositionPref,
    pub second_position: PositionPref,

    // Champ Select
    pub champ_select: Option<ChampSelectSessionDto>,
    pub aram_cards: Vec<i32>,
    pub cards_requested: Option<std::time::Instant>,
    pub champ_timer_updated: std::time::Instant,
    pub chat_messages: Vec<ChatMessageDto>,
    pub chat_input: String,
    pub search_query: String,
    folded_query: String,
    pub role_filter: RoleFilter,
    pub filtered_champ_indices: Vec<usize>,
    pub selected_champion_id: Option<i32>,
    pub selected_skin_id: i32,
    pub spell1_id: i32,
    pub spell2_id: i32,
    pub rune_editor: RuneEditorState,

    // Post-Game
    pub honor_ballot: Option<HonorBallotDto>,
    pub honor_category: String,
    pub honor_submitted: bool,
    pub end_of_game: Option<EndOfGameStatsDto>,

    // Micro-Atlas GPU texture slot (evicted during InProgress!)
    pub atlas_texture: Option<TextureHandle>,
    pub atlas_uvs: HashMap<i32, AtlasUvRect>,

    // Safe Exit Modal & Feedback
    pub show_exit_modal: bool,
    pub exit_requested: bool,
    pub toast: Option<(bool, String)>,

    // Service snapshot tracking
    pub service_instance_id: Option<String>,
    pub service_revision: u64,

    // Data Catalog & Worker Channels
    pub rune_store: Option<RuneStore>,
    pub last_auto_pushed_champ_id: Option<i32>,
    pub catalog: OfflineCatalog,
    pub command_tx: Option<Sender<LcuCommand>>,
    pub event_rx: Option<Receiver<LcuEvent>>,
}

impl AppState {
    pub fn new(
        lockfile_path: Option<PathBuf>,
        command_tx: Option<Sender<LcuCommand>>,
        event_rx: Option<Receiver<LcuEvent>>,
    ) -> Self {
        let catalog = OfflineCatalog::built_in();
        let initial_indices: Vec<usize> = (0..catalog.champions.len()).collect();
        let mut state = Self {
            connected: false,
            lockfile_info: None,
            lockfile_path_input: lockfile_path
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            connection_status: "Lockfile bekleniyor…".to_string(),
            login_session: LoginSessionDto::default(),
            patcher_status: PatcherStatusDto::default(),
            ux_state: UxState::Unknown,
            auto_accept: false,
            auto_kill_ux: false,
            manual_ux_open: false,
            phase: GameflowPhase::None,
            lobby: None,
            search_state: None,
            queue_started: None,
            friends: Vec::new(),
            friends_unavailable: false,
            friends_loaded: false,
            ready_check: None,
            queues: None,
            selected_queue: QueueId::SoloDuo,
            first_position: PositionPref::Middle,
            second_position: PositionPref::Top,
            champ_select: None,
            aram_cards: Vec::new(),
            cards_requested: None,
            champ_timer_updated: std::time::Instant::now(),
            chat_messages: Vec::new(),
            chat_input: String::new(),
            search_query: String::new(),
            folded_query: String::new(),
            role_filter: RoleFilter::All,
            filtered_champ_indices: initial_indices,
            selected_champion_id: None,
            selected_skin_id: 0,
            spell1_id: 4,
            spell2_id: 14,
            rune_editor: RuneEditorState::default(),
            honor_ballot: None,
            honor_category: "HEART".to_string(),
            honor_submitted: false,
            end_of_game: None,
            atlas_texture: None,
            atlas_uvs: HashMap::new(),
            show_exit_modal: false,
            exit_requested: false,
            toast: None,
            service_instance_id: None,
            service_revision: 0,
            rune_store: None,
            last_auto_pushed_champ_id: None,
            catalog,
            command_tx,
            event_rx,
        };
        state.refilter_champions();
        state
    }

    /// Attach persistent live `runes.toml` storage and sync defaults with `LcuHandle`.
    pub fn attach_live_stores(&mut self) {
        self.auto_kill_ux = true;
        let path = default_runes_path();
        let store = RuneStore::load_from_path(&path);
        let templates = store.templates().to_vec();
        if !templates.is_empty() {
            self.rune_editor.templates = templates;
            self.rune_editor.selected_template_idx = 0;
            let first = self.rune_editor.templates[0].clone();
            self.rune_editor.load_template(&first);
        }
        self.rune_store = Some(store);
    }

    /// Persist all templates from the rune editor into `runes.toml` if live store is attached.
    pub fn persist_rune_templates(&mut self) {
        if let Some(store) = &mut self.rune_store {
            for tpl in &self.rune_editor.templates {
                store.upsert(tpl.clone());
            }
            if let Err(err) = store.save() {
                log::warn!("failed to save runes.toml: {err}");
                self.toast = Some((true, format!("runes.toml kaydedilemedi: {err}")));
            }
        }
    }

    /// Automatically push a champion's default rune template (and preferred spells)
    /// once per lock-in.
    pub fn auto_push_default_runes_for(&mut self, champion_id: i32) {
        if champion_id <= 0 || self.last_auto_pushed_champ_id == Some(champion_id) {
            return;
        }
        let Some(tpl) = self
            .rune_editor
            .templates
            .iter()
            .find(|t| t.champion_id == Some(champion_id) && t.is_default_for_champ)
            .cloned()
        else {
            return;
        };
        self.last_auto_pushed_champ_id = Some(champion_id);
        self.rune_editor.load_template(&tpl);
        self.send_command(LcuCommand::PushRuneTemplate(tpl.clone()));
        if let Some((s1, s2)) = tpl.preferred_spells {
            self.spell1_id = s1;
            self.spell2_id = s2;
            self.send_command(LcuCommand::UpdateMySelection(MySelectionUpdateDto {
                spell1_id: Some(s1),
                spell2_id: Some(s2),
                selected_skin_id: None,
            }));
        }
    }

    /// Safe guard mirroring AGENTS.md §4: never kill UX before login succeeds
    /// and patcher is idle.
    pub fn can_kill_ux(&self) -> bool {
        self.login_session.is_succeeded() && self.patcher_status.is_idle()
    }

    pub fn watch_ux_window(&self) -> bool {
        self.connected && self.auto_kill_ux && !self.manual_ux_open && self.can_kill_ux()
            && self.phase.has_countdown_timer()
            && self.lockfile_info.as_ref().is_some_and(|lock| {
                lock.process_name == "LeagueClient" && !lock.token.starts_with("mock-")
            })
    }

    pub fn pin_cards(&self) -> bool {
        self.auto_kill_ux && !self.manual_ux_open
            && self.phase == GameflowPhase::ChampSelect
            && self.champ_select.as_ref().and_then(|cs| cs.card_pick()).is_some()
    }

    /// Send an async command to the LCU worker thread (if wired).
    pub fn send_command(&mut self, cmd: LcuCommand) {
        match &cmd {
            LcuCommand::LaunchUx => self.manual_ux_open = true,
            LcuCommand::KillUx | LcuCommand::SetAutoKillUx(true) => self.manual_ux_open = false,
            _ => {}
        }
        if let Some(tx) = &self.command_tx {
            if let Err(err) = tx.send(cmd) {
                log::warn!("failed to send LCU command: {err}");
                self.toast = Some((true, format!("Komut gönderilemedi: {err}")));
            }
        } else {
            log::debug!("offline UI mode, ignoring command: {cmd:?}");
            self.toast = Some((false, "Çevrimdışı önizleme modu (LCU bağlı değil)".to_string()));
        }
    }

    /// Drain all queued events from the LCU worker channel.
    pub fn drain_events(&mut self) {
        let mut events = Vec::new();
        if let Some(rx) = &self.event_rx {
            while let Ok(ev) = rx.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            self.apply_event(ev);
        }
    }

    /// Reduce a single `LcuEvent` into UI state.
    pub fn apply_event(&mut self, event: LcuEvent) {
        match event {
            LcuEvent::Disconnected(reason) => {
                self.connected = false;
                self.friends.clear();
                self.friends_loaded = false;
                self.friends_unavailable = false;
                self.queues = None;
                self.champ_select = None;
                self.aram_cards.clear();
                self.cards_requested = None;
                self.selected_queue = QueueId::SoloDuo;
                self.ux_state = UxState::Unknown;
                self.ready_check = None;
                self.phase = GameflowPhase::None;
                self.lobby = None;
                self.search_state = None;
                self.queue_started = None;
                self.lockfile_info = None;
                self.connection_status = reason;
            }
            LcuEvent::Connected(info) => {
                self.connected = true;
                self.connection_status = format!("Bağlı (:{})", info.port);
                self.lockfile_info = Some(info);
            }
            LcuEvent::ServiceSnapshot(env) => {
                // Defensive reset before applying authoritative snapshot so stale
                // state from any previous instance cannot leak across reconnects.
                self.lobby = None;
                self.search_state = None;
                self.ready_check = None;
                self.champ_select = None;
                self.aram_cards.clear();
                self.cards_requested = None;
                self.honor_ballot = None;
                self.end_of_game = None;
                self.selected_champion_id = None;
                self.selected_skin_id = 0;

                self.service_instance_id = Some(env.instance_id);
                self.service_revision = env.revision;

                let st = env.state;
                self.phase = st.phase;
                if let Some(ref lobby) = st.lobby {
                    let q = QueueId::from_i32(lobby.game_config.queue_id);
                    if q != QueueId::Custom {
                        self.selected_queue = q;
                    }
                }
                self.lobby = st.lobby;
                self.search_state = st.search_state;
                self.ready_check = st.ready_check;
                if !st.queues.is_empty() {
                    self.queues = Some(st.queues);
                }
                if !st.friends.is_empty() {
                    self.friends = st.friends;
                    self.friends_loaded = true;
                }
                self.rune_editor.lcu_pages = st.perk_pages;
                self.honor_ballot = st.honor_ballot;
                self.end_of_game = st.end_of_game;
                if let Some((_, _, cards)) = st.aram_cards {
                    self.aram_cards = cards;
                }
                if let Some(ref cs) = st.champ_select {
                    if let Some(local) = cs.local_player() {
                        if local.champion_id > 0 {
                            self.selected_champion_id = Some(local.champion_id);
                            self.selected_skin_id = local.selected_skin_id;
                        }
                    }
                }
                self.champ_select = st.champ_select;
                if self.phase == GameflowPhase::InProgress {
                    self.enter_in_progress_sleep();
                } else {
                    crate::memory::trim_working_set();
                }
            }
            LcuEvent::LoginSession(session) => {
                self.login_session = session;
            }
            LcuEvent::PatcherStatus(patcher) => {
                self.patcher_status = patcher;
            }
            LcuEvent::Queues(queues) => self.queues = Some(queues),
            LcuEvent::UxState(ux) => {
                self.ux_state = ux;
            }
            LcuEvent::GameflowPhase(phase) => {
                let prev = self.phase;
                self.phase = phase;
                if phase == GameflowPhase::Matchmaking {
                    self.queue_started
                        .get_or_insert_with(std::time::Instant::now);
                } else {
                    self.queue_started = None;
                    self.search_state = None;
                }
                if prev == GameflowPhase::ChampSelect && prev != phase {
                    self.champ_select = None;
                    self.aram_cards.clear();
                    self.cards_requested = None;
                    self.selected_champion_id = None;
                    self.selected_skin_id = 0;
                }
                if phase == GameflowPhase::InProgress {
                    self.enter_in_progress_sleep();
                } else if prev == GameflowPhase::InProgress && phase == GameflowPhase::PreEndOfGame {
                    self.honor_submitted = false;
                }
                if phase != GameflowPhase::ReadyCheck {
                    self.ready_check = None;
                }
                if phase != GameflowPhase::ChampSelect {
                    self.last_auto_pushed_champ_id = None;
                }
            }
            LcuEvent::Lobby(lobby) => {
                if let Some(ref l) = lobby {
                    let q = QueueId::from_i32(l.game_config.queue_id);
                    if q != QueueId::Custom {
                        self.selected_queue = q;
                    }
                    if let Some(ref local) = l.local_member {
                        if !local.first_position_preference.is_empty() {
                            self.first_position = PositionPref::from_lcu_str(&local.first_position_preference);
                        }
                        if !local.second_position_preference.is_empty() {
                            self.second_position = PositionPref::from_lcu_str(&local.second_position_preference);
                        }
                    }
                }
                self.lobby = lobby;
            }
            LcuEvent::SearchState(search) => {
                if let Some(sample) = search.as_ref().filter(|s| s.time_in_queue.is_finite()) {
                    let now = std::time::Instant::now();
                    let seconds = sample.time_in_queue.clamp(0.0, 86400.0);
                    if let Some(start) =
                        now.checked_sub(std::time::Duration::from_secs_f64(seconds))
                    {
                        self.queue_started =
                            Some(self.queue_started.map_or(start, |old| old.min(start)));
                    }
                }
                self.search_state = search;
            }
            LcuEvent::Friends(friends) => {
                self.friends = friends;
                self.friends_loaded = true;
                self.friends_unavailable = false;
            }
            LcuEvent::FriendsUnavailable => self.friends_unavailable = true,
            LcuEvent::ReadyCheck(rc) => {
                self.ready_check = rc;
            }
            LcuEvent::Champions(rows) => {
                for row in rows {
                    if !(1..=i32::MAX / 1000).contains(&row.id) || row.name.trim().is_empty() {
                        continue;
                    }
                    let search_key = fold_search_key(&row.name);
                    if let Some(entry) = self.catalog.champions.iter_mut().find(|c| c.id == row.id)
                    {
                        entry.name = row.name;
                        entry.search_key = search_key;
                    } else {
                        self.catalog.champions.push(ChampionEntry {
                            id: row.id,
                            name: row.name,
                            search_key,
                            roles: Vec::new(),
                            skins: vec![SkinEntry {
                                id: row.id * 1000,
                                name: "Klasik".into(),
                            }],
                            accent_rgb: [55, 78, 93],
                        });
                    }
                }
                self.catalog.champions.sort_by(|a, b| a.name.cmp(&b.name));
                self.refilter_champions();
            }
            LcuEvent::AramCards(game, action, cards) => {
                if self.champ_select.as_ref().and_then(|s| s.card_pick()) == Some((game, action)) {
                    self.aram_cards = cards;
                }
            }
            LcuEvent::ChampSelect(session) => {
                if self.champ_select.as_ref().and_then(|s| s.card_pick()) != session.as_ref().and_then(|s| s.card_pick()) {
                    self.aram_cards.clear();
                    self.cards_requested = None;
                }
                if self.champ_select.as_ref().map(|s| &s.timer) != session.as_ref().map(|s| &s.timer) {
                    self.champ_timer_updated = std::time::Instant::now();
                }
                if session.is_none() {
                    self.selected_champion_id = None;
                    self.selected_skin_id = 0;
                }
                if let Some(ref s) = session {
                    if let Some(local) = s.local_player() {
                        if local.spell1_id > 0 {
                            self.spell1_id = local.spell1_id;
                        }
                        if local.spell2_id > 0 {
                            self.spell2_id = local.spell2_id;
                        }
                        let previous = self
                            .champ_select
                            .as_ref()
                            .and_then(|cs| cs.local_player())
                            .map(|p| p.champion_id);
                        if (s.is_aram_session() || self.is_aram()) && previous != Some(local.champion_id) && local.champion_id > 0 {
                            let name = self.catalog.champion_name(local.champion_id);
                            self.rune_editor.for_champion(local.champion_id, name);
                        }
                        if s.is_aram_session() && local.champion_id == 0 {
                            self.selected_champion_id = None;
                            self.selected_skin_id = 0;
                        }
                        if local.champion_id > 0
                            && (s.bench_enabled
                                || previous != Some(local.champion_id)
                                || self.selected_champion_id.is_none())
                        {
                            self.selected_champion_id = Some(local.champion_id);
                            self.selected_skin_id = if local.selected_skin_id > 0
                                && local.selected_skin_id / 1000 == local.champion_id
                            {
                                local.selected_skin_id
                            } else {
                                local.champion_id * 1000
                            };
                        } else if local.selected_skin_id > 0
                            && self.selected_champion_id == Some(local.champion_id)
                        {
                            self.selected_skin_id = local.selected_skin_id;
                        }
                    }
                    let locked_pick_champ = s.actions.iter().flatten().find_map(|a| {
                        if a.actor_cell_id == s.local_player_cell_id
                            && a.completed
                            && a.action_type.eq_ignore_ascii_case("pick")
                            && a.champion_id > 0
                        {
                            Some(a.champion_id)
                        } else {
                            None
                        }
                    });
                    if let Some(cid) = locked_pick_champ.filter(|&id| !s.is_aram_session()
                        || s.local_player().is_some_and(|p| p.champion_id == id)) {
                        self.auto_push_default_runes_for(cid);
                    }
                }
                self.champ_select = session;
            }
            LcuEvent::ChatMessage(msg) => {
                self.chat_messages.push(msg);
                if self.chat_messages.len() > 200 {
                    let excess = self.chat_messages.len() - 200;
                    self.chat_messages.drain(0..excess);
                }
            }
            LcuEvent::ChatHistory(msgs) => {
                self.chat_messages = if msgs.len() > 200 {
                    let mut msgs = msgs;
                    msgs.split_off(msgs.len() - 200)
                } else {
                    msgs
                };
            }
            LcuEvent::PerkPages(pages) => {
                self.rune_editor.lcu_pages = pages;
            }
            LcuEvent::HonorBallot(ballot) => {
                self.honor_ballot = ballot;
                self.honor_submitted = false;
            }
            LcuEvent::EndOfGame(stats) => {
                self.end_of_game = stats;
            }
            LcuEvent::Toast { is_error, message } => {
                self.toast = Some((is_error, message));
            }
            LcuEvent::ExitCompleted(_action) => {
                self.exit_requested = true;
                self.show_exit_modal = false;
            }
        }
    }

    /// Release GPU Micro-Atlas texture handle and shrink transient buffers on `InProgress`.
    pub fn enter_in_progress_sleep(&mut self) {
        self.atlas_uvs.clear();
        self.atlas_uvs.shrink_to_fit();
        if self.chat_messages.capacity() > 64 {
            self.chat_messages.shrink_to_fit();
        }
        if self.atlas_texture.is_some() {
            log::info!("InProgress: dropping Micro-Atlas texture handle for zero-resource sleep");
            self.atlas_texture = None;
        }
        crate::memory::trim_working_set();
    }

    /// Lazily load or build the single `512x512` `RGBA8` Micro-Atlas texture (`32x32` tiles)
    /// via `unslop_data::MicroAtlas`, immediately dropping the CPU pixel buffer after GPU upload.
    pub fn ensure_atlas_loaded(&mut self, ctx: &egui::Context) {
        if !self.show_champion_picker() || self.atlas_texture.is_some() {
            return;
        }

        let static_data = StaticGameData::embedded();
        let patch_dir = cache_dir().join(&static_data.patch);
        let mut atlas = MicroAtlas::load_or_build(&static_data, &patch_dir);

        self.atlas_uvs.clear();
        for champ in &static_data.champions {
            if let Some(uv) = atlas.uv_for_champion(champ.id) {
                self.atlas_uvs.insert(
                    champ.id,
                    AtlasUvRect {
                        rect: Rect::from_min_max(Pos2::new(uv.u0, uv.v0), Pos2::new(uv.u1, uv.v1)),
                    },
                );
            }
        }

        if let Some(pixels) = atlas.take_pixels() {
            let image = ColorImage::from_rgba_unmultiplied([ATLAS_SIZE, ATLAS_SIZE], &pixels);
            drop(pixels); // Free CPU-side 1.0 MB pixel buffer immediately
            let handle = ctx.load_texture("micro_atlas", image, TextureOptions::LINEAR);
            self.atlas_texture = Some(handle);
        }
    }

    pub fn is_aram(&self) -> bool {
        let id = self.selected_queue.as_i32();
        matches!(id, 450 | 2400)
            || self.champ_select.as_ref().is_some_and(|s| s.is_aram_session())
            || self.queues.as_deref().is_some_and(|queues| queues.iter().any(|q| {
                q.id == id && (q.game_mode.eq_ignore_ascii_case("ARAM")
                    || q.game_mode.eq_ignore_ascii_case("KIWI"))
            }))
    }

    pub fn show_champion_picker(&self) -> bool {
        self.phase == GameflowPhase::ChampSelect && self.champ_select.is_some() && !self.is_aram()
    }

    pub fn queue_elapsed(&self) -> u64 {
        self.queue_started
            .map_or(0, |start| start.elapsed().as_secs())
    }

    /// Recompute `filtered_champ_indices` reusing the existing `Vec<usize>` buffer.
    pub fn refilter_champions(&mut self) {
        self.folded_query = fold_turkish(&self.search_query);
        self.filtered_champ_indices.clear();
        for (idx, champ) in self.catalog.champions.iter().enumerate() {
            // The local catalog includes duplicate, mode-specific variants.
            if champ.id >= 60000 && self.catalog.champion_by_id(champ.id - 60000).is_some() {
                continue;
            }
            if self.role_filter != RoleFilter::All && !champ.roles.contains(&self.role_filter) {
                continue;
            }
            if !self.folded_query.is_empty() && !champ.search_key.contains(&self.folded_query) {
                continue;
            }
            self.filtered_champ_indices.push(idx);
        }
    }

    /// Helper for UI to get whether an icon is currently selected/highlighted.
    pub fn selected_champion_skins(&self) -> &[SkinEntry] {
        self.selected_champion_id
            .and_then(|id| self.catalog.champion_by_id(id))
            .map(|c| c.skins.as_slice())
            .unwrap_or(&[])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turkish_folding_normalizes_all_diacritics_and_punctuation() {
        assert_eq!(fold_turkish("Kai'Sa"), "kaisa");
        assert_eq!(fold_turkish("ŞİĞÜÖÇ şığüöç I"), "siguocsiguoci");
        assert_eq!(fold_turkish("Jarvan IV"), "jarvaniv");
    }

    #[test]
    fn champion_search_uses_folded_query_and_role_filter() {
        let mut state = AppState::new(None, None, None);
        state.search_query = "kaisa".to_string();
        state.refilter_champions();
        assert_eq!(state.filtered_champ_indices.len(), 1);
        assert_eq!(
            state.catalog.champions[state.filtered_champ_indices[0]].name,
            "Kai'Sa"
        );

        state.search_query = "".to_string();
        state.role_filter = RoleFilter::Utility;
        state.refilter_champions();
        assert!(state.filtered_champ_indices.len() >= 4);
        assert!(state
            .filtered_champ_indices
            .iter()
            .all(|&i| state.catalog.champions[i].roles.contains(&RoleFilter::Utility)));
    }

    #[test]
    fn only_active_cards_pin_and_manual_open_releases_them() {
        let mut state = AppState::new(None, None, None);
        state.auto_kill_ux = true;
        state.champ_select = Some(ChampSelectSessionDto {
            queue_id: 2400,
            my_team: vec![Default::default()],
            actions: vec![vec![unslop_proto::ChampSelectActionDto {
                is_in_progress: true,
                action_type: "pick".into(),
                ..Default::default()
            }]],
            ..Default::default()
        });
        assert!(!state.pin_cards());
        state.phase = GameflowPhase::ChampSelect;
        assert!(state.pin_cards());
        state.send_command(LcuCommand::LaunchUx);
        assert!(!state.pin_cards());
        state.send_command(LcuCommand::KillUx);
        assert!(state.pin_cards());
        state.champ_select.as_mut().unwrap().my_team[0].champion_id = 63;
        assert!(!state.pin_cards());
    }

    #[test]
    fn auto_accept_defaults_off() {
        let state = AppState::new(None, None, None);
        assert!(!state.auto_accept);
        assert!(!state.auto_kill_ux);
    }

    #[test]
    fn window_fallback_is_limited_to_live_ready_and_selection() {
        let mut state = AppState::new(None, None, None);
        state.connected = true;
        state.auto_kill_ux = true;
        state.phase = GameflowPhase::ReadyCheck;
        state.login_session.state = "SUCCEEDED".into();
        state.patcher_status.is_up_to_date = true;
        state.lockfile_info = Some(LockfileInfo::parse("LeagueClient:1:12345:mock-test:https").unwrap());
        assert!(!state.watch_ux_window());
        state.lockfile_info.as_mut().unwrap().token = "fixture".into();
        assert!(state.watch_ux_window());
        state.phase = GameflowPhase::ChampSelect;
        assert!(state.watch_ux_window());
        state.send_command(LcuCommand::LaunchUx);
        assert!(!state.watch_ux_window());
        state.send_command(LcuCommand::KillUx);
        state.phase = GameflowPhase::InProgress;
        assert!(!state.watch_ux_window());
        state.phase = GameflowPhase::ReadyCheck;
        state.auto_kill_ux = false;
        assert!(!state.watch_ux_window());
    }

    #[test]
    fn kill_ux_guard_requires_login_and_idle_patcher() {
        let mut state = AppState::new(None, None, None);
        assert!(!state.can_kill_ux());

        state.login_session.state = "SUCCEEDED".to_string();
        assert!(!state.can_kill_ux());

        state.patcher_status.is_up_to_date = true;
        assert!(state.can_kill_ux());
    }

    #[test]
    fn live_roster_and_bench_updates_follow_the_local_cell() {
        use unslop_proto::{BenchChampionDto, ChampionSummary, ChampSelectPlayerDto};
        let mut state = AppState::new(None, None, None);
        state.apply_event(LcuEvent::Champions(vec![
            ChampionSummary { id: 63, name: "Brand".into(), ..Default::default() },
            ChampionSummary { id: 60063, name: "Brand".into(), ..Default::default() },
            ChampionSummary { id: 0, name: "None".into(), ..Default::default() }
        ]));
        state.search_query = "brand".into();
        state.refilter_champions();
        assert_eq!(state.filtered_champ_indices.len(), 1);
        assert_eq!(state.catalog.champion_name(60063), "Brand");
        let mut session = ChampSelectSessionDto {
            bench_enabled: true,
            my_team: vec![ChampSelectPlayerDto { champion_id: 157, ..Default::default() }],
            bench_champions: vec![BenchChampionDto { champion_id: 60063, ..Default::default() }],
            ..Default::default()
        };
        state.apply_event(LcuEvent::ChampSelect(Some(session.clone())));
        assert!(state.champ_select.as_ref().unwrap().can_swap_bench(60063));
        session.my_team[0].champion_id = 60063;
        session.bench_champions[0].champion_id = 157;
        state.apply_event(LcuEvent::ChampSelect(Some(session)));
        assert_eq!(state.selected_champion_id, Some(60063));
        assert!(!state.champ_select.as_ref().unwrap().can_swap_bench(60063));
    }

    #[test]
    fn aram_never_opens_the_picker_even_when_the_bench_is_empty() {
        let mut state = AppState::new(None, None, None);
        state.phase = GameflowPhase::ChampSelect;
        assert!(!state.show_champion_picker());
        state.champ_select = Some(ChampSelectSessionDto::default());
        assert!(state.show_champion_picker());
        for id in [450, 2400] {
            state.selected_queue = QueueId::from_i32(id);
            assert!(!state.show_champion_picker());
            state.ensure_atlas_loaded(&egui::Context::default());
            assert!(state.atlas_texture.is_none() && state.atlas_uvs.is_empty());
        }
        state.selected_queue = QueueId::from_i32(999);
        state.queues = Some(vec![unslop_proto::QueueDto {
            id: 999, game_mode: "KIWI".into(), ..Default::default()
        }]);
        assert!(!state.show_champion_picker());
        state.queues = None;
        state.champ_select.as_mut().unwrap().bench_enabled = true;
        assert!(!state.show_champion_picker());
        state.champ_select.as_mut().unwrap().bench_enabled = false;
        assert!(state.show_champion_picker());
    }

    #[test]
    fn queue_time_never_resets_on_partial_updates() {
        let mut state = AppState::new(None, None, None);
        state.apply_event(LcuEvent::GameflowPhase(GameflowPhase::Matchmaking));
        state.apply_event(LcuEvent::SearchState(Some(SearchStateDto {
            time_in_queue: 41.0,
            ..Default::default()
        })));
        state.apply_event(LcuEvent::SearchState(Some(SearchStateDto::default())));
        assert!(state.queue_elapsed() >= 41);
        state.apply_event(LcuEvent::GameflowPhase(GameflowPhase::Lobby));
        assert_eq!(state.queue_elapsed(), 0);
        assert!(state.search_state.is_none());
    }
}
