//! System state machine.
//!
//! The daemon is always in exactly one of three states. The state decides
//! where controller input goes; transitions are the only way it changes.

/// A game the shell launched and the daemon is now guarding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameSession {
    /// PID of the game's process, as reported by the shell.
    pub pid: u32,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SystemState {
    /// ConsolePC is in front. Input becomes navigation events for it.
    /// `suspended_game` is set when the user pressed Guide mid-game, so the
    /// shell can offer "Resume" / "Quit game".
    Shell { suspended_game: Option<GameSession> },

    /// The user is driving the Windows desktop. Input becomes mouse and
    /// keyboard, or navigation for ConsolePC's on-screen keyboard while
    /// `keyboard` is open.
    Desktop { keyboard: bool },

    /// A game owns the controller. Input is left alone, except for the
    /// Guide button and the force-close chord, which the daemon always handles.
    InGame(GameSession),
}

/// Where controller input should go in the current state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputRoute {
    /// Navigation events for the shell (its main screen or its keyboard).
    ShellNav,
    PointerEmulation,
    Passthrough,
}

/// Everything that can change the state.
#[derive(Debug, Clone)]
pub enum Transition {
    /// Guide tapped: bring the shell to the front from anywhere.
    GuidePressed,
    /// The shell launched a game and has told us its process.
    GameLaunched(GameSession),
    /// The user chose "Resume" in the shell.
    ResumeGame,
    /// Desktop mode on (shell menu, or Guide + Back).
    EnterDesktop,
    /// Desktop mode off (Guide + Back while on the desktop).
    LeaveDesktop,
    /// Triangle / Y on the desktop.
    ToggleKeyboard,
    CloseKeyboard,
    /// The game's process ended on its own.
    GameExited,
    /// Force-close ended the game.
    GameKilled,
}

impl Default for SystemState {
    fn default() -> Self {
        SystemState::Shell { suspended_game: None }
    }
}

impl SystemState {
    pub fn input_route(&self) -> InputRoute {
        match self {
            SystemState::Shell { .. } => InputRoute::ShellNav,
            SystemState::Desktop { keyboard: true } => InputRoute::ShellNav,
            SystemState::Desktop { keyboard: false } => InputRoute::PointerEmulation,
            SystemState::InGame(_) => InputRoute::Passthrough,
        }
    }

    /// The protocol name for the mode: "shell", "desktop" or "in_game".
    pub fn mode_name(&self) -> &'static str {
        match self {
            SystemState::Shell { .. } => "shell",
            SystemState::Desktop { .. } => "desktop",
            SystemState::InGame(_) => "in_game",
        }
    }

    pub fn keyboard_open(&self) -> bool {
        matches!(self, SystemState::Desktop { keyboard: true })
    }

    /// The game that is still running, whether in front or behind the shell.
    pub fn active_game(&self) -> Option<&GameSession> {
        match self {
            SystemState::InGame(g) => Some(g),
            SystemState::Shell { suspended_game } => suspended_game.as_ref(),
            SystemState::Desktop { .. } => None,
        }
    }

    /// Pure transition function. Invalid combinations leave the state as is,
    /// so a stray message can never put the daemon somewhere undefined.
    pub fn apply(self, t: Transition) -> SystemState {
        use SystemState::*;
        use Transition::*;

        match (self, t) {
            // Guide always returns home, remembering any running game.
            (InGame(g), GuidePressed) => Shell { suspended_game: Some(g) },
            (Desktop { .. }, GuidePressed) => Shell { suspended_game: None },
            (s @ Shell { .. }, GuidePressed) => s,

            (_, GameLaunched(g)) => InGame(g),

            (Shell { suspended_game: Some(g) }, ResumeGame) => InGame(g),

            // Desktop mode only with no game running, to keep it simple.
            (Shell { suspended_game: None }, EnterDesktop) => Desktop { keyboard: false },
            (Desktop { .. }, LeaveDesktop) => Shell { suspended_game: None },

            (Desktop { keyboard }, ToggleKeyboard) => Desktop { keyboard: !keyboard },
            (Desktop { .. }, CloseKeyboard) => Desktop { keyboard: false },

            (InGame(_), GameExited | GameKilled) => Shell { suspended_game: None },
            (Shell { suspended_game: Some(_) }, GameExited | GameKilled) => {
                Shell { suspended_game: None }
            }

            (s, _) => s,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> GameSession {
        GameSession { pid: 42, title: "Test".into() }
    }

    #[test]
    fn guide_mid_game_suspends_then_resumes() {
        let s = SystemState::default()
            .apply(Transition::GameLaunched(game()))
            .apply(Transition::GuidePressed);
        assert_eq!(s, SystemState::Shell { suspended_game: Some(game()) });
        assert_eq!(s.apply(Transition::ResumeGame), SystemState::InGame(game()));
    }

    #[test]
    fn kill_returns_to_clean_shell() {
        let s = SystemState::InGame(game()).apply(Transition::GameKilled);
        assert_eq!(s, SystemState::default());
    }

    #[test]
    fn desktop_blocked_while_game_suspended() {
        let s = SystemState::Shell { suspended_game: Some(game()) };
        assert_eq!(s.clone().apply(Transition::EnterDesktop), s);
    }

    #[test]
    fn keyboard_toggles_only_on_desktop() {
        let s = SystemState::default().apply(Transition::EnterDesktop);
        let s = s.apply(Transition::ToggleKeyboard);
        assert!(s.keyboard_open());
        assert_eq!(s.input_route(), InputRoute::ShellNav);
        let s = s.apply(Transition::ToggleKeyboard);
        assert_eq!(s.input_route(), InputRoute::PointerEmulation);
        assert_eq!(
            SystemState::default().apply(Transition::ToggleKeyboard),
            SystemState::default()
        );
    }

    #[test]
    fn guide_closes_keyboard_and_desktop() {
        let s = SystemState::Desktop { keyboard: true }.apply(Transition::GuidePressed);
        assert_eq!(s, SystemState::default());
    }

    #[test]
    fn routes() {
        assert_eq!(SystemState::default().input_route(), InputRoute::ShellNav);
        assert_eq!(
            SystemState::Desktop { keyboard: false }.input_route(),
            InputRoute::PointerEmulation
        );
        assert_eq!(SystemState::InGame(game()).input_route(), InputRoute::Passthrough);
    }
}
