//! The effort Claude Code keeps per model in `modelSettings` is an account's own choice; what sits beside it is shared.

use super::volatile_only_difference;

#[test]
fn only_the_effort_of_a_model_is_an_accounts_own() {
    let dir = std::env::temp_dir().join(format!("claude-auto-rs-volatile-{}", crate::log::new_run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (work, own) = (dir.join("work.json"), dir.join("own.json"));
    std::fs::write(
        &work,
        r#"{"modelSettings":{"opus":{"autoCompactWindow":550000,"effortLevel":"medium"}}}"#,
    )
    .unwrap();
    for (text, separate) in [
        (
            r#"{"modelSettings":{"opus":{"autoCompactWindow":550000,"effortLevel":"high"}}}"#,
            true,
        ),
        (r#"{"modelSettings":{"opus":{"autoCompactWindow":550000}}}"#, true),
        (
            r#"{"modelSettings":{"fable":{"effortLevel":"high"},"opus":{"autoCompactWindow":550000,"effortLevel":"medium"}}}"#,
            true,
        ),
        (
            r#"{"modelSettings":{"opus":{"autoCompactWindow":200000,"effortLevel":"high"}}}"#,
            false,
        ),
        (
            r#"{"modelSettings":{"opus":{"autoCompactWindow":550000,"effortLevel":"medium"}}}"#,
            false,
        ),
    ] {
        std::fs::write(&own, text).unwrap();
        assert_eq!(volatile_only_difference("settings.json", &work, &own), separate, "{text}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
