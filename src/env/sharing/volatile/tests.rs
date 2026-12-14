//! The effort Claude Code keeps per model in `modelSettings` is an account's own choice; what sits beside it is shared.

use super::volatile_only_difference;
use crate::env::sharing::tests::Tree;

#[test]
fn only_the_effort_of_a_model_is_an_accounts_own() {
    let t = Tree::new("model-effort");
    let dir = t.dir("copies");
    let (work, own) = (dir.join("work.json"), dir.join("own.json"));
    std::fs::write(&work, r#"{"modelSettings":{"opus":{"effortLevel":"medium"}}}"#).unwrap();
    for (text, separate) in [
        (r#"{"modelSettings":{"opus":{"effortLevel":"high"}}}"#, true),
        (
            r#"{"modelSettings":{"opus":{"effortLevel":"medium"},"fable":{"effortLevel":"high"}}}"#,
            true,
        ),
        (r#"{"modelSettings":{"opus":{}}}"#, true),
        ("{}", true),
        (
            r#"{"modelSettings":{"opus":{"autoCompactWindow":200000,"effortLevel":"high"}}}"#,
            false,
        ),
        (r#"{"modelSettings":{"opus":{"effortLevel":"medium"}}}"#, false),
    ] {
        std::fs::write(&own, text).unwrap();
        assert_eq!(volatile_only_difference("settings.json", &work, &own), separate, "{text}");
    }
}
