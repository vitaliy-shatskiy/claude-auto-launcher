//! The launch modes and the claude arguments a launch state produces. Pure.

use super::options::{default_model_key, default_model_unavailable};
use super::{LaunchState, Roster, RowName, UNAVAILABLE_DEFAULT_ADVISOR};
use crate::types::ChildEnv;
use std::str::FromStr;

/// One launch mode: the project screen's action field values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LaunchMode {
    pub name: &'static str,
    pub hotkey: Option<char>,
    pub flag: &'static str,
    pub attaches_newest: bool,
    pub picks_session: bool,
    /// Why the mode cannot launch through crc; empty when it can.
    pub remote_off: &'static str,
}

const CANNOT_ATTACH: &str = "crc births a new session, it cannot attach to an existing one";

pub const LAUNCH_MODES: [LaunchMode; 4] = [
    LaunchMode {
        name: "new",
        hotkey: None,
        flag: "",
        attaches_newest: false,
        picks_session: false,
        remote_off: "",
    },
    LaunchMode {
        name: "continue",
        hotkey: Some('c'),
        flag: "-c",
        attaches_newest: true,
        picks_session: false,
        remote_off: CANNOT_ATTACH,
    },
    LaunchMode {
        name: "resume",
        hotkey: Some('r'),
        flag: "--resume",
        attaches_newest: false,
        picks_session: true,
        remote_off: CANNOT_ATTACH,
    },
    LaunchMode {
        name: "worktree",
        hotkey: Some('t'),
        flag: "-w",
        attaches_newest: false,
        picks_session: false,
        remote_off: "a worktree launch is not routed through crc (unverified interaction)",
    },
];

/// Keys the project screen keeps for itself: a mode hotkey on one would replace it.
pub const PROJECT_SCREEN_OWN_KEYS: [char; 7] = ['/', 'w', 'a', 's', 'd', 'h', 'v'];

/// Case-insensitive, like the switch it replaced.
pub fn launch_mode(name: &str) -> Option<&'static LaunchMode> {
    LAUNCH_MODES.iter().find(|m| m.name.eq_ignore_ascii_case(name))
}

/// Every hotkey clash, one line each.
pub fn launch_mode_table_errors(modes: &[LaunchMode], reserved: &[char]) -> Vec<String> {
    let mut errors = Vec::new();
    let mut seen: Vec<(char, &str)> = Vec::new();
    for m in modes {
        let Some(k) = m.hotkey else { continue };
        if reserved.contains(&k) {
            errors.push(format!(
                "mode '{}': hotkey '{k}' is a project-screen key (/ filter, w/s move, a/d action, h hide, v hidden)",
                m.name
            ));
        }
        if let Some((_, owner)) = seen.iter().find(|(c, _)| *c == k) {
            errors.push(format!("mode '{}': hotkey '{k}' is already mode '{owner}'s", m.name));
        } else {
            seen.push((k, m.name));
        }
    }
    errors
}

/// The variable the code mode row drives.
pub const CODE_MODE_ENV: &str = "CLAUDE_CODE_EXPERIMENTAL_CODE_MODE";

/// The code mode row's value, parsed where it reaches the child's environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CodeMode {
    /// The variable is left alone, so an inherited value passes through.
    Default,
    On,
    Off,
}

/// A code mode value none of the row's.
#[derive(Debug)]
struct UnknownCodeMode;

impl FromStr for CodeMode {
    type Err = UnknownCodeMode;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_ascii_lowercase().as_str() {
            "default" => Ok(Self::Default),
            "on" => Ok(Self::On),
            "off" => Ok(Self::Off),
            _ => Err(UnknownCodeMode),
        }
    }
}

/// The code mode row's effect on the child. An unknown value acts as `default`: prefs already drop
/// one, so only a hand-built state can carry it.
fn apply_code_mode(state: &LaunchState, child: &mut ChildEnv) {
    let value = match state.get(RowName::CodeMode).parse() {
        Ok(CodeMode::On) => "1",
        Ok(CodeMode::Off) => "0",
        Ok(CodeMode::Default) | Err(UnknownCodeMode) => return,
    };
    child.set(CODE_MODE_ENV, value);
}

/// The rows that reach the child as environment, never as arguments: advisor `off` and code mode.
pub fn apply_child_env(state: &LaunchState, child: &mut ChildEnv) {
    if state.get(RowName::Advisor).eq_ignore_ascii_case("off") {
        child.set("CLAUDE_CODE_DISABLE_ADVISOR_TOOL", "1");
    }
    apply_code_mode(state, child);
}

/// A default state yields only `--model`: the model row has no `default`, so `settings_model`
/// (the raw `settings.json` `model`) resolves to a row key, the pin when the account lacks its family,
/// or passes verbatim when it is no family alias;
/// `default_advisor` (the raw `advisorModel`) gets the same pin on the advisor row.
pub fn launch_args(
    roster: &Roster,
    state: &LaunchState,
    resume_id: Option<&str>,
    fork: bool,
    available: Option<&[String]>,
    settings_model: &str,
    default_advisor: &str,
) -> Vec<String> {
    let mut a = Vec::new();
    // A hidden model row pinned by `hiddenValues` passes its value as a shown one would; a
    // `default` the snap has not reached (a hidden row) resolves as the snap would.
    let model_row = roster.def(RowName::Model);
    let arg_of = |key: &str| {
        model_row
            .and_then(|r| r.args.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)))
            .map(|(_, v)| v.clone())
    };
    let model_arg = arg_of(state.get(RowName::Model)).or_else(|| match default_model_key(roster, settings_model, available) {
        Some(key) => arg_of(&key),
        None => Some(settings_model.trim().to_owned()),
    });
    if let Some(m) = model_arg {
        a.extend(["--model".to_owned(), m]);
    }
    if !state.get(RowName::Effort).eq_ignore_ascii_case("default") {
        a.extend(["--effort".to_owned(), state.get(RowName::Effort).to_owned()]);
    }
    let advisor = if state.get(RowName::Advisor).eq_ignore_ascii_case("default") && default_model_unavailable(default_advisor, available) {
        UNAVAILABLE_DEFAULT_ADVISOR
    } else {
        state.get(RowName::Advisor)
    };
    if ["fable", "opus"].iter().any(|v| v.eq_ignore_ascii_case(advisor)) {
        a.extend(["--advisor".to_owned(), advisor.to_owned()]);
    }
    if !state.get(RowName::Permission).eq_ignore_ascii_case("default") {
        let mode = if state.get(RowName::Permission).eq_ignore_ascii_case("bypass") {
            "bypassPermissions".to_owned()
        } else {
            state.get(RowName::Permission).to_owned()
        };
        a.extend(["--permission-mode".to_owned(), mode]);
    }
    if state.get(RowName::Mode).eq_ignore_ascii_case("safe") {
        a.push("--safe-mode".into());
    }
    if let Some(m) = launch_mode(state.get(RowName::Action)).filter(|m| !m.flag.is_empty()) {
        if !m.picks_session {
            a.push(m.flag.into());
        } else if let Some(id) = resume_id.filter(|s| !s.is_empty()) {
            a.extend([m.flag.to_owned(), id.to_owned()]);
            if fork {
                a.push("--fork-session".into());
            }
        }
    }
    a
}
