use super::*;

fn ctx() -> PathCtx {
    PathCtx {
        home: PathBuf::from(r"C:\Users\someone"),
        cwd: PathBuf::from(r"C:\work"),
    }
}

#[test]
fn vsec_path_is_expanded_and_a_relative_one_is_refused() {
    let cfg = parse_config(r#"{"vsecPath": "~/tools/vsec.cmd"}"#, "p.json", &ctx());
    assert_eq!(cfg.vsec_path, r"C:\Users\someone\tools\vsec.cmd");
    assert!(cfg.warnings.is_empty(), "{:?}", cfg.warnings);
    let bad = parse_config(r#"{"vsecPath": "tools/vsec.cmd"}"#, "p.json", &ctx());
    assert_eq!(bad.vsec_path, "");
    assert_eq!(bad.warnings, ["vsecPath must be an absolute path; looking up vsec instead"]);
    assert_eq!(Config::defaults(&ctx(), "p.json").vsec_path, "", "unset by default");
}

#[test]
fn expand_resolves_tilde_and_relative_against_cwd() {
    let c = ctx();
    assert_eq!(c.expand("~"), r"C:\Users\someone");
    assert_eq!(c.expand("~/.claude-x/"), r"C:\Users\someone\.claude-x\");
    assert_eq!(c.expand(r"sub\file.json"), r"C:\work\sub\file.json");
    assert_eq!(c.expand("D:/a/../b"), r"D:\b");
}

#[test]
fn four_account_fixture_parses_with_hidden_and_tints() {
    let text = include_str!("../../tests/fixtures/config-four.json");
    let cfg = parse_config(text, "x", &ctx());
    let keys: Vec<&str> = cfg.accounts.iter().map(|a| a.key.as_str()).collect();
    assert_eq!(keys, ["work", "personal", "shared", "low"]);
    assert!(cfg.accounts.iter().any(|a| a.key == "shared" && a.hidden));
    assert_eq!(cfg.sharing, cfg!(feature = "sharing"));
    assert_eq!(cfg.remote, cfg!(feature = "remote"));
    assert_eq!(cfg.canonical().map(|a| a.key.as_str()), Some("work"));
    assert_eq!(cfg.maintenance_actions.len(), 1);
    assert!(cfg.maintenance_actions.first().is_some_and(|a| a.confirm_twice));
    if cfg!(all(feature = "sharing", feature = "remote", feature = "rider-mcp")) {
        assert!(cfg.warnings.is_empty(), "{:?}", cfg.warnings);
    }
}

/// A module left out of the build names the missing module on its key and stays off.
#[test]
fn a_module_left_out_of_the_build_warns_on_its_key_and_stays_off() {
    let text = r#"{"accounts":[{"key":"a","root":"~/.claude","tint":"Green"},{"key":"b","root":"~/.b","tint":"Cyan"}],
        "mouse":true,"sharing":true,"remote":true,"riderMcp":"on"}"#;
    let cfg = parse_config(text, "x", &ctx());
    let built = [
        (
            "mouse",
            cfg!(feature = "mouse"),
            "this build has no 'mouse' module; 'mouse' is ignored",
        ),
        (
            "sharing",
            cfg!(feature = "sharing"),
            "this build has no 'sharing' module; 'sharing' is ignored; shared profile links are not repaired",
        ),
        (
            "remote",
            cfg!(feature = "remote"),
            "this build has no 'remote' module; 'remote' is ignored",
        ),
        (
            "riderMcp",
            cfg!(feature = "rider-mcp"),
            "this build has no 'rider-mcp' module; 'riderMcp' is ignored",
        ),
    ];
    for (key, on, line) in built {
        let warned = cfg.warnings.iter().any(|w| w == line);
        assert_eq!(warned, !on, "{key}: {:?}", cfg.warnings);
    }
    assert_eq!(
        cfg.warnings.len(),
        built.iter().filter(|(_, on, _)| !on).count(),
        "{:?}",
        cfg.warnings
    );
    assert_eq!(
        (cfg.mouse, cfg.sharing, cfg.remote, cfg.rider_mcp == RiderMcp::On),
        (built[0].1, built[1].1, built[2].1, built[3].1)
    );
    let defaults = Config::defaults(&ctx(), "x");
    assert_eq!(defaults.mouse, cfg!(feature = "mouse"), "a left-out mouse is off by default too");
    assert_eq!(defaults.rider_mcp == RiderMcp::Off, !cfg!(feature = "rider-mcp"));
}

#[test]
fn version_one_absent_and_the_schema_pointer_read_quietly() {
    for text in [r#"{"version": 1}"#, "{}", r#"{"$schema": "https://x/claude-auto.schema.json"}"#] {
        assert_eq!(parse_config(text, "x", &ctx()).warnings, Vec::<String>::new(), "{text}");
    }
}

#[test]
fn a_newer_version_warns_once_and_reads_the_keys_it_knows() {
    let cfg = parse_config(r#"{"version": 2, "secretsRoot": "C:/s", "projectScreen": "onDemand"}"#, "x", &ctx());
    assert_eq!(
        cfg.warnings,
        ["config x was written by a newer claude-auto (config version 2; this one reads 1); reading the keys it knows"]
    );
    assert_eq!((cfg.secrets_root.as_str(), cfg.project_screen), (r"C:\s", ProjectScreen::OnDemand));
}

#[test]
fn a_version_that_is_not_a_positive_whole_number_warns_and_reads_as_one() {
    for bad in ["0", "\"2\"", "1.5", "-1"] {
        let cfg = parse_config(&format!(r#"{{"version": {bad}}}"#), "x", &ctx());
        assert_eq!(
            cfg.warnings,
            [format!("version {bad} is not a config version (1, 2, ...); reading it as 1")],
            "{bad}"
        );
    }
}

#[test]
fn typo_key_warns_with_suggestion() {
    let cfg = parse_config(r#"{"account": []}"#, "x", &ctx());
    assert_eq!(
        cfg.warnings,
        ["unrecognized config key 'account' is ignored; did you mean 'accounts'?"]
    );
}

#[test]
fn no_canonical_account_falls_back_to_default_roster() {
    let cfg = parse_config(r#"{"accounts":[{"key":"a","root":"D:/x"}]}"#, "x", &ctx());
    assert_eq!(cfg.accounts.len(), 1);
    assert_eq!(cfg.accounts.first().map(|a| a.key.as_str()), Some("work"));
    assert!(
        cfg.warnings
            .iter()
            .any(|w| w.starts_with("accounts: exactly one account must have root"))
    );
}

#[test]
fn relative_root_is_fatal_and_names_the_raw_value() {
    let cfg = parse_config(
        r#"{"accounts":[{"key":"work","root":"~/.claude"},{"key":"b","root":"rel"}]}"#,
        "x",
        &ctx(),
    );
    assert!(
        cfg.warnings
            .iter()
            .any(|w| w == "accounts: account root(s) 'b': 'rel' must be an absolute path; using the default roster")
    );
}

#[test]
fn canonical_root_with_trailing_slash_is_still_canonical() {
    let cfg = parse_config(
        r#"{"accounts":[{"key":"work","root":"~/.claude/"},{"key":"p","root":"~/.p"}]}"#,
        "x",
        &ctx(),
    );
    assert_eq!(cfg.accounts.len(), 2, "{:?}", cfg.warnings);
}

#[test]
fn archived_account_is_filtered_and_lowercase_tint_canonicalised() {
    let cfg = parse_config(
        r#"{"accounts":[{"key":"work","root":"~/.claude","tint":"magenta"},{"key":"old","root":"~/.o","archived":"yes"}]}"#,
        "x",
        &ctx(),
    );
    assert_eq!(cfg.accounts.len(), 1);
    assert_eq!(cfg.accounts.first().map(|a| a.tint.as_str()), Some("Magenta"));
}

#[test]
fn bad_json_with_single_backslash_gets_the_hint() {
    let cfg = parse_config(r#"{"secretsRoot": "C:\Users\x"}"#, "p.json", &ctx());
    assert_eq!(cfg.warnings.len(), 1);
    assert!(
        cfg.warnings
            .first()
            .is_some_and(|w| w.contains("a single backslash in a Windows path"))
    );
}

#[test]
fn relative_hook_and_mcp_entries_are_skipped() {
    let cfg = parse_config(
        r#"{"launchHooks":["rel.ps1","C:/abs.ps1"],"extraMcpConfigs":"x.json"}"#,
        "x",
        &ctx(),
    );
    assert_eq!(cfg.launch_hooks, [[r"C:\abs.ps1"]]);
    assert_eq!(cfg.extra_mcp_configs, [] as [std::string::String; 0]);
    assert!(
        cfg.warnings
            .contains(&"launchHooks: 'rel.ps1' is not an absolute path; skipped".to_owned())
    );
}

#[test]
fn a_nested_hook_array_is_one_chain_and_a_string_its_own_entry() {
    let cfg = parse_config(
        r#"{"launchHooks":["C:/cbm.ps1",["C:/sync.ps1","C:/commit.ps1"],"C:/chrome.ps1"]}"#,
        "x",
        &ctx(),
    );
    assert_eq!(
        cfg.launch_hooks,
        [vec![r"C:\cbm.ps1"], vec![r"C:\sync.ps1", r"C:\commit.ps1"], vec![r"C:\chrome.ps1"]]
    );
    assert!(cfg.warnings.is_empty(), "{:?}", cfg.warnings);
    let single = parse_config(r#"{"launchHooks":"C:/one.ps1"}"#, "x", &ctx());
    assert_eq!(single.launch_hooks, [[r"C:\one.ps1"]], "a bare string stays one hook");
}

#[test]
fn a_deeper_level_or_a_non_string_in_a_chain_is_skipped_with_a_warning() {
    let cfg = parse_config(
        r#"{"launchHooks":[["C:/a.ps1",["C:/deep.ps1"],5,"rel.ps1","C:/b.ps1"],[],[{}],"C:/c.ps1"]}"#,
        "x",
        &ctx(),
    );
    assert_eq!(cfg.launch_hooks, [vec![r"C:\a.ps1", r"C:\b.ps1"], vec![r"C:\c.ps1"]]);
    assert_eq!(
        cfg.warnings,
        [
            "launchHooks: a hook chain holds only path strings, one level deep; [\"C:/deep.ps1\"] skipped",
            "launchHooks: a hook chain holds only path strings, one level deep; 5 skipped",
            "launchHooks: 'rel.ps1' is not an absolute path; skipped",
            "launchHooks: a hook chain holds only path strings, one level deep; {} skipped",
        ]
    );
}

#[test]
#[cfg(feature = "sharing")]
fn sharing_with_one_account_is_turned_off() {
    let cfg = parse_config(r#"{"sharing":true}"#, "x", &ctx());
    assert!(!cfg.sharing);
    assert_eq!(cfg.warnings, ["sharing needs at least two accounts; off"]);
}

#[test]
fn rows_key_orders_and_hides() {
    let cfg = parse_config(r#"{"rows":["Model","effort","bogus","model","wat","permission"]}"#, "x", &ctx());
    assert_eq!(
        cfg.rows,
        Some(vec![RowName::Account, RowName::Model, RowName::Effort, RowName::Permission]),
        "account first when unlisted, duplicates: the first wins, mode hidden"
    );
    assert_eq!(
        cfg.warnings,
        ["rows: unknown row name(s) 'bogus', 'wat' ignored (known: account, remote, model, effort, permission, codemode, mode)"]
    );
    let kept = parse_config(r#"{"rows":["mode","account"]}"#, "x", &ctx());
    assert_eq!(
        kept.rows,
        Some(vec![RowName::Mode, RowName::Account]),
        "a listed account keeps its place"
    );
    for bad in [
        r#"{"rows":"model"}"#,
        r#"{"rows":["nope"]}"#,
        r#"{"rows":[]}"#,
        r#"{"rows":["action"]}"#,
    ] {
        assert_eq!(parse_config(bad, "x", &ctx()).rows, None, "{bad}: every row");
    }
    assert_eq!(Config::defaults(&ctx(), "x").rows, None);
}

#[test]
fn model_order_key_lists_families_and_hides_the_rest() {
    let cfg = parse_config(r#"{"modelOrder":["Opus","haiku","opus","gpt"]}"#, "x", &ctx());
    assert_eq!(cfg.model_order, Some(vec!["opus".to_owned(), "haiku".to_owned()]));
    assert_eq!(
        cfg.warnings,
        ["modelOrder: unknown model famil(ies) 'gpt' ignored (known: haiku, sonnet, opus, fable)"]
    );
    assert_eq!(parse_config(r#"{"modelOrder":5}"#, "x", &ctx()).model_order, None);
    assert_eq!(Config::defaults(&ctx(), "x").model_order, None);
}

#[test]
fn project_hiding_keys_parse() {
    let cfg = parse_config(
        r#"{"hiddenProjects":["~/old","rel","D:/x/"],"hideHeadlessProjects":false}"#,
        "x",
        &ctx(),
    );
    assert_eq!(cfg.hidden_projects, [r"C:\Users\someone\old", r"D:\x\"]);
    assert!(!cfg.hide_headless_projects);
    assert_eq!(cfg.warnings, ["hiddenProjects: 'rel' is not an absolute path; skipped"]);
    assert!(Config::defaults(&ctx(), "x").hide_headless_projects, "on by default");
}

#[test]
fn pinned_projects_parse_like_hidden_ones() {
    let cfg = parse_config(r#"{"pinnedProjects":["~/top","rel","D:/x/"]}"#, "x", &ctx());
    assert_eq!(cfg.pinned_projects, [r"C:\Users\someone\top", r"D:\x\"]);
    assert_eq!(cfg.warnings, ["pinnedProjects: 'rel' is not an absolute path; skipped"]);
    assert_eq!(Config::defaults(&ctx(), "x").pinned_projects, [] as [&str; 0]);
}

#[test]
fn project_screen_key_parses() {
    let on = parse_config(r#"{"projectScreen":"ondemand"}"#, "x", &ctx());
    assert_eq!(on.project_screen, ProjectScreen::OnDemand);
    assert!(on.warnings.is_empty(), "{:?}", on.warnings);
    assert_eq!(
        parse_config(r#"{"projectScreen":"always"}"#, "x", &ctx()).project_screen,
        ProjectScreen::Always
    );
    let bad = parse_config(r#"{"projectScreen":"never"}"#, "x", &ctx());
    assert_eq!(bad.project_screen, ProjectScreen::Always);
    assert_eq!(bad.warnings, ["projectScreen 'never' is not always/onDemand; using always"]);
    assert_eq!(Config::defaults(&ctx(), "x").project_screen, ProjectScreen::Always);
}

#[test]
#[cfg(feature = "mouse")]
fn mouse_key_parses() {
    assert!(!parse_config(r#"{"mouse":false}"#, "x", &ctx()).mouse);
    assert!(!parse_config(r#"{"mouse":"FALSE"}"#, "x", &ctx()).mouse);
    assert!(Config::defaults(&ctx(), "x").mouse, "on by default");
    let bad = parse_config(r#"{"mouse":"maybe"}"#, "x", &ctx());
    assert!(bad.mouse);
    assert_eq!(bad.warnings, ["mouse: 'maybe' is not a boolean; using True"]);
}

#[test]
fn a_bad_boolean_keeps_a_false_default() {
    let (b, w) = to_bool(Some(&Value::String("nope".into())), false, "sharing");
    assert!(!b);
    assert_eq!(
        w.as_deref(),
        Some("sharing: 'nope' is not a boolean; using False"),
        "a false default keeps false"
    );
}

#[test]
fn save_keys_writes_its_keys_and_keeps_the_rest() {
    let dir = std::env::temp_dir().join(format!("claude-auto-rs-save-keys-{}", crate::log::new_run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("claude-auto.json");
    let p = path.to_str().unwrap();
    std::fs::write(&path, "\u{feff}{\"remote\": true, \"rows\": [\"model\"], \"zeta\": 1}").unwrap();
    save_keys(
        p,
        &[
            ("rows", serde_json::json!(["account", "mode"])),
            ("hiddenProjects", serde_json::json!([])),
        ],
    )
    .unwrap();
    let back: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        back.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["remote", "rows", "zeta", "hiddenProjects"],
        "other keys untouched, order kept"
    );
    assert_eq!(back["rows"], serde_json::json!(["account", "mode"]));
    std::fs::write(&path, "{ not json").unwrap();
    assert!(
        save_keys(p, &[("rows", serde_json::json!([]))]).is_err(),
        "an unparseable file is never overwritten"
    );
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{ not json");
    let fresh = dir.join("new.json");
    save_keys(fresh.to_str().unwrap(), &[("mouse", serde_json::json!(false))]).unwrap();
    assert!(!parse_config(&std::fs::read_to_string(&fresh).unwrap(), "x", &ctx()).mouse);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_config_naming_the_retired_advisor_row_loads_silently_and_keeps_the_rest() {
    let text = r#"{"rows":["account","Advisor","effort"],"hiddenValues":{"advisor":"off","effort":"high"}}"#;
    let cfg = parse_config(text, "x", &ctx());
    assert_eq!(cfg.warnings, [] as [String; 0]);
    assert_eq!(cfg.rows, Some(vec![RowName::Account, RowName::Effort]));
    assert_eq!(cfg.hidden_values, BTreeMap::from([(RowName::Effort, "high".to_owned())]));
}

#[test]
fn hidden_values_parse_in_the_rows_casing_and_bad_entries_warn() {
    let text = r#"{"modelOrder":["opus","sonnet"],"hiddenValues":{"Effort":"HIGH","permission":"acceptedits",
        "model":"fable","account":"work","bogus":"x","mode":"turbo","remote":"off"}}"#;
    let cfg = parse_config(text, "x", &ctx());
    let want: BTreeMap<RowName, String> = [
        (RowName::Effort, "high"),
        (RowName::Permission, "acceptEdits"),
        (RowName::Remote, "off"),
    ]
    .into_iter()
    .map(|(r, v)| (r, v.to_owned()))
    .collect();
    assert_eq!(cfg.hidden_values, want);
    assert_eq!(cfg.warnings.len(), 4, "{:?}", cfg.warnings);
    for w in [
        "hiddenValues: 'fable' is not a model value (opus1m, sonnet1m); ignored",
        "hiddenValues: 'account' is not a row that can be hidden; ignored",
        "hiddenValues: 'bogus' is not a row that can be hidden; ignored",
        "hiddenValues: 'turbo' is not a mode value (normal, safe); ignored",
    ] {
        assert!(cfg.warnings.iter().any(|x| x == w), "{w}: {:?}", cfg.warnings);
    }
    for bad in ["on+QR", "stop server"] {
        let cfg = parse_config(&format!(r#"{{"hiddenValues":{{"remote":"{bad}"}}}}"#), "x", &ctx());
        assert!(cfg.hidden_values.is_empty(), "{bad}");
        assert_eq!(
            cfg.warnings,
            [format!("hiddenValues: '{bad}' is not a remote value (on, off); ignored")]
        );
    }
    let not_object = parse_config(r#"{"hiddenValues":["effort"]}"#, "x", &ctx());
    assert!(not_object.hidden_values.is_empty());
    assert_eq!(
        not_object.warnings,
        ["hiddenValues must be an object of row name -> value; ignored"]
    );
    assert!(parse_config("{}", "x", &ctx()).hidden_values.is_empty(), "unset = none");
}

#[test]
fn save_rows_writes_hidden_values_and_drops_the_key_when_empty() {
    let dir = std::env::temp_dir().join(format!("claude-auto-rs-save-rows-{}", crate::log::new_run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("claude-auto.json");
    let p = path.to_str().unwrap();
    std::fs::write(&path, r#"{"remote": true, "hiddenValues": {"mode": "safe"}, "zeta": 1}"#).unwrap();
    let pins: BTreeMap<RowName, String> = [(RowName::Model, "fable".to_owned())].into();
    save_rows(p, &[RowName::Account, RowName::Effort], &pins).unwrap();
    let back: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(back["hiddenValues"], serde_json::json!({"model": "fable"}));
    assert_eq!(back["rows"], serde_json::json!(["account", "effort"]));
    save_rows(p, &[RowName::Account], &BTreeMap::new()).unwrap();
    let back: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(
        back.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["remote", "zeta", "rows"],
        "empty = no key, the rest in order"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn save_keys_refuses_a_file_that_is_not_utf8() {
    let dir = std::env::temp_dir().join(format!("claude-auto-rs-save-cp1251-{}", crate::log::new_run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("claude-auto.json");
    // "Робота" saved as ANSI (cp1251): a lossy read would write U+FFFD over every letter.
    let bytes: &[u8] = b"{\"accounts\": [{\"key\": \"work\", \"label\": \"\xD0\xEE\xE1\xEE\xF2\xE0\"}]}";
    std::fs::write(&path, bytes).unwrap();
    assert!(save_keys(path.to_str().unwrap(), &[("mouse", serde_json::json!(false))]).is_err());
    assert_eq!(std::fs::read(&path).unwrap(), bytes, "the file stays byte-exact");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn save_keys_writes_through_a_symlinked_config() {
    let dir = std::env::temp_dir().join(format!("claude-auto-rs-save-link-{}", crate::log::new_run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (target, link) = (dir.join("real.json"), dir.join("claude-auto.json"));
    std::fs::write(&target, r#"{"remote": true}"#).unwrap();
    std::os::windows::fs::symlink_file(&target, &link).expect("a symlink needs Developer Mode or elevation");
    save_keys(link.to_str().unwrap(), &[("mouse", serde_json::json!(false))]).unwrap();
    assert!(
        std::fs::symlink_metadata(&link).unwrap().file_type().is_symlink(),
        "the link survives"
    );
    let back: Value = serde_json::from_str(&std::fs::read_to_string(&target).unwrap()).unwrap();
    assert_eq!(
        back,
        serde_json::json!({"remote": true, "mouse": false}),
        "the target took the write"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn concurrent_saves_lose_no_key() {
    // Given: a config with the user's keys, and four launchers saving their own key at once.
    let dir = std::env::temp_dir().join(format!("claude-auto-rs-save-race-{}", crate::log::new_run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("claude-auto.json").to_string_lossy().into_owned();
    let keep: serde_json::Map<String, Value> = (0..20).map(|i| (format!("keep{i}"), serde_json::json!(i))).collect();
    std::fs::write(&path, serde_json::to_string(&keep).unwrap()).unwrap();
    let (writers, saves) = (4, 25);
    let start = std::sync::Barrier::new(writers);
    // When: each writes its key `saves` times.
    let errors: Vec<String> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..writers)
            .map(|w| {
                let (path, start) = (&path, &start);
                s.spawn(move || {
                    start.wait();
                    (0..saves)
                        .filter_map(|n| save_keys(path, &[(&format!("w{w}"), serde_json::json!(n))]).err())
                        .map(|e| e.to_string())
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().unwrap()).collect()
    });
    // Then: every save landed, every user key is still there, and each writer's last value won.
    assert_eq!(errors, Vec::<String>::new());
    let back: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    for (k, v) in &keep {
        assert_eq!(back.get(k), Some(v), "user key {k} lost");
    }
    for w in 0..writers {
        assert_eq!(
            back.get(format!("w{w}")),
            Some(&serde_json::json!(saves - 1)),
            "writer {w}'s last save lost"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_save_never_starts_from_empty_while_another_writer_replaces_the_file() {
    // Given: the config is missing, but another writer's temp of it was written a moment ago.
    let dir = std::env::temp_dir().join(format!("claude-auto-rs-save-mid-{}", crate::log::new_run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("claude-auto.json");
    std::fs::write(dir.join("claude-auto.json.42-0f0f0f.tmp"), r#"{"keep": 1}"#).unwrap();
    // When: a save runs.
    let r = save_keys(path.to_str().unwrap(), &[("mouse", serde_json::json!(false))]);
    // Then: it fails instead of writing a config of its key alone.
    assert!(r.is_err());
    assert!(!path.exists(), "no config built from {{}}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn l_is_reserved_for_the_rows_editor() {
    let (a, w) = parse_actions(&serde_json::json!([{"key":"l","script":"C:/x"}]), &ctx());
    assert_eq!(a, []);
    assert!(w[0].contains("outside u,r,d,m,p,l"), "{w:?}");
}

#[test]
fn maintenance_action_rules() {
    let (a, w) = parse_actions(
        &serde_json::json!([{"key":"u","script":"C:/x"},{"key":"I","script":"C:/x"},{"key":"i","script":"C:/y"},{"key":"z","script":"rel"}]),
        &ctx(),
    );
    let kept: Vec<(&str, &str)> = a.iter().map(|m| (m.key.as_str(), m.script.as_str())).collect();
    assert_eq!(kept, [("i", r"C:\x")], "the key is lower-cased, the first of a duplicate wins");
    assert_eq!(w.len(), 3, "{w:?}");
    assert!(w[0].contains("entry 'u'"), "{w:?}");
    assert_eq!(
        w[1],
        "maintenanceActions: duplicate key 'i'; the first one wins, this entry is skipped"
    );
    assert_eq!(w[2], "maintenanceActions 'z': script must be an absolute path; skipped");
}

#[test]
fn save_keys_refuses_a_file_that_is_not_a_json_object() {
    let dir = std::env::temp_dir().join(format!("claude-auto-rs-save-nonobj-{}", crate::log::new_run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("claude-auto.json");
    for body in ["[]", "null", "\"x\""] {
        std::fs::write(&path, body).unwrap();
        assert!(
            save_keys(path.to_str().unwrap(), &[("mouse", serde_json::json!(false))]).is_err(),
            "{body}"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), body, "{body} stays as it was");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Removes this user's deny entries from a path on drop, so a test that panics while they are on
/// never leaves a folder nobody can list or delete.
struct Undeny<'a>(&'a Path, &'a str);

impl Drop for Undeny<'_> {
    fn drop(&mut self) {
        let removed = std::process::Command::new("icacls")
            .arg(self.0)
            .args(["/remove:d", self.1])
            .output();
        if !removed.is_ok_and(|o| o.status.success()) {
            // Nothing more to do in a drop; the folder name says which test left it.
        }
    }
}

#[test]
fn save_keys_never_rewrites_a_config_whose_attributes_cannot_be_read() {
    // Denying read-attributes on the file and listing on its folder (which would grant them back)
    // makes `metadata` fail while the file is still there and readable.
    let dir = std::env::temp_dir().join(format!("claude-auto-rs-save-noattr-{}", crate::log::new_run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("claude-auto.json");
    std::fs::write(&path, r#"{"remote": true}"#).unwrap();
    let user = std::env::var("USERNAME").unwrap();
    let icacls = |on: &Path, action: &str, ace: &str| {
        let ok = std::process::Command::new("icacls").arg(on).args([action, ace]).output().unwrap();
        assert!(ok.status.success(), "icacls {} {action} {ace}", on.display());
    };
    icacls(&path, "/deny", &format!("{user}:(RA)"));
    let file_deny = Undeny(&path, &user);
    icacls(&dir, "/deny", &format!("{user}:(RD)"));
    let dir_deny = Undeny(&dir, &user);
    let hidden = std::fs::metadata(&path).is_err();
    let saved = save_keys(path.to_str().unwrap(), &[("mouse", serde_json::json!(false))]);
    // The folder's deny goes first: the file's is removed through the folder.
    drop((dir_deny, file_deny));
    assert!(hidden, "the fixture hides the attributes");
    let back: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert!(back["remote"] == true, "the existing keys survive: {back} ({saved:?})");
    std::fs::remove_dir_all(&dir).unwrap();
}
