//! Pure safety state machine and rune page sync target selection.

use serde_json::{json, Value};
use unslop_proto::{
    GameflowPhase, LoginSessionDto, PatcherStatusDto, PerkPageDto, ReadyCheckDto, RuneTemplate,
    UxState, UNSLOP_RUNE_PAGE_NAME,
};

/// Cached client lifecycle state used to enforce safety guards before issuing
/// `kill-ux`, `quit`, or auto-accept commands.
#[derive(Debug, Clone)]
pub struct SafetyState {
    pub login: LoginSessionDto,
    pub patcher: PatcherStatusDto,
    pub gameflow: GameflowPhase,
    pub ux_state: UxState,
    pub auto_kill_ux: bool,
    pub auto_accept: bool,
    /// Prevents spamming `POST /riotclient/kill-ux` on repeated session/patcher updates.
    pub auto_kill_attempted: bool,
    /// Prevents spamming `POST /lol-matchmaking/v1/ready-check/accept` within the same check.
    pub ready_check_accept_sent: bool,
}

impl Default for SafetyState {
    fn default() -> Self {
        Self {
            login: LoginSessionDto::default(),
            patcher: PatcherStatusDto::default(),
            gameflow: GameflowPhase::None,
            ux_state: UxState::Unknown,
            auto_kill_ux: true,
            auto_accept: false,
            auto_kill_attempted: false,
            ready_check_accept_sent: false,
        }
    }
}

impl SafetyState {
    /// Reset transient per-connection flags on reconnect.
    pub fn reset_connection_state(&mut self) {
        self.login = LoginSessionDto::default();
        self.patcher = PatcherStatusDto::default();
        self.gameflow = GameflowPhase::None;
        self.ux_state = UxState::Unknown;
        self.auto_kill_attempted = false;
        self.ready_check_accept_sent = false;
    }

    /// Precondition check for `POST /riotclient/kill-ux`:
    /// login MUST be `SUCCEEDED` AND patcher MUST be idle.
    pub fn can_kill_ux(&self) -> Result<(), &'static str> {
        if !self.login.is_succeeded() {
            return Err("Giriş tamamlanmadan UX kapatılamaz (login != SUCCEEDED).");
        }
        if !self.patcher.is_idle() {
            return Err("Yama/güncelleme devam ederken UX kapatılamaz.");
        }
        Ok(())
    }

    /// Whether automatic `kill-ux` should fire right now.
    pub fn should_auto_kill_ux(&self) -> bool {
        self.auto_kill_ux
            && !self.auto_kill_attempted
            && self.ux_state != UxState::Killed
            && self.can_kill_ux().is_ok()
    }

    /// Precondition check for `POST /process-control/v1/process/quit`:
    /// strictly forbidden during `GameStart`, `InProgress`, and `Reconnect`.
    pub fn can_quit_league(&self) -> Result<(), &'static str> {
        if self.gameflow.is_quit_locked() {
            return Err("Aktif maç sırasında LeagueClient kapatılamaz.");
        }
        Ok(())
    }

    /// Evaluate whether auto-accept should send `POST /lol-matchmaking/v1/ready-check/accept`.
    /// Updates `ready_check_accept_sent` to avoid duplicate requests during one check.
    pub fn evaluate_auto_accept(&mut self, rc: &ReadyCheckDto) -> bool {
        let in_progress = rc.state.eq_ignore_ascii_case("InProgress");
        if !in_progress {
            self.ready_check_accept_sent = false;
            return false;
        }
        if self.auto_accept
            && !self.ready_check_accept_sent
            && rc.player_response.eq_ignore_ascii_case("None")
        {
            self.ready_check_accept_sent = true;
            true
        } else {
            false
        }
    }
}

/// Select the single editable rune page managed by `unslop-lcu`:
/// 1. Existing editable, non-temporary page named `[Unslop]`.
/// 2. Otherwise the first editable, non-temporary page.
/// 3. Otherwise `None` (caller should `POST /lol-perks/v1/pages`).
pub fn select_rune_page_target(pages: &[PerkPageDto]) -> Option<i64> {
    if let Some(page) = pages
        .iter()
        .find(|p| p.name == UNSLOP_RUNE_PAGE_NAME && p.is_editable && !p.is_temporary)
    {
        return Some(page.id);
    }
    pages
        .iter()
        .find(|p| p.is_editable && !p.is_temporary)
        .map(|p| p.id)
}

/// Build the LCU JSON payload for `PUT`/`POST /lol-perks/v1/pages`.
pub fn build_rune_page_payload(template: &RuneTemplate) -> Value {
    json!({
        "name": UNSLOP_RUNE_PAGE_NAME,
        "primaryStyleId": template.primary_style_id,
        "subStyleId": template.sub_style_id,
        "selectedPerkIds": template.selected_perk_ids,
        "current": true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn succeeded_login() -> LoginSessionDto {
        LoginSessionDto {
            state: "SUCCEEDED".to_string(),
            ..Default::default()
        }
    }

    fn idle_patcher() -> PatcherStatusDto {
        PatcherStatusDto {
            is_up_to_date: true,
            ..Default::default()
        }
    }

    #[test]
    fn kill_ux_requires_succeeded_login_and_idle_patcher() {
        let mut s = SafetyState::default();
        assert!(s.can_kill_ux().is_err());
        assert!(!s.should_auto_kill_ux());

        // Login succeeded, patcher still updating -> blocked.
        s.login = succeeded_login();
        assert!(s.can_kill_ux().is_err());
        assert!(!s.should_auto_kill_ux());

        // Both ready -> allowed.
        s.patcher = idle_patcher();
        assert!(s.can_kill_ux().is_ok());
        assert!(s.should_auto_kill_ux());

        // Auto kill disabled -> manual still OK, auto suppressed.
        s.auto_kill_ux = false;
        assert!(s.can_kill_ux().is_ok());
        assert!(!s.should_auto_kill_ux());

        // Re-enable, but mark already attempted -> auto suppressed.
        s.auto_kill_ux = true;
        s.auto_kill_attempted = true;
        assert!(!s.should_auto_kill_ux());
    }

    #[test]
    fn quit_league_locked_during_active_match_phases() {
        let mut s = SafetyState::default();
        for phase in [
            GameflowPhase::GameStart,
            GameflowPhase::InProgress,
            GameflowPhase::Reconnect,
        ] {
            s.gameflow = phase;
            assert!(s.can_quit_league().is_err(), "{phase:?} must lock quit");
        }
        for phase in [
            GameflowPhase::None,
            GameflowPhase::Lobby,
            GameflowPhase::Matchmaking,
            GameflowPhase::ReadyCheck,
            GameflowPhase::ChampSelect,
            GameflowPhase::EndOfGame,
        ] {
            s.gameflow = phase;
            assert!(s.can_quit_league().is_ok(), "{phase:?} must allow quit");
        }
    }

    #[test]
    fn auto_accept_fires_once_per_ready_check() {
        let mut s = SafetyState::default();
        s.auto_accept = true;
        let rc = ReadyCheckDto {
            state: "InProgress".to_string(),
            player_response: "None".to_string(),
            timer: 10.0,
            decliner_ids: vec![],
        };
        assert!(s.evaluate_auto_accept(&rc));
        assert!(!s.evaluate_auto_accept(&rc));

        let declined = ReadyCheckDto {
            state: "EveryoneReady".to_string(),
            player_response: "Accepted".to_string(),
            ..Default::default()
        };
        assert!(!s.evaluate_auto_accept(&declined));
        // Next ready check triggers again.
        assert!(s.evaluate_auto_accept(&rc));
    }

    #[test]
    fn select_rune_page_prefers_unslop_then_first_editable() {
        let pages = vec![
            PerkPageDto {
                id: 1,
                name: "Riot Preset".to_string(),
                is_editable: false,
                is_temporary: false,
                ..Default::default()
            },
            PerkPageDto {
                id: 2,
                name: "Temp".to_string(),
                is_editable: true,
                is_temporary: true,
                ..Default::default()
            },
            PerkPageDto {
                id: 3,
                name: "Custom 1".to_string(),
                is_editable: true,
                is_temporary: false,
                ..Default::default()
            },
            PerkPageDto {
                id: 4,
                name: UNSLOP_RUNE_PAGE_NAME.to_string(),
                is_editable: true,
                is_temporary: false,
                ..Default::default()
            },
        ];
        assert_eq!(select_rune_page_target(&pages), Some(4));

        // Without [Unslop], picks first editable non-temporary.
        let without_unslop = pages[..3].to_vec();
        assert_eq!(select_rune_page_target(&without_unslop), Some(3));

        // Only preset/temporary -> None.
        let only_presets = pages[..2].to_vec();
        assert_eq!(select_rune_page_target(&only_presets), None);
    }

    #[test]
    fn manual_launch_ux_blocks_auto_re_kill() {
        let mut s = SafetyState::default();
        s.login.state = "SUCCEEDED".to_string();
        s.patcher.is_up_to_date = true;
        s.ux_state = UxState::Running;
        assert!(s.should_auto_kill_ux());

        // Simulate user clicking "Mağaza/Ganimet Aç" (LaunchUx).
        s.ux_state = UxState::Running;
        s.auto_kill_attempted = true;
        assert!(!s.should_auto_kill_ux());
    }

    #[test]
    fn build_rune_page_payload_uses_unslop_name() {
        let tmpl = RuneTemplate::default();
        let payload = build_rune_page_payload(&tmpl);
        assert_eq!(payload["name"], UNSLOP_RUNE_PAGE_NAME);
        assert_eq!(payload["primaryStyleId"], tmpl.primary_style_id);
        assert_eq!(payload["subStyleId"], tmpl.sub_style_id);
        assert_eq!(payload["selectedPerkIds"].as_array().unwrap().len(), 9);
        assert_eq!(payload["current"], true);
    }
}
