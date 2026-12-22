//! The config keys that name launch rows. Exports `row_list` (`rows`) and `hidden_values`
//! (`hiddenValues`); both read past a retired row's name.

use std::collections::BTreeMap;

use serde_json::Value;

use super::{name_list, ps_str};
use crate::launch::{CONFIG_ROWS, Roster, RowName};

/// `rows`: account is always drawn, first when unlisted.
pub(super) fn row_list(raw: &Value, warnings: &mut Vec<String>) -> Option<Vec<RowName>> {
    let lower: Vec<String> = CONFIG_ROWS.iter().map(|r| r.key()).collect();
    let known: Vec<(&str, RowName)> = lower.iter().map(String::as_str).zip(CONFIG_ROWS).collect();
    let current = match raw {
        Value::Array(items) => {
            let kept: Vec<Value> = items.iter().filter(|v| !RowName::is_retired(ps_str(v).trim())).cloned().collect();
            if kept.is_empty() && !items.is_empty() {
                // Only retired rows were listed: still a list, so every other row stays hidden.
                return Some(vec![RowName::Account]);
            }
            Value::Array(kept)
        }
        other => other.clone(),
    };
    let mut rows = name_list(&current, "rows", "row name(s)", &known, warnings)?;
    if !rows.contains(&RowName::Account) {
        rows.insert(0, RowName::Account);
    }
    Some(rows)
}

/// `hiddenValues`: row name -> one of that row's values (account excluded); a bad entry warns and
/// is skipped. Checked against the model row as `modelOrder` leaves it.
pub(super) fn hidden_values(raw: &Value, model_order: Option<&[String]>, warnings: &mut Vec<String>) -> BTreeMap<RowName, String> {
    let mut out = BTreeMap::new();
    let Value::Object(map) = raw else {
        warnings.push("hiddenValues must be an object of row name -> value; ignored".into());
        return out;
    };
    let catalog = Roster::catalog(model_order);
    for (key, v) in map {
        if RowName::is_retired(key) {
            continue;
        }
        let value = ps_str(v);
        let def = RowName::parse(key)
            .filter(|r| CONFIG_ROWS.contains(r) && *r != RowName::Account)
            .and_then(|r| catalog.def(r));
        let Some(def) = def else {
            warnings.push(format!("hiddenValues: '{key}' is not a row that can be hidden; ignored"));
            continue;
        };
        match def.canonical(&value) {
            Some(c) => {
                out.insert(def.name, c.to_owned());
            }
            None => warnings.push(format!(
                "hiddenValues: '{value}' is not a {key} value ({}); ignored",
                def.values.join(", ")
            )),
        }
    }
    out
}

#[cfg(test)]
mod tests;
