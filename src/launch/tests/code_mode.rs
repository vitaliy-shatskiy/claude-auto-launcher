//! The code mode row: its child variable, its values, and that it adds no claude argument.

use super::*;

fn code_mode_child(value: &str) -> crate::types::ChildEnv {
    let mut s = four().new_state();
    s.set(RowName::CodeMode, value);
    let mut child = crate::types::ChildEnv::default();
    apply_child_env(&s, &mut child);
    child
}

#[test]
fn code_mode_on_and_off_set_the_child_variable() {
    for (value, expected) in [("on", "1"), ("off", "0")] {
        let child = code_mode_child(value);
        assert_eq!(child.vars, [(CODE_MODE_ENV.to_owned(), Some(expected.to_owned()))], "{value}");
    }
}

#[test]
fn code_mode_default_neither_sets_nor_removes_the_variable() {
    assert_eq!(code_mode_child("default").vars, Vec::new());
}

#[test]
fn code_mode_value_parses_in_any_case() {
    assert_eq!(code_mode_child("ON").vars, [(CODE_MODE_ENV.to_owned(), Some("1".to_owned()))]);
}

#[test]
fn code_mode_unknown_value_sets_nothing() {
    assert_eq!(code_mode_child("sideways").vars, Vec::new());
}

#[test]
fn code_mode_adds_no_claude_argument() {
    let r = four();
    let without = args(&r, |_| {});
    for value in ["on", "off"] {
        assert_eq!(args(&r, |s| s.set(RowName::CodeMode, value)), without, "{value}");
    }
}

#[test]
fn code_mode_row_steps_through_its_values_and_wraps() {
    let r = four();
    let labels = DefaultLabels::new();
    let ctx = OptionText::plain(None, &labels);
    let mut s = r.new_state();
    s.row = r.rows.iter().position(|d| d.name == RowName::CodeMode).unwrap();
    let mut seen = Vec::new();
    for _ in 0..3 {
        step_launch_value(&r, &mut s, 1, &ctx);
        seen.push(s.get(RowName::CodeMode).to_owned());
    }
    assert_eq!(seen, ["on", "off", "default"]);
}
