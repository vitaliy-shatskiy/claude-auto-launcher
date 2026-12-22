//! End-to-end through the built binary: preview frame dump, argv pass-through, the child marker,
//! `--mcp-config` placement, and `--launcher-version`. Every run gets its own fake home, so
//! nothing touches the real `~/.claude`.
#![expect(clippy::unwrap_used, reason = "test helpers fail the test on a broken fixture")]

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

mod features;
mod headless;
mod plugins;

const EXE: &str = env!("CARGO_BIN_EXE_claude-auto");

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("claude-auto-rs-it-{name}-{}", std::process::id()));
    if d.exists() {
        std::fs::remove_dir_all(&d).unwrap();
    }
    std::fs::create_dir_all(d.join("home").join(".claude")).unwrap();
    std::fs::create_dir_all(d.join("bin")).unwrap();
    d
}

/// A fake `claude` that prints its argv and the launch marker, then exits 7.
fn fake_claude(dir: &Path) {
    std::fs::write(
        dir.join("bin").join("claude.cmd"),
        "@echo ARGV %*\r\n@echo MARK [%CLAUDE_AUTO_LAUNCHED%]\r\n@echo ADVISOR [%CLAUDE_CODE_DISABLE_ADVISOR_TOOL%]\r\n@exit /b 7\r\n",
    )
    .unwrap();
}

fn launcher(dir: &Path) -> Command {
    let mut c = Command::new(EXE);
    let system = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    c.env("USERPROFILE", dir.join("home"))
        .env("PATH", format!(r"{};{system}\System32", dir.join("bin").display()))
        .env("PATHEXT", ".COM;.EXE;.BAT;.CMD")
        .env("CLAUDE_AUTO_CONFIG", dir.join("home").join("none.json"))
        .env("CLAUDE_AUTO_PREFS", dir.join("prefs.json"))
        .env("NO_COLOR", "1")
        .env("CLAUDE_NO_ROAM", "1")
        .env_remove("CLAUDE_AUTO_PREVIEW")
        .env_remove("CLAUDE_CONFIG_DIR")
        .env_remove("CLAUDE_AUTO_LAUNCHED")
        .env_remove("CLAUDE_CODE_DISABLE_ADVISOR_TOOL")
        .env_remove("CLAUDE_AUTO_DEBUG")
        .current_dir(dir);
    c
}

fn text(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).replace("\r\n", "\n")
}

#[test]
fn launcher_version_alone_prints_and_exits_zero() {
    let d = scratch("version");
    let o = launcher(&d).arg("--launcher-version").output().unwrap();
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(text(&o).trim_end(), format!("claude-auto {}", env!("CARGO_PKG_VERSION")));
}

#[test]
fn arguments_pass_through_verbatim_with_exit_code_and_marker() {
    let d = scratch("pass");
    fake_claude(&d);
    std::fs::write(d.join("home").join(".claude").join("mcp-shared.json"), "{}").unwrap();
    let o = launcher(&d)
        .args(["--resume", "abc", "-p", "x y", "--launcher-version"])
        .output()
        .unwrap();
    let out = text(&o);
    assert_eq!(o.status.code(), Some(7), "the child's exit code: {out}");
    let mcp = d.join("home").join(".claude").join("mcp-shared.json");
    // Rust quotes a batch-file argument that holds `~`, so a short temp path (RUNNER~1) arrives quoted.
    let head = "ARGV --resume abc -p \"x y\" --launcher-version --mcp-config ";
    let (plain, quoted) = (format!("{head}{}", mcp.display()), format!("{head}\"{}\"", mcp.display()));
    assert!(out.contains(&plain) || out.contains(&quoted), "{out}");
    assert!(out.contains("MARK [1]"), "CLAUDE_AUTO_LAUNCHED=1 for the child: {out}");
    assert!(
        out.contains("ADVISOR [1]"),
        "the deprecated advisor is off, even on pass-through: {out}"
    );
    assert!(out.contains("-> work account"), "{out}");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_start_without_the_screen_passes_the_settings_model() {
    let d = scratch("no-screen-model");
    fake_claude(&d);
    std::fs::write(d.join("home").join(".claude").join("settings.json"), r#"{"model":"sonnet"}"#).unwrap();
    let o = launcher(&d).stdin(std::process::Stdio::null()).output().unwrap();
    let out = text(&o);
    // Rust quotes a batch-file argument holding `[`.
    assert!(out.contains("ARGV --model \"sonnet[1m]\""), "{out}");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_start_without_the_screen_gives_the_child_a_pinned_code_mode() -> std::io::Result<()> {
    let d = scratch("no-screen-codemode");
    std::fs::write(
        d.join("bin").join("claude.cmd"),
        "@echo CODEMODE [%CLAUDE_CODE_EXPERIMENTAL_CODE_MODE%]\r\n",
    )?;
    let config = d.join("home").join("pinned.json");
    std::fs::write(&config, r#"{"rows":["account"],"hiddenValues":{"codemode":"on"}}"#)?;
    let o = launcher(&d)
        .env("CLAUDE_AUTO_CONFIG", &config)
        .env_remove("CLAUDE_CODE_EXPERIMENTAL_CODE_MODE")
        .stdin(std::process::Stdio::null())
        .output()?;
    let out = text(&o);
    assert!(out.contains("CODEMODE [1]"), "{out}");
    std::fs::remove_dir_all(&d)?;
    Ok(())
}

fn timing_records(d: &Path) -> Vec<serde_json::Value> {
    let logs = d.join("home").join(".claude").join("launcher-logs");
    let Ok(entries) = std::fs::read_dir(&logs) else { return Vec::new() };
    entries
        .flatten()
        .flat_map(|e| {
            std::fs::read_to_string(e.path())
                .unwrap()
                .lines()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(&l).ok())
        .filter(|v| v["stage"] == "timing")
        .collect()
}

#[test]
fn debug_off_logs_no_timing_records_and_debug_on_logs_spans() {
    let d = scratch("timing-log");
    fake_claude(&d);
    let o = launcher(&d).args(["-p", "x"]).output().unwrap();
    assert_eq!(o.status.code(), Some(7), "{}", text(&o));
    assert_eq!(timing_records(&d), Vec::<serde_json::Value>::new());
    let o = launcher(&d).env("CLAUDE_AUTO_DEBUG", "1").args(["-p", "x"]).output().unwrap();
    assert_eq!(o.status.code(), Some(7), "{}", text(&o));
    let recs = timing_records(&d);
    let names: Vec<&str> = recs.iter().filter_map(|r| r["name"].as_str()).collect();
    for n in ["config", "process", "spawn"] {
        assert!(names.contains(&n), "{n} in {names:?}");
    }
    let config = recs.iter().find(|r| r["name"] == "config").unwrap();
    assert_eq!(config["parent"], "process");
    let spawn = recs.iter().find(|r| r["name"] == "spawn").unwrap();
    assert_eq!(spawn["parent"], "process", "the spawn is inside the run's root span");
    assert!(config["ms"].is_f64() && config["startMs"].is_f64(), "{config}");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn claudes_own_debug_flag_alone_passes_through() {
    let d = scratch("debug-pass");
    fake_claude(&d);
    for debug_env in [false, true] {
        let mut c = launcher(&d);
        if debug_env {
            c.env("CLAUDE_AUTO_DEBUG", "1");
        }
        let o = c.arg("--debug").output().unwrap();
        let out = text(&o);
        assert_eq!(o.status.code(), Some(7), "{out}");
        assert!(out.contains("ARGV --debug"), "debug env {debug_env}: {out}");
    }
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn timings_without_a_log_prints_no_records_and_exits_zero() {
    let d = scratch("timings-empty");
    let o = launcher(&d).args(["--launcher-timings", "--days", "3"]).output().unwrap();
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(text(&o).trim_end(), "no timing records");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn preview_in_debug_mode_shows_the_timings_screen_and_the_footer_only_on_request() {
    let d = scratch("debug-preview");
    let config = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("config-four.json");
    let run = |flag: bool, env: Option<&str>| {
        let mut c = launcher(&d);
        c.env("CLAUDE_AUTO_CONFIG", &config)
            .env("CLAUDE_AUTO_PREVIEW", "1")
            .env("CLAUDE_AUTO_PREVIEW_KEYS", "F12,Escape,Escape");
        if flag {
            c.arg("--launcher-debug");
        }
        if let Some(v) = env {
            c.env("CLAUDE_AUTO_DEBUG", v);
        }
        text(&c.output().unwrap())
    };
    let on = run(true, None);
    assert!(on.contains("timings of this run"), "{on}");
    assert!(on.contains("screen:launch"), "{on}");
    assert!(!on.contains("last key->frame"), "plain debug draws no footer: {on}");
    let footer = run(false, Some("footer"));
    assert!(footer.contains("  load "), "{footer}");
    assert!(footer.contains("last key->frame"), "{footer}");
    assert!(footer.contains("timings of this run"), "{footer}");
    let off = run(false, None);
    assert!(!off.contains("last key->frame") && !off.contains("timings of this run"), "{off}");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn a_run_that_never_starts_claude_still_logs_its_timings() {
    let d = scratch("debug-no-claude");
    let o = launcher(&d).env("CLAUDE_AUTO_DEBUG", "1").args(["-p", "x"]).output().unwrap();
    assert_eq!(o.status.code(), Some(1), "no claude on PATH: {}", text(&o));
    let logs = d.join("home").join(".claude").join("launcher-logs");
    let file = std::fs::read_dir(&logs).unwrap().next().unwrap().unwrap().path();
    let log = std::fs::read_to_string(file).unwrap();
    let timing = |name: &str| {
        log.lines()
            .any(|l| l.contains("\"stage\":\"timing\"") && l.contains(&format!("\"name\":\"{name}\"")))
    };
    assert!(timing("process") && timing("prepare"), "{log}");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn subcommand_gets_no_mcp_config() {
    let d = scratch("sub");
    fake_claude(&d);
    std::fs::write(d.join("home").join(".claude").join("mcp-shared.json"), "{}").unwrap();
    let o = launcher(&d).args(["mcp", "list"]).output().unwrap();
    let out = text(&o);
    assert!(out.contains("ARGV mcp list\n"), "{out}");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn missing_claude_exits_one() {
    let d = scratch("missing");
    let o = launcher(&d).arg("--version").output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(text(&o).contains("claude is not on PATH - install Claude Code first"));
    std::fs::remove_dir_all(&d).unwrap();
}

/// Maps the Unicode goldens onto the ASCII glyph set, for a console not on UTF-8.
#[cfg(all(feature = "sharing", feature = "remote", feature = "rider-mcp"))]
fn to_ascii(s: &str) -> String {
    let pairs = [
        ('\u{256D}', '+'),
        ('\u{256E}', '+'),
        ('\u{2570}', '+'),
        ('\u{256F}', '+'),
        ('\u{2500}', '-'),
        ('\u{2502}', '|'),
        ('\u{273B}', '*'),
        ('\u{276F}', '>'),
        ('\u{25CF}', '*'),
        ('\u{25CB}', '-'),
        ('\u{250A}', ':'),
    ];
    s.chars()
        .map(|c| pairs.iter().find(|(u, _)| *u == c).map_or(c, |(_, a)| *a))
        .collect()
}

/// config-four.json carries the sharing, remote and riderMcp keys: a build without one draws
/// their warnings and no Remote row.
#[test]
#[cfg(all(feature = "sharing", feature = "remote", feature = "rider-mcp"))]
fn preview_dumps_the_launch_frame_and_launches_nothing() {
    let d = scratch("preview");
    fake_claude(&d);
    let config = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("config-four.json");
    let o = launcher(&d)
        .env("CLAUDE_AUTO_CONFIG", &config)
        .env("CLAUDE_AUTO_PREVIEW", "1")
        .env("CLAUDE_AUTO_PREVIEW_SIZE", "100x30")
        .env("CLAUDE_AUTO_PREVIEW_KEYS", "Enter,Enter")
        .output()
        .unwrap();
    let out = text(&o);
    assert_eq!(o.status.code(), Some(0), "{out}");
    let golden =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/wide-frames/launch-100x30.txt")).unwrap();
    let golden = golden.replace("\r\n", "\n");
    let expected = if out.contains('\u{256D}') { golden } else { to_ascii(&golden) };
    // The first frame may be drawn before the background registry read answers: the projects panel
    // then says it is loading. The rest of the frame is the same.
    let blank = |s: &str| {
        ["loading projects\u{2026}", "loading projects..."]
            .iter()
            .fold(s.to_owned(), |acc, w| acc.replace(w, &" ".repeat(w.chars().count())))
    };
    // The panels match the golden; the footer adds `tab projects` once the project list is in.
    let panels = expected.rsplit_once('\n').map_or(expected.as_str(), |(p, _)| p);
    assert!(blank(&out).starts_with(&blank(panels)), "frame differs:\n{out}");
    assert!(out.contains("--- preview, nothing launched ---"));
    assert!(
        out.contains("launch args        : --model opus[1m]\n"),
        "a default launch adds only the model pin: {out}"
    );
    assert!(!out.contains("ARGV"), "preview never starts claude");
    assert!(!d.join("prefs.json").exists(), "preview writes no prefs");
    assert!(
        !d.join("home").join(".claude").join("launcher-logs").exists(),
        "preview writes no log"
    );
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn preview_on_demand_enter_launches_without_the_project_screen() {
    let d = scratch("ondemand");
    fake_claude(&d);
    let config = d.join("home").join("on-demand.json");
    std::fs::write(&config, r#"{"projectScreen":"onDemand","rows":["model","effort"]}"#).unwrap();
    let run = |keys: &str| {
        text(
            &launcher(&d)
                .env("CLAUDE_AUTO_CONFIG", &config)
                .env("CLAUDE_AUTO_PREVIEW", "1")
                .env("CLAUDE_AUTO_PREVIEW_KEYS", keys)
                .output()
                .unwrap(),
        )
    };
    let enter = run("Enter");
    assert!(
        enter.contains("--- preview, nothing launched ---"),
        "Enter launches at once: {enter}"
    );
    assert!(!enter.contains("enter a path"), "no project screen was drawn: {enter}");
    assert!(enter.contains("action"), "the launch screen has the action row: {enter}");
    assert!(!enter.contains("   mode "), "rows without mode draw no mode row: {enter}");
    let project = run("s,d,Enter,Escape");
    assert!(
        project.contains("enter a path"),
        "the project action opens the project screen: {project}"
    );
    assert!(project.contains("--- preview: picker cancelled ---"), "{project}");
    std::fs::remove_dir_all(&d).unwrap();
}

/// The code mode row's preview with `CLAUDE_CODE_EXPERIMENTAL_CODE_MODE=7` inherited, run on
/// (`s,s,d`), off (`s,s,d,d`) and default (Enter at once); each run's output in that order. Run
/// once for every test that reads them.
fn code_mode_previews() -> std::io::Result<&'static [String; 3]> {
    static OUTS: std::sync::OnceLock<std::io::Result<[String; 3]>> = std::sync::OnceLock::new();
    OUTS.get_or_init(code_mode_runs)
        .as_ref()
        .map_err(|e| std::io::Error::new(e.kind(), e))
}

fn code_mode_runs() -> std::io::Result<[String; 3]> {
    let d = scratch("codemode");
    fake_claude(&d);
    let config = d.join("home").join("code-mode.json");
    std::fs::write(&config, r#"{"projectScreen":"onDemand","rows":["codemode"]}"#)?;
    let run = |keys: &str| -> std::io::Result<String> {
        let out = launcher(&d)
            .env("CLAUDE_AUTO_CONFIG", &config)
            .env("CLAUDE_AUTO_PREVIEW", "1")
            .env("CLAUDE_AUTO_PREVIEW_KEYS", keys)
            .env("CLAUDE_CODE_EXPERIMENTAL_CODE_MODE", "7")
            .output()?;
        Ok(text(&out))
    };
    let outs = [run("s,s,d,Enter")?, run("s,s,d,d,Enter")?, run("Enter")?];
    std::fs::remove_dir_all(&d)?;
    Ok(outs)
}

#[test]
fn preview_code_mode_row_sets_the_child_variable_and_default_keeps_the_inherited_value() -> std::io::Result<()> {
    let [on, off, default] = code_mode_previews()?;
    assert!(on.contains("code mode env      : 1\n"), "on: {on}");
    assert!(off.contains("code mode env      : 0\n"), "off: {off}");
    assert!(default.contains("code mode env      : 7\n"), "default: {default}");
    Ok(())
}

#[test]
fn preview_code_mode_row_adds_no_launch_argument() -> std::io::Result<()> {
    let outs = code_mode_previews()?;
    let args: Vec<Option<&str>> = outs.iter().map(|o| o.lines().find(|l| l.starts_with("launch args"))).collect();
    assert!(args[0].is_some(), "the preview prints its launch args: {outs:?}");
    assert!(args.iter().all(|a| *a == args[0]), "on, off and default launch alike: {args:?}");
    Ok(())
}

/// Two accounts with separate stores (`sharing` off): `beta` holds one session recorded in the
/// launcher's working directory, `alpha` (the default) none.
fn two_accounts(name: &str) -> PathBuf {
    let d = scratch(name);
    fake_claude(&d);
    let config = serde_json::json!({
        "accounts": [
            { "key": "alpha", "root": "~/.claude", "label": "alpha", "tint": "Green" },
            { "key": "beta", "root": "~/.claude-b", "label": "beta", "tint": "Magenta" }
        ],
        "sharing": false,
        "remote": false,
        "projectScreen": "onDemand",
        "rows": ["model", "effort"]
    });
    std::fs::write(d.join("home").join("config.json"), config.to_string()).unwrap();
    // The folder Claude Code names after the cwd: an unregistered cwd lists only that one.
    let slug_dir = d.join("home").join(".claude-b").join("projects").join(cwd_slug(&d));
    std::fs::create_dir_all(&slug_dir).unwrap();
    let record = serde_json::json!({
        "type": "user",
        "cwd": d.to_string_lossy(),
        "message": { "role": "user", "content": "the foreign prompt" }
    });
    std::fs::write(slug_dir.join("foreign-id.jsonl"), format!("{record}\n")).unwrap();
    std::fs::create_dir_all(d.join("home").join(".claude").join("projects")).unwrap();
    d
}

fn cwd_slug(d: &Path) -> String {
    claude_auto::plugins::projects::claude_slug(&d.to_string_lossy())
}

#[test]
fn preview_resume_lists_another_accounts_session_and_copies_nothing() {
    let d = two_accounts("transfer");
    let o = launcher(&d)
        .env("CLAUDE_AUTO_CONFIG", d.join("home").join("config.json"))
        .env("CLAUDE_AUTO_PREVIEW", "1")
        .env("CLAUDE_AUTO_PREVIEW_KEYS", "s,d,d,d,Enter,Enter")
        .output()
        .unwrap();
    let out = text(&o);
    assert!(out.contains("[beta]"), "the row names its account: {out}");
    assert!(
        out.contains("session transfer   : foreign-id from beta -> alpha (copied on a real launch)"),
        "{out}"
    );
    assert!(out.contains("launch args        : --model opus[1m] --resume foreign-id"), "{out}");
    assert!(
        !d.join("home").join(".claude").join("projects").join(cwd_slug(&d)).exists(),
        "preview copies nothing"
    );
    std::fs::remove_dir_all(&d).unwrap();
}

/// config-four.json carries the sharing, remote and riderMcp keys: a build without one draws
/// their warnings and no Remote row.
#[test]
#[cfg(all(feature = "sharing", feature = "remote", feature = "rider-mcp"))]
fn preview_steps_rows_into_launch_arguments() {
    let d = scratch("steps");
    fake_claude(&d);
    let config = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("config-four.json");
    let o = launcher(&d)
        .env("CLAUDE_AUTO_CONFIG", &config)
        .env("CLAUDE_AUTO_PREVIEW", "1")
        .env("CLAUDE_AUTO_PREVIEW_KEYS", "RightArrow,s,s,d,s,d,d,d,d,s,d,Enter,Enter")
        .output()
        .unwrap();
    let out = text(&o);
    assert!(out.contains("account            : personal"), "{out}");
    assert!(
        out.contains("launch args        : --model fable --effort xhigh --permission-mode plan"),
        "{out}"
    );
    let personal = d.join("home").join(".claude-acct2");
    assert!(
        out.contains(&format!("CLAUDE_CONFIG_DIR  : {}", personal.display())),
        "the personal root of config-four.json: {out}"
    );
    std::fs::remove_dir_all(&d).unwrap();
}
