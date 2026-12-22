//! The model catalog read out of the installed `claude.exe`. The binary embeds one
//! `{id:"...",family:"...",display_name:"..."}` record per model and a `latest_per_family:{...}`
//! map, exactly what each alias starts. A build without them (bytecode, 2.1.354 on) is read from
//! its provider ids, the highest per family. The scan is cached per binary (path, size, write
//! time); every failure degrades to the static labels, which name no version.

use std::collections::BTreeMap;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::SystemTime;

use regex::bytes::Regex;
use serde_json::{Value, json};

/// What the row says when the binary cannot be read: no version, a guessed one goes stale with
/// the next release. Same four families, same order, always.
pub(crate) const STATIC_FAMILY_LABELS: [(&str, &str); 4] = [("fable", "Fable"), ("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")];

const CHUNK_BYTES: usize = 8 << 20;
/// Bytes at the end of a chunk an id may still continue into (`claude-opus-5-` + `6`).
const OPEN_TAIL: usize = 2;
const OVERLAP_BYTES: usize = 64 << 10;

#[expect(clippy::expect_used, reason = "constant patterns, proven by every test run")]
static RECORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?-u)\{id:"(claude-[a-z0-9.-]+)",family:"([a-z]+)",display_name:"([^"\\]+)""#).expect("record pattern"));
#[expect(clippy::expect_used, reason = "constant patterns, proven by every test run")]
static LATEST: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?-u)latest_per_family:\{((?:[a-z]+:"claude-[a-z0-9.-]+",?)+)\}"#).expect("latest pattern"));
#[expect(clippy::expect_used, reason = "constant patterns, proven by every test run")]
static PAIR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?-u)([a-z]+):"([^"]+)""#).expect("pair pattern"));
/// `[provider.]anthropic.` (group 1, optional), family, major, minor; stops at any non-digit, so
/// `[1m]`, `-v1` and a packed neighbour (`claude-opus-5-6claude-opus-4-8`) fall away.
/// `None` never happens for this constant pattern (every test run compiles it); it reads as no ids.
static MODEL_ID: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?-u)(anthropic\.)?claude-([a-z]+)-([0-9]+)(?:-([0-9]+))?").ok());

/// family -> latest id, id -> display name. Empty maps, never absent, when the text has nothing.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Catalog {
    pub(crate) latest: BTreeMap<String, String>,
    pub(crate) names: BTreeMap<String, String>,
}

/// Where a catalog came from: the launcher mentions only the (slow) rescan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    Cache,
    Binary,
}

/// Latin-1: one byte = one char, so a record never shifts on invalid UTF-8.
fn latin1(b: &[u8]) -> String {
    b.iter().map(|&c| char::from(c)).collect()
}

/// `[hit - before, hit + anchor + after]` around each ordinal occurrence,
/// clipped. Keeps the regexes off the bulk of a 200 MB scan.
pub(crate) fn anchor_windows<'a>(text: &'a [u8], anchor: &str, before: usize, after: usize) -> Vec<&'a [u8]> {
    let Ok(finder) = Regex::new(&format!("(?-u){}", regex::escape(anchor))) else {
        return Vec::new();
    };
    finder
        .find_iter(text)
        .filter_map(|m| text.get(m.start().saturating_sub(before)..(m.end() + after).min(text.len())))
        .collect()
}

/// The catalog records in a run of bytes.
pub(crate) fn from_text(text: &[u8], into: &mut Catalog) {
    for w in anchor_windows(text, "display_name:\"", 160, 120) {
        for c in RECORD.captures_iter(w) {
            into.names.insert(latin1(&c[1]), latin1(&c[3]));
        }
    }
    for w in anchor_windows(text, "latest_per_family:{", 0, 600) {
        for c in LATEST.captures_iter(w) {
            for p in PAIR.captures_iter(&c[1]) {
                into.latest.insert(latin1(&p[1]), latin1(&p[2]));
            }
        }
    }
    provider_ids(text, into, OPEN_TAIL);
}

/// Chunked, the tail of each chunk carried into the next so a
/// record straddling a boundary is seen whole.
pub(crate) fn from_binary(path: &Path, chunk: usize, overlap: usize) -> std::io::Result<Catalog> {
    let mut f = std::fs::File::open(path)?;
    let mut cat = Catalog::default();
    let mut buf = vec![0u8; chunk];
    let mut text: Vec<u8> = Vec::new();
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            provider_ids(&text, &mut cat, 0);
            finish(&mut cat);
            return Ok(cat);
        }
        text.extend_from_slice(buf.get(..n).unwrap_or_default());
        from_text(&text, &mut cat);
        let keep = text.len().min(overlap);
        text.drain(..text.len() - keep);
    }
}

/// `major` and `minor` of an id, `None` past two digits: a longer run after the major is a date
/// (`claude-opus-4-20250514` is Opus 4), a longer major is no model id at all.
fn version(c: &regex::bytes::Captures<'_>) -> Option<(u32, Option<u32>)> {
    let num = |i| {
        c.get(i)
            .map(|m| latin1(m.as_bytes()))
            .filter(|s| s.len() <= 2)
            .and_then(|s| s.parse().ok())
    };
    Some((num(3)?, num(4)))
}

/// The canonical id and the label the row shows for it: `claude-opus-5-6`, `Opus 5.6`.
fn id_and_label(family: &str, major: u32, minor: Option<u32>) -> (String, String) {
    let mut name = family.chars();
    let title: String = name.next().map(|f| f.to_ascii_uppercase()).into_iter().chain(name).collect();
    match minor {
        Some(m) => (format!("claude-{family}-{major}-{m}"), format!("{title} {major}.{m}")),
        None => (format!("claude-{family}-{major}"), format!("{title} {major}")),
    }
}

/// Builds without readable records (2.1.354 ships bytecode): an id counts only in its provider form
/// (`us.anthropic.claude-opus-5-6`), so a bare id in some list (a refusal fallback, a gated
/// preview) cannot pass for a model the build starts. A hit touching the end of `text` may be cut
/// short (`-5` of `-5-6`): the next chunk carries it whole; the file's end is read with `open_tail` 0.
fn provider_ids(text: &[u8], into: &mut Catalog, open_tail: usize) {
    let Some(re) = MODEL_ID.as_ref() else { return };
    for c in re.captures_iter(text) {
        let complete = c.get(0).is_some_and(|m| m.end().saturating_add(open_tail) <= text.len());
        if !complete || c.get(1).is_none() {
            continue;
        }
        if let Some((major, minor)) = version(&c) {
            let (id, label) = id_and_label(&latin1(&c[2]), major, minor);
            into.names.entry(id).or_insert(label);
        }
    }
}

/// Families `latest_per_family` did not name: the highest known id of each.
fn finish(cat: &mut Catalog) {
    let mut best: BTreeMap<String, ((u32, u32), String)> = BTreeMap::new();
    for id in cat.names.keys() {
        let Some(c) = MODEL_ID
            .as_ref()
            .and_then(|re| re.captures(id.as_bytes()))
            .filter(|c| c.get(1).is_none() && c[0].len() == id.len())
        else {
            continue;
        };
        let Some((major, minor)) = version(&c) else { continue };
        let key = (major, minor.unwrap_or(0));
        let fam = latin1(&c[2]);
        if best.get(&fam).is_none_or(|(k, _)| key > *k) {
            best.insert(fam, (key, id.clone()));
        }
    }
    for (fam, (_, id)) in best {
        cat.latest.entry(fam).or_insert(id);
    }
}

fn ticks(t: SystemTime) -> i128 {
    const UNIX_EPOCH_TICKS: i128 = 621_355_968_000_000_000;
    match t.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(d) => UNIX_EPOCH_TICKS + i128::try_from(d.as_nanos() / 100).unwrap_or(0),
        Err(e) => UNIX_EPOCH_TICKS - i128::try_from(e.duration().as_nanos() / 100).unwrap_or(0),
    }
}

/// `'{FullName}|{Length}|{LastWriteTimeUtc.Ticks}'`: the PowerShell launcher's key, so both
/// launchers share one cache file.
fn cache_key(bin: &Path) -> Option<String> {
    let m = std::fs::metadata(bin).ok()?;
    let full = std::path::absolute(bin).ok()?.to_string_lossy().into_owned();
    Some(format!(
        "{}|{}|{}",
        full.strip_prefix(r"\\?\").unwrap_or(&full),
        m.len(),
        ticks(m.modified().ok()?)
    ))
}

fn string_map(v: Option<&Value>) -> BTreeMap<String, String> {
    v.and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
                .collect()
        })
        .unwrap_or_default()
}

fn read_cache(cache: &Path, key: &str) -> Option<Catalog> {
    let text = std::fs::read_to_string(cache).ok()?;
    let v: Value = serde_json::from_str(text.trim_start_matches('\u{feff}')).ok()?;
    let latest = string_map(v.get("Latest"));
    (v.get("Key").and_then(Value::as_str) == Some(key) && !latest.is_empty()).then(|| Catalog {
        latest,
        names: string_map(v.get("Names")),
    })
}

/// From the cache when the binary is unchanged, else a fresh scan (written
/// back). Preview answers from the cache and stops there: the scan writes. `None` = static labels.
pub(crate) fn load(bin: &Path, cache: &Path, preview: bool) -> Option<(Catalog, Source)> {
    if !bin.exists() {
        return None;
    }
    let key = cache_key(bin)?;
    if let Some(c) = read_cache(cache, &key) {
        return Some((c, Source::Cache));
    }
    if preview {
        return None;
    }
    let cat = from_binary(bin, CHUNK_BYTES, OVERLAP_BYTES).ok()?;
    if cat.latest.is_empty() {
        return None;
    }
    let body = json!({ "Key": key, "Latest": cat.latest, "Names": cat.names });
    if serde_json::to_string_pretty(&body)
        .map_err(std::io::Error::other)
        .and_then(|t| crate::atomic_file::write_atomic(cache, t.as_bytes()))
        .is_err()
    {
        // An unwritable cache costs the next launch a rescan, never this one its labels.
    }
    Some((cat, Source::Binary))
}

/// Wherever `claude` resolves, else the native install path.
pub(crate) fn bin_path(home: &Path) -> PathBuf {
    let path = std::env::var("PATH").unwrap_or_default();
    let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
    crate::invocation::find_on_path("claude", &path, &pathext).unwrap_or_else(|| home.join(r".local\bin\claude.exe"))
}

/// Family -> what its alias starts today; the static table fills the rest.
pub(crate) fn family_labels(cat: Option<&Catalog>) -> Vec<(String, String)> {
    STATIC_FAMILY_LABELS
        .iter()
        .map(|(fam, fallback)| {
            let live = cat
                .and_then(|c| c.latest.get(*fam))
                .and_then(|id| cat.and_then(|c| c.names.get(id)));
            ((*fam).to_owned(), live.map_or_else(|| (*fallback).to_owned(), Clone::clone))
        })
        .collect()
}

/// Sonnet's 1M context is native, the bracket would say nothing.
pub(crate) fn bracket_1m(family: &str) -> &'static str {
    if family.eq_ignore_ascii_case("sonnet") { "" } else { "[1M]" }
}

fn strip_1m(raw: &str) -> String {
    let lower = raw.to_lowercase();
    let mut out = String::new();
    let mut rest = (raw, lower.as_str());
    while let Some(i) = rest.1.find("[1m]") {
        out.push_str(rest.0.get(..i).unwrap_or_default());
        rest = (rest.0.get(i + 4..).unwrap_or_default(), rest.1.get(i + 4..).unwrap_or_default());
    }
    out.push_str(rest.0);
    out.trim().to_owned()
}

/// An exact catalog id inside the value wins (longest first, so
/// `claude-fable-5` cannot shadow `claude-fable-5-1`); a bare alias falls to its family's label;
/// anything else renders as itself, cut to 24 characters.
pub(crate) fn friendly(raw: &str, cat: Option<&Catalog>) -> String {
    if raw.is_empty() {
        return String::new();
    }
    let has_1m = raw.to_lowercase().contains("[1m]");
    let base = strip_1m(raw);
    let lower = base.to_lowercase();
    let by_id = cat.and_then(|c| {
        c.names
            .iter()
            .filter(|(id, _)| lower.contains(&id.to_lowercase()))
            .max_by_key(|(id, _)| id.len())
            .map(|(_, n)| n.clone())
    });
    let found = by_id.or_else(|| {
        family_labels(cat)
            .into_iter()
            .find(|(fam, _)| lower.contains(fam.as_str()))
            .map(|(_, l)| l)
    });
    let Some(mut name) = found else {
        if raw.chars().count() > 24 {
            return raw.chars().take(23).chain(['\u{2026}']).collect();
        }
        return raw.to_owned();
    };
    if has_1m {
        name.push_str(bracket_1m(if lower.contains("sonnet") { "sonnet" } else { "" }));
    }
    name
}

#[cfg(test)]
mod tests;
