//! The launch screen's row names. Exports `RowName`.

/// The rows of the launch screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RowName {
    Account,
    Remote,
    /// projectScreen onDemand only: what the launch does; never remembered.
    Action,
    Model,
    Effort,
    Advisor,
    Permission,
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
            Self::Advisor => "Advisor",
            Self::Permission => "Permission",
            Self::Mode => "Mode",
            Self::Plugin(_) => "Plugin",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        [
            Self::Account,
            Self::Remote,
            Self::Action,
            Self::Model,
            Self::Effort,
            Self::Advisor,
            Self::Permission,
            Self::Mode,
        ]
        .into_iter()
        .find(|r| r.as_str().eq_ignore_ascii_case(s))
    }
}
