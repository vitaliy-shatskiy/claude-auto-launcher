//! The launch screen's row names. Exports `RowName`.

use super::CONFIG_ROWS;

/// The rows of the launch screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RowName {
    Account,
    Remote,
    /// projectScreen onDemand only: what the launch does; never remembered.
    Action,
    Model,
    Effort,
    Permission,
    /// Claude Code's experimental Code Mode: an env var for the child, never an argument.
    CodeMode,
    Mode,
    /// A plugin's row: the index over every plugin row in config order (`plugins::Plugins`).
    Plugin(u16),
}

impl RowName {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Account => "Account",
            Self::Remote => "Remote",
            Self::Action => "Action",
            Self::Model => "Model",
            Self::Effort => "Effort",
            Self::Permission => "Permission",
            Self::CodeMode => "CodeMode",
            Self::Mode => "Mode",
            Self::Plugin(_) => "Plugin",
        }
    }

    /// The row's name in config, the launcher API's JSON and messages: `as_str` lower-cased (`codemode`).
    pub fn key(self) -> String {
        self.as_str().to_ascii_lowercase()
    }

    /// A built-in row by its name, any case; plugin rows have no name here.
    pub fn parse(s: &str) -> Option<Self> {
        CONFIG_ROWS
            .into_iter()
            .chain([Self::Action])
            .find(|r| r.as_str().eq_ignore_ascii_case(s))
    }

    /// A row an older release had, which an old config or prefs file may still name: read past
    /// without a warning. `advisor`: Claude Code's advisor is deprecated, off for subscriptions
    /// from 05.01.2027.
    pub fn is_retired(name: &str) -> bool {
        ["advisor"].iter().any(|r| r.eq_ignore_ascii_case(name))
    }
}
