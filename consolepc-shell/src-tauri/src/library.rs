//! The combined game library: Steam plus Ubisoft Connect.

use std::path::PathBuf;

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Steam,
    Ubisoft,
}

#[derive(Debug, Clone)]
pub struct Game {
    /// "steam:620" or "ubisoft:4923".
    pub id: String,
    pub source: Source,
    /// Steam app id or Ubisoft install id.
    pub native_id: String,
    pub title: String,
    pub install_dir: Option<PathBuf>,
    /// Unix time, 0 when unknown.
    pub last_played: u64,
}

/// What the UI gets.
#[derive(Debug, Clone, Serialize)]
pub struct GameDto {
    pub id: String,
    pub source: Source,
    pub native_id: String,
    pub title: String,
    pub last_played: u64,
}

impl From<&Game> for GameDto {
    fn from(g: &Game) -> Self {
        Self {
            id: g.id.clone(),
            source: g.source,
            native_id: g.native_id.clone(),
            title: g.title.clone(),
            last_played: g.last_played,
        }
    }
}

/// Scan both launchers. Recently played first, then A–Z.
pub fn scan(include_ubisoft: bool) -> Vec<Game> {
    let mut games = crate::steam::installed_games();
    if include_ubisoft {
        games.extend(crate::ubisoft::installed_games());
    }
    games.sort_by(|a, b| {
        b.last_played
            .cmp(&a.last_played)
            .then_with(|| sort_key(&a.title).cmp(&sort_key(&b.title)))
    });
    games
}

fn sort_key(title: &str) -> String {
    let t = title.to_lowercase();
    t.strip_prefix("the ").map(str::to_string).unwrap_or(t)
}

pub fn launch_url(game: &Game) -> String {
    match game.source {
        Source::Steam => crate::steam::launch_url(&game.native_id),
        Source::Ubisoft => crate::ubisoft::launch_url(&game.native_id),
    }
}
