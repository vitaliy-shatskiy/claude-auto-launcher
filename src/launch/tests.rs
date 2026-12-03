use super::*;
use crate::types::DefaultLabels;

mod code_mode;

pub(crate) fn four() -> Roster {
    let acct = |k: &str, t: &str, hidden: bool| Account {
        key: k.into(),
        root: format!(r"C:\r\{k}"),
        label: format!("{k} account"),
        tint: t.into(),
        hidden,
        canonical: k == "work",
    };
    Roster::new(
        &[
            acct("work", "Green", false),
            acct("personal", "Magenta", false),
            acct("shared", "Cyan", true),
            acct("low", "Blue", false),
        ],
        true,
        None,
    )
}

/// A fresh state as the launch screen draws it: the snap has resolved its `default` model.
pub(crate) fn snapped(r: &Roster) -> LaunchState {
    let mut s = r.new_state();
    availability_snap(r, &mut s, None, "");
    s
}

fn args(r: &Roster, f: impl FnOnce(&mut LaunchState)) -> String {
    let mut s = r.new_state();
    f(&mut s);
    launch_args(r, &s, None, false, None, "", "").join(" ")
}

#[test]
fn row_order_is_account_remote_model_effort_advisor_permission_code_mode_mode() {
    let names: Vec<&str> = four().rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names.join(","), "Account,Remote,Model,Effort,Advisor,Permission,CodeMode,Mode");
    assert_eq!(
        four().row(RowName::Account).map(|r| r.values.join(",")),
        Some("work,personal,low".into())
    );
}

#[test]
fn hidden_mode_row_launches_normal() {
    let mut r = four();
    r.apply_rows(&[RowName::Account, RowName::Model, RowName::Effort]);
    let names: Vec<&str> = r.rows.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names, ["Account", "Model", "Effort"], "listed rows in their order, the rest hidden");
    let mut s = r.new_state();
    let prefs = crate::prefs::Prefs {
        account: Some("work".into()),
        profiles: [(
            "work".to_owned(),
            serde_json::json!({"Permission": "bypass", "Remote": "off", "Effort": "max"}),
        )]
        .into_iter()
        .collect(),
        ..crate::prefs::Prefs::default()
    };
    crate::prefs::merge_prefs(&mut s, &prefs, &r, 0);
    assert_eq!(
        (
            s.get(RowName::Mode),
            s.get(RowName::Permission),
            s.get(RowName::Remote),
            s.get(RowName::Effort)
        ),
        ("normal", "default", "on", "max"),
        "a hidden row keeps its default, never a remembered pick"
    );
    assert_eq!(
        launch_args(&r, &s, None, false, None, "", "").join(" "),
        "--model opus[1m] --effort max"
    );
    let mut reordered = four();
    reordered.apply_rows(&[RowName::Mode, RowName::Account]);
    let names: Vec<&str> = reordered.rows.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names, ["Mode", "Account"]);
}

#[test]
fn the_action_row_follows_account_and_remote_and_project_adds_no_argument() {
    let mut r = four();
    r.add_action_row();
    let names: Vec<&str> = r.rows.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(
        names.join(","),
        "Account,Remote,Action,Model,Effort,Advisor,Permission,CodeMode,Mode"
    );
    assert_eq!(
        r.row(RowName::Action).unwrap().values.join(" "),
        "new project continue resume worktree"
    );
    assert!(!PROFILE_FIELDS.contains(&RowName::Action), "never remembered");
    assert_eq!(r.new_state().get(RowName::Action), "new", "Enter at once launches new");
    let mut s = r.new_state();
    s.set(RowName::Action, PROJECT_ACTION);
    assert_eq!(launch_args(&r, &s, None, false, None, "", "").join(" "), "--model opus[1m]");
    let mut only = four();
    only.apply_rows(&[RowName::Model, RowName::Account]);
    only.add_action_row();
    let names: Vec<&str> = only.rows.iter().map(|x| x.name.as_str()).collect();
    assert_eq!(names, ["Model", "Account", "Action"], "after account wherever rows put it");
}

#[test]
fn a_default_state_without_a_settings_model_passes_the_opus_pin() {
    assert_eq!(args(&four(), |_| {}), "--model opus[1m]");
}

#[test]
fn a_default_state_passes_the_settings_family() {
    let r = four();
    let s = r.new_state();
    assert_eq!(launch_args(&r, &s, None, false, None, "sonnet", "").join(" "), "--model sonnet[1m]");
}

#[test]
fn a_fresh_or_remembered_default_model_snaps_to_the_settings_family() {
    let r = four();
    let fable = vec!["fable".to_owned()];
    let none: Vec<String> = Vec::new();
    for (raw, have, key) in [
        ("opus", None, "opus1m"),
        ("opus[1m]", None, "opus1m"),
        ("Sonnet", None, "sonnet1m"),
        ("haiku", Some(&fable), "haiku"),
        ("fable", Some(&fable), "fable"),
        ("fable", Some(&none), "opus1m"),
        ("claude-fable-5-1[1m]", Some(&none), "opus1m"),
    ] {
        let mut s = r.new_state();
        availability_snap(&r, &mut s, have.map(Vec::as_slice), raw);
        assert_eq!(s.get(RowName::Model), key, "{raw}");
    }
}

#[test]
fn an_explicit_pick_survives_the_snap() {
    let r = four();
    let mut picked = r.new_state();
    picked.set(RowName::Model, "haiku");
    availability_snap(&r, &mut picked, None, "opus");
    assert_eq!(picked.get(RowName::Model), "haiku");
}

#[test]
fn a_settings_model_that_is_no_family_alias_selects_no_cell_and_passes_verbatim() {
    let r = four();
    for raw in ["opusplan", "claude-opus-4-5-20251101"] {
        let mut s = r.new_state();
        availability_snap(&r, &mut s, None, raw);
        assert_eq!(s.get(RowName::Model), "default", "{raw}: no row cell is selected");
        assert_eq!(launch_args(&r, &s, None, false, None, raw, "").join(" "), format!("--model {raw}"));
    }
}

#[test]
fn a_family_the_model_order_leaves_out_falls_to_the_pin() {
    let mut r = four();
    r.apply_model_order(&["haiku".to_owned(), "opus".to_owned()]);
    let mut s = r.new_state();
    availability_snap(&r, &mut s, None, "sonnet");
    assert_eq!(s.get(RowName::Model), "opus1m");
    let mut no_opus = four();
    no_opus.apply_model_order(&["haiku".to_owned(), "fable".to_owned()]);
    let mut s = no_opus.new_state();
    availability_snap(&no_opus, &mut s, None, "sonnet");
    assert_eq!(
        s.get(RowName::Model),
        "haiku",
        "neither the family nor opus listed: the first listed"
    );
}

#[test]
fn an_unreadable_settings_default_snaps_to_the_opus_pin() -> std::io::Result<()> {
    let dir = std::env::temp_dir().join(format!("claude-auto-rs-snap-{}", crate::log::new_run_id()));
    std::fs::create_dir_all(&dir)?;
    let p = dir.join("settings.json");
    std::fs::write(&p, "{broken")?;
    let labels = crate::env::default_labels(&p);
    std::fs::remove_dir_all(&dir)?;
    let r = four();
    let mut s = r.new_state();
    availability_snap(&r, &mut s, None, labels.get(crate::env::MODEL_ID).map_or("", String::as_str));
    assert_eq!(s.get(RowName::Model), "opus1m");
    Ok(())
}

#[test]
fn each_row_maps_to_its_flag() {
    let r = four();
    assert_eq!(args(&r, |s| s.set(RowName::Model, "opus1m")), "--model opus[1m]");
    assert_eq!(args(&r, |s| s.set(RowName::Model, "sonnet1m")), "--model sonnet[1m]");
    assert_eq!(
        args(&r, |s| s.set(RowName::Permission, "bypass")),
        "--model opus[1m] --permission-mode bypassPermissions"
    );
    assert_eq!(
        args(&r, |s| s.set(RowName::Advisor, "off")),
        "--model opus[1m]",
        "off is an environment variable"
    );
    assert_eq!(args(&r, |s| s.set(RowName::Action, "continue")), "--model opus[1m] -c");
    assert_eq!(args(&r, |s| s.set(RowName::Action, "worktree")), "--model opus[1m] -w");
    assert_eq!(
        args(&r, |s| s.set(RowName::Action, "resume")),
        "--model opus[1m]",
        "resume without an id adds nothing"
    );
    assert_eq!(
        args(&r, |s| {
            s.set(RowName::Model, "opus1m");
            s.set(RowName::Effort, "ultracode");
            s.set(RowName::Advisor, "fable");
            s.set(RowName::Permission, "plan");
            s.set(RowName::Mode, "safe");
        }),
        "--model opus[1m] --effort ultracode --advisor fable --permission-mode plan --safe-mode"
    );
}

#[test]
fn resume_carries_id_and_fork() {
    let r = four();
    let mut s = r.new_state();
    s.set(RowName::Action, "resume");
    assert_eq!(
        launch_args(&r, &s, Some("abc123"), true, None, "", "").join(" "),
        "--model opus[1m] --resume abc123 --fork-session"
    );
}

#[test]
fn default_pins_opus_when_account_lacks_fable() {
    let r = four();
    let s = r.new_state();
    let none: Vec<String> = Vec::new();
    assert_eq!(
        launch_args(&r, &s, None, false, Some(&none), "fable", "").join(" "),
        "--model opus[1m]"
    );
    assert_eq!(
        launch_args(&r, &s, None, false, None, "fable", "").join(" "),
        "--model fable",
        "no information: the settings family"
    );
    let fable = vec!["fable".to_owned()];
    assert_eq!(
        launch_args(&r, &s, None, false, Some(&fable), "fable", "").join(" "),
        "--model fable"
    );
}

#[test]
fn a_hidden_model_row_still_pins_the_unavailable_default() {
    let mut r = four();
    r.apply_rows(&[RowName::Account, RowName::Effort]);
    let none: Vec<String> = Vec::new();
    assert_eq!(
        launch_args(&r, &r.new_state(), None, false, Some(&none), "fable", "").join(" "),
        "--model opus[1m]"
    );
}

fn pinned(p: &[(RowName, &str)]) -> BTreeMap<RowName, String> {
    p.iter().map(|(r, v)| (*r, (*v).to_owned())).collect()
}

#[test]
fn a_hidden_row_with_a_pinned_value_launches_as_if_picked_on_a_shown_row() {
    let values = [
        (RowName::Model, "fable"),
        (RowName::Effort, "high"),
        (RowName::Advisor, "opus"),
        (RowName::Permission, "bypass"),
        (RowName::Mode, "safe"),
    ];
    let shown = four();
    let picked = args(&shown, |s| values.iter().for_each(|(r, v)| s.set(*r, v)));
    let mut hidden = four();
    hidden.apply_rows(&[RowName::Account]);
    hidden.set_hidden_values(&pinned(&values));
    assert_eq!(args(&hidden, |_| {}), picked);
    assert_eq!(
        picked,
        "--model fable --effort high --advisor opus --permission-mode bypassPermissions --safe-mode"
    );
}

#[test]
fn a_pin_on_a_shown_row_or_no_pins_change_nothing() {
    let mut r = four();
    r.set_hidden_values(&pinned(&[(RowName::Effort, "high")]));
    assert_eq!(args(&r, |_| {}), "--model opus[1m]", "effort is shown: the screen picks it");
    let mut bare = four();
    bare.apply_rows(&[RowName::Account]);
    assert_eq!(
        bare.new_state(),
        four().new_state(),
        "no hiddenValues: every hidden row stays default"
    );
    assert_eq!(args(&bare, |_| {}), "--model opus[1m]");
}

#[test]
fn a_pin_wins_over_a_remembered_value_and_the_remote_pin_needs_the_remote_row() {
    let mut r = four();
    r.apply_rows(&[RowName::Account, RowName::Model]);
    r.set_hidden_values(&pinned(&[(RowName::Effort, "low"), (RowName::Remote, "off")]));
    let mut s = r.new_state();
    let prefs = crate::prefs::Prefs {
        account: Some("work".into()),
        profiles: [("work".to_owned(), serde_json::json!({"Effort": "max", "Model": "haiku"}))]
            .into_iter()
            .collect(),
        ..crate::prefs::Prefs::default()
    };
    crate::prefs::merge_prefs(&mut s, &prefs, &r, 0);
    assert_eq!(
        (s.get(RowName::Effort), s.get(RowName::Model), s.get(RowName::Remote)),
        ("low", "haiku", "off")
    );
    let mut no_remote = Roster::new(&[], false, None);
    no_remote.set_hidden_values(&pinned(&[(RowName::Remote, "off")]));
    assert_eq!(
        no_remote.new_state().get(RowName::Remote),
        "on",
        "remote feature off: no row, no pin"
    );
}

#[test]
fn a_pinned_model_of_a_family_the_account_lacks_snaps_like_a_remembered_one() {
    let mut r = four();
    r.apply_rows(&[RowName::Account]);
    r.set_hidden_values(&pinned(&[(RowName::Model, "fable")]));
    let mut s = r.new_state();
    availability_snap(&r, &mut s, Some(&[]), "fable");
    assert_eq!(s.get(RowName::Model), "opus1m");
    let none: Vec<String> = Vec::new();
    assert_eq!(
        launch_args(&r, &s, None, false, Some(&none), "fable", "").join(" "),
        "--model opus[1m]",
        "fable snaps to default, which pins opus on an account without fable (CS-231)"
    );
}

#[test]
fn step_wraps_and_skips_hidden_fable() {
    let r = four();
    let mut s = r.new_state();
    s.row = 2;
    let none: Vec<String> = Vec::new();
    let labels = DefaultLabels::new();
    let ctx = OptionText::plain(Some(&none), &labels);
    s.set(RowName::Model, "opus1m");
    step_launch_value(&r, &mut s, 1, &ctx);
    assert_eq!(s.get(RowName::Model), "haiku", "fable is hidden on this account; wraps");
    step_launch_value(&r, &mut s, -1, &ctx);
    assert_eq!(s.get(RowName::Model), "opus1m", "wraps backwards over the hidden fable");
}

#[test]
fn folded_twin_takes_the_default_slot_and_stepping_onto_it_stores_the_twin() {
    let r = four();
    let labels: DefaultLabels = [("Effort".to_owned(), "high".to_owned())].into();
    let ctx = OptionText::plain(None, &labels);
    let row = r.row(RowName::Effort).unwrap();
    assert_eq!(
        visible_row_values(&r, row, &ctx).join(" "),
        "low medium default xhigh max ultracode"
    );
    let mut s = r.new_state();
    s.row = 3;
    s.set(RowName::Effort, "medium");
    step_launch_value(&r, &mut s, 1, &ctx);
    assert_eq!(s.get(RowName::Effort), "high");
    assert!(is_hidden_row_value(&r, row, "high", &ctx));
}

#[test]
fn snap_resets_hidden_family_and_its_mark() {
    let r = four();
    let mut s = r.new_state();
    s.set(RowName::Model, "fable");
    s.restored = vec!["Model".into(), "Effort".into()];
    availability_snap(&r, &mut s, Some(&[]), "");
    assert_eq!(s.get(RowName::Model), "opus1m");
    assert_eq!(s.restored, ["Effort"]);
}

#[test]
fn honest_label_names_the_pin() {
    let r = four();
    assert_eq!(
        honest_default_label(&r, "default (Fable 5.1[1M])", Some(&[]), RowName::Model),
        "default (Opus 5.5[1M])"
    );
    assert_eq!(
        honest_default_label(&r, "fable", Some(&[]), RowName::Advisor),
        "opus",
        "CS-1044: the advisor pin, bare like the label came in"
    );
    assert_eq!(
        honest_default_label(&r, "default (fable)", Some(&[]), RowName::Advisor),
        "default (opus)"
    );
}

#[test]
fn family_match_catches_non_canonical_settings_ids() {
    for id in [
        "fable",
        "fable5",
        "fable_1m",
        "claude-fable-5-1[1m]",
        "default (fable5)",
        "Fable 5.1[1M]",
    ] {
        assert!(default_model_unavailable(id, Some(&[])), "{id} names fable (CS-232a)");
    }
    assert!(!default_model_unavailable("opus", Some(&[])));
    assert!(!default_model_unavailable("fable5", Some(&["fable".to_owned()])));
    assert!(!default_model_unavailable("fable5", None), "no information hides nothing");
}

#[test]
fn default_advisor_pins_opus_when_account_lacks_fable() {
    let r = four();
    let s = r.new_state();
    let none: Vec<String> = Vec::new();
    // The first pair is the resolved `--model`.
    let run = |avail: Option<&[String]>, adv: &str| launch_args(&r, &s, None, false, avail, "", adv)[2..].join(" ");
    assert_eq!(run(Some(&none), "fable5"), "--advisor opus");
    assert_eq!(run(None, "fable"), "", "no information pins nothing");
    assert_eq!(run(Some(&["fable".to_owned()]), "fable"), "");
    assert_eq!(run(Some(&none), "opus"), "");
    let mut off = r.new_state();
    off.set(RowName::Advisor, "off");
    assert_eq!(
        launch_args(&r, &off, None, false, Some(&none), "", "fable")[2..].join(" "),
        "",
        "off stays off"
    );
}

#[test]
fn launch_mode_table_is_valid_and_case_insensitive() {
    assert_eq!(
        launch_mode_table_errors(&LAUNCH_MODES, &PROJECT_SCREEN_OWN_KEYS),
        [] as [std::string::String; 0]
    );
    assert_eq!(launch_mode("RESUME").map(|m| m.flag), Some("--resume"));
    for k in ['w', 'h'] {
        let clash = [LaunchMode {
            hotkey: Some(k),
            ..LAUNCH_MODES[1]
        }];
        assert_eq!(
            launch_mode_table_errors(&clash, &PROJECT_SCREEN_OWN_KEYS).len(),
            1,
            "a mode on the project screen's {k} is refused"
        );
    }
}

#[test]
fn the_hide_keys_collide_with_no_project_screen_or_launch_mode_key() {
    for k in ['h', 'v'] {
        assert!(PROJECT_SCREEN_OWN_KEYS.contains(&k), "{k} is reserved on the project screen");
        assert!(LAUNCH_MODES.iter().all(|m| m.hotkey != Some(k)), "{k} is no launch-mode hotkey");
        assert_eq!(PROJECT_SCREEN_OWN_KEYS.iter().filter(|c| **c == k).count(), 1, "{k} is one key");
    }
}

#[test]
fn model_labels_from_catalog_keep_sonnet_bracketless() {
    let mut r = four();
    r.set_model_labels(
        &[
            ("opus".to_owned(), "Opus 6".to_owned()),
            ("sonnet".to_owned(), "Sonnet 6".to_owned()),
        ]
        .into(),
    );
    let row = r.row(RowName::Model).unwrap();
    assert_eq!(row.labels.get("opus1m").map(String::as_str), Some("Opus 6[1M]"));
    assert_eq!(row.labels.get("sonnet1m").map(String::as_str), Some("Sonnet 6"));
}
