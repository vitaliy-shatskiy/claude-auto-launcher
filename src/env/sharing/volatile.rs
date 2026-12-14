//! Which differences between two copies of a shared file are an account's own choice (its model and effort).

use std::path::Path;

use serde_json::Value;

use crate::env::sorted_json;

/// Keys an account may hold on its own: a copy differing ONLY in these stays a separate file.
/// `block.*.key` is that key of every entry in the block.
const VOLATILE: &[(&str, &[&str])] = &[(
    "settings.json",
    &["model", "effortLevel", "advisorModel", "modelSettings.*.effortLevel"],
)];

fn read_json(p: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(p).ok()?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()
}

/// Takes a volatile key out of a copy. An entry or a block that `block.*.key` leaves empty goes too, so a
/// model only one copy names is no difference.
fn take_volatile(o: &mut serde_json::Map<String, Value>, key: &str) -> Value {
    let Some((block, leaf)) = key.split_once(".*.") else {
        return o.remove(key).unwrap_or(Value::Null);
    };
    let mut held = serde_json::Map::new();
    if let Some(Value::Object(entries)) = o.get_mut(block) {
        entries.retain(|name, entry| {
            let Value::Object(e) = entry else { return true };
            if let Some(v) = e.remove(leaf) {
                held.insert(name.clone(), v);
            }
            !e.is_empty()
        });
        if entries.is_empty() {
            o.remove(block);
        }
    }
    Value::Object(held)
}

/// The two copies differ in at least one volatile key and in
/// nothing else. Unparseable content, or any other difference, is not volatile-only.
pub(super) fn volatile_only_difference(name: &str, a: &Path, b: &Path) -> bool {
    let Some((_, keys)) = VOLATILE.iter().find(|(n, _)| *n == name) else {
        return false;
    };
    if !Path::new(name).extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
        return false;
    }
    let (Some(Value::Object(mut a)), Some(Value::Object(mut b))) = (read_json(a), read_json(b)) else {
        return false;
    };
    let mut differs = false;
    for k in *keys {
        let (va, vb) = (take_volatile(&mut a, k), take_volatile(&mut b, k));
        differs |= sorted_json(&va) != sorted_json(&vb);
    }
    differs && sorted_json(&Value::Object(a)) == sorted_json(&Value::Object(b))
}

#[cfg(test)]
mod tests;
