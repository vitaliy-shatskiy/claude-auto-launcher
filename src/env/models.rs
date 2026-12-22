//! The model catalog read out of the installed `claude.exe`. The binary embeds one
//! `{id:"...",family:"...",display_name:"..."}` record per model and a `latest_per_family:{...}`
//! map, exactly what each alias starts. A build without them (bytecode, 2.1.352 on) is read from
//! its provider ids, the highest per family, unless they leave a doubt. The scan is cached per
//! binary (path, size, write time) and scan rule; every failure degrades to the static labels,
//! which name no version.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::SystemTime;

use regex::bytes::Regex;
use serde_json::{Value, json};

/// What the row says when the binary cannot be read: no version, a guessed one goes stale with
/// the next release. Same four families, same order, always.
pub(crate) const STATIC_FAMILY_LABELS: [(&str, &str); 4] = [("fable", "Fable"), ("opus", "Opus"), ("sonnet", "Sonnet"), ("haiku", "Haiku")];

/// Part of the cache key: raise it with every change of what a scan reads out of the same binary.
const SCAN_REVISION: u32 = 2;
const CHUNK_BYTES: usize = 8 << 20;
/// Bytes at the end of a chunk an id may still continue into (`claude-opus-5-` + `6`).
const OPEN_TAIL: usize = 2;
const OVERLAP_BYTES: usize = 64 << 10;
const PROVIDER_PREFIX: &str = "anthropic.";

#[expect(clippy::expect_used, reason = "constant patterns, proven by every test run")]
fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("constant pattern")
}

static RECORD: LazyLock<Regex> =
    LazyLock::new(|| pattern(r#"(?-u)\{id:"(claude-[a-z0-9.-]+)",family:"([a-z]+)",display_name:"([^"\\]+)""#));
static LATEST: LazyLock<Regex> = LazyLock::new(|| pattern(r#"(?-u)latest_per_family:\{((?:[a-z]+:"claude-[a-z0-9.-]+",?)+)\}"#));
static PAIR: LazyLock<Regex> = LazyLock::new(|| pattern(r#"(?-u)([a-z]+):"([^"]+)""#));
/// `[provider.]anthropic.` (group 1, optional), family, major, minor; stops at any non-digit, so
/// `[1m]`, `-v1` and a packed neighbour (`claude-opus-5-6claude-opus-4-8`) fall away.
static ID_PATTERN: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?-u)(anthropic\.)?claude-([a-z]+)-([0-9]+)(?:-([0-9]+))?"));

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
}

/// Chunked, the tail of each chunk carried into the next so a
/// record straddling a boundary is seen whole.
pub(crate) fn from_binary(path: &Path, chunk: usize, overlap: usize) -> std::io::Result<Catalog> {
    let mut f = std::fs::File::open(path)?;
    let mut cat = Catalog::default();
    let mut ids = SeenIds::default();
    let mut cut_head = 0;
    let mut buf = vec![0u8; chunk];
    let mut text: Vec<u8> = Vec::new();
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            ids.read(&text, cut_head, 0);
            finish(&mut cat, ids);
            return Ok(cat);
        }
        text.extend_from_slice(buf.get(..n).unwrap_or_default());
        from_text(&text, &mut cat);
        ids.read(&text, cut_head, OPEN_TAIL);
        if text.len() > overlap {
            text.drain(..text.len() - overlap);
            cut_head = PROVIDER_PREFIX.len();
        }
    }
}

/// The versions sort within a family, so the last id of a family is its highest.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct ModelId {
    family: String,
    major: u32,
    minor: Option<u32>,
}

impl ModelId {
    /// `None` when a digit run is neither a number of 1-2 digits nor, after the major, a date
    /// (`claude-opus-4-20250514` is Opus 4): the string table has no separators, so digits of the
    /// next string (`claude-opus-5-6` + `1020User`) read as part of the id.
    fn parse(c: &regex::bytes::Captures<'_>) -> Option<Self> {
        let number = |run: &str| run.parse().ok().filter(|_| run.len() <= 2);
        let minor = match c.get(4).map(|m| latin1(m.as_bytes())) {
            Some(run) if run.len() == 8 && run.starts_with("20") => None,
            Some(run) => Some(number(&run)?),
            None => None,
        };
        Some(Self {
            family: latin1(&c[2]),
            major: number(&latin1(&c[3]))?,
            minor,
        })
    }

    /// The canonical id and the label the row shows for it: `claude-opus-5-6`, `Opus 5.6`.
    fn id_and_label(&self) -> (String, String) {
        let Self { family, major, minor } = self;
        let mut name = family.chars();
        let title: String = name.next().map(|f| f.to_ascii_uppercase()).into_iter().chain(name).collect();
        match minor {
            Some(m) => (format!("claude-{family}-{major}-{m}"), format!("{title} {major}.{m}")),
            None => (format!("claude-{family}-{major}"), format!("{title} {major}")),
        }
    }
}

/// The ids of a build without readable records. Only a provider id (`us.anthropic.claude-opus-5-6`)
/// names a model the build starts: a bare one may sit in some list (a refusal fallback, a gated
/// preview). The bare ones confirm it: one packed digit can pass for a version (`-5-6` + `3D view`
/// = 5.63), and the same id elsewhere in the table has another neighbour.
#[derive(Debug, Default)]
struct SeenIds {
    provider: BTreeSet<ModelId>,
    bare: BTreeSet<ModelId>,
    /// Families with an unreadable provider id: the highest readable one may be an older model.
    unsure: BTreeSet<String>,
}

impl SeenIds {
    /// A hit touching the end of `text` may be cut short (`-5` of `-5-6`): the next chunk carries
    /// it whole; the file's end is read with `open_tail` 0. A hit in the first `cut_head` bytes may
    /// have lost its `anthropic.` to the cut: the chunk before had it whole.
    fn read(&mut self, text: &[u8], cut_head: usize, open_tail: usize) {
        for c in ID_PATTERN.captures_iter(text) {
            let whole = c
                .get(0)
                .is_some_and(|m| m.start() >= cut_head && m.end().saturating_add(open_tail) <= text.len());
            if !whole {
                continue;
            }
            match (ModelId::parse(&c), c.get(1).is_some()) {
                (Some(id), true) => {
                    self.provider.insert(id);
                }
                (Some(id), false) => {
                    self.bare.insert(id);
                }
                (None, true) => {
                    self.unsure.insert(latin1(&c[2]));
                }
                (None, false) => {}
            }
        }
    }
}

/// Families `latest_per_family` did not name: the highest known id of each. A family whose highest
/// provider id has no bare twin, or with an unreadable one, gets nothing: the row names it alone.
fn finish(cat: &mut Catalog, ids: SeenIds) {
    let SeenIds {
        provider,
        bare,
        mut unsure,
    } = ids;
    let highest: BTreeMap<&str, &ModelId> = provider.iter().map(|id| (id.family.as_str(), id)).collect();
    unsure.extend(highest.into_values().filter(|id| !bare.contains(id)).map(|id| id.family.clone()));
    for id in provider.iter().filter(|id| !unsure.contains(&id.family)) {
        let (id, label) = id.id_and_label();
        cat.names.entry(id).or_insert(label);
    }
    let known: BTreeMap<ModelId, String> = cat
        .names
        .keys()
        .filter_map(|name| {
            let c = ID_PATTERN.captures(name.as_bytes()).filter(|c| c[0].len() == name.len())?;
            Some((ModelId::parse(&c)?, name.clone()))
        })
        .collect();
    let latest: BTreeMap<String, String> = known.into_iter().map(|(id, name)| (id.family, name)).collect();
    for (family, id) in latest {
        if !unsure.contains(&family) {
            cat.latest.entry(family).or_insert(id);
        }
    }
}

fn ticks(t: SystemTime) -> i128 {
    const UNIX_EPOCH_TICKS: i128 = 621_355_968_000_000_000;
    match t.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(d) => UNIX_EPOCH_TICKS + i128::try_from(d.as_nanos() / 100).unwrap_or(0),
        Err(e) => UNIX_EPOCH_TICKS - i128::try_from(e.duration().as_nanos() / 100).unwrap_or(0),
    }
}

/// `{full path}|{length}|{write time in .NET ticks}|scan{revision}`.
fn cache_key(bin: &Path) -> Option<String> {
    let m = std::fs::metadata(bin).ok()?;
    let full = std::path::absolute(bin).ok()?.to_string_lossy().into_owned();
    Some(format!(
        "{}|{}|{}|scan{SCAN_REVISION}",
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
