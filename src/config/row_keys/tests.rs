//! `rows` and `hiddenValues` of a config that still names a retired row.

use std::collections::BTreeMap;

use crate::config::parse_config;
use crate::config::tests::ctx;
use crate::launch::RowName;

#[test]
fn a_config_naming_the_retired_advisor_row_loads_silently_and_keeps_the_rest() {
    let text = r#"{"rows":["account","Advisor","effort"],"hiddenValues":{"advisor":"off","effort":"high"}}"#;
    let cfg = parse_config(text, "x", &ctx());
    assert_eq!(cfg.warnings, [] as [String; 0]);
    assert_eq!(cfg.rows, Some(vec![RowName::Account, RowName::Effort]));
    assert_eq!(cfg.hidden_values, BTreeMap::from([(RowName::Effort, "high".to_owned())]));
    let only = parse_config(r#"{"rows":["advisor"],"hiddenValues":{"permission":"plan"}}"#, "x", &ctx());
    assert_eq!(only.warnings, [] as [String; 0]);
    assert_eq!(only.rows, Some(vec![RowName::Account]), "every other row stays hidden");
    assert_eq!(only.hidden_values, BTreeMap::from([(RowName::Permission, "plan".to_owned())]));
}
