//! The model catalog: the record format, the provider-id fallback of a bytecode build, the cache.

use super::*;

const FIXTURE: &str = concat!(
    r#"junk{a:1}{id:"claude-fable-5",family:"fable",display_name:"Fable 5",knowledge_cutoff:"x"},"#,
    r#"{id:"claude-fable-5-1",family:"fable",display_name:"Fable 5.1",knowledge_cutoff:"June 2026"},"#,
    r#"{id:"claude-opus-4-8",family:"opus",display_name:"Opus 4.8"},{id:"claude-opus-5",family:"opus",display_name:"Opus 5"},"#,
    r#"{id:"claude-sonnet-5",family:"sonnet",display_name:"Sonnet 5"},{id:"claude-haiku-4-5",family:"haiku",display_name:"Haiku 4.5"}"#,
    r#"more junk latest_per_family:{fable:"claude-fable-5-1",opus:"claude-opus-5",sonnet:"claude-sonnet-5",haiku:"claude-haiku-4-5"},alias_migration"#
);

fn cat() -> Catalog {
    let mut c = Catalog::default();
    from_text(FIXTURE.as_bytes(), &mut c);
    c
}

fn label(cat: Option<&Catalog>, fam: &str) -> String {
    family_labels(cat).into_iter().find(|(f, _)| f == fam).map(|(_, l)| l).unwrap()
}

#[test]
fn friendly_names_without_a_catalog() {
    assert_eq!(friendly("claude-fable-5-1[1m]", None), "Fable[1M]");
    assert_eq!(friendly("fable", None), "Fable");
    assert_eq!(friendly("opus[1m]", None), "Opus[1M]");
    assert_eq!(friendly("claude-sonnet-4-6", None), "Sonnet", "no catalog: no version is guessed");
    assert_eq!(
        friendly("sonnet[1m]", None),
        "Sonnet",
        "a saved sonnet[1m] default draws no [1M] bracket"
    );
    assert_eq!(friendly("haiku", None), "Haiku");
    let long = "some-unknown-model-id-xyz-12345678";
    let cut = friendly(long, None);
    assert!(
        cut.chars().count() <= 24 && long.starts_with(cut.trim_end_matches('\u{2026}')),
        "{cut}"
    );
}

#[test]
fn the_catalog_parser_reads_records_and_the_latest_map() {
    let c = cat();
    assert_eq!(c.latest.get("fable").map(String::as_str), Some("claude-fable-5-1"));
    assert_eq!(c.names.len(), 6);
    assert_eq!(c.names.get("claude-fable-5-1").map(String::as_str), Some("Fable 5.1"));
    let mut empty = Catalog::default();
    from_text(b"nothing here", &mut empty);
    assert_eq!(empty, Catalog::default());
}

#[test]
fn family_labels_follow_the_catalog_and_fall_back() {
    let c = cat();
    assert_eq!(label(Some(&c), "fable"), "Fable 5.1");
    assert_eq!(label(Some(&c), "opus"), "Opus 5");
    assert_eq!(label(None, "fable"), "Fable");
    let partial = Catalog {
        latest: [("fable".to_owned(), "claude-fable-9".to_owned())].into(),
        names: BTreeMap::new(),
    };
    assert_eq!(
        label(Some(&partial), "fable"),
        "Fable",
        "a latest id with no display name keeps the static label"
    );
    assert_eq!(
        family_labels(None).iter().map(|(f, _)| f.as_str()).collect::<Vec<_>>(),
        ["fable", "opus", "sonnet", "haiku"]
    );
}

#[test]
fn friendly_names_with_a_catalog() {
    let c = cat();
    assert_eq!(friendly("fable[1m]", Some(&c)), "Fable 5.1[1M]");
    assert_eq!(
        friendly("claude-fable-5[1m]", Some(&c)),
        "Fable 5[1M]",
        "a pinned older id is NOT shadowed"
    );
    assert_eq!(friendly("us.anthropic.claude-opus-4-8", Some(&c)), "Opus 4.8");
    assert_eq!(friendly("sonnet", Some(&c)), "Sonnet 5");
    assert_eq!(friendly("sonnet[1m]", Some(&c)), "Sonnet 5");
}

/// A 2.1.354-style build: no records, only ids, packed back to back as a bytecode string table
/// packs them, each winner in its provider and its bare form. `claude-opus-9-9` has no provider
/// twin, so it is not a model this build starts.
const BYTECODE: &[u8] = b"\x00us.anthropic.claude-opus-4-5-20251101-v1:0\x01us.anthropic.claude-opus-5-6\x02\
    claude-sonnet-4-5claude-opus-5-6claude-opus-4-8[1m]\x00claude-haiku-5-5claude-sonnet-5-6tier_8_40\x00\
    claude-fable-5-2tier_4_20\x00information.us.anthropic.claude-sonnet-5-6original\
    \x00us.anthropic.claude-sonnet-5\x00bundleus.anthropic.claude-fable-5-2\x00us.anthropic.claude-haiku-5-5us\
    \x00us.anthropic.claude-opus-4-20250514-v1:0\x00claude-opus-9-9\x00global.anthropic.claude-fable-5-1[1m]\x00tail";

fn scanned(text: &[u8]) -> Catalog {
    let mut c = Catalog::default();
    from_text(text, &mut c);
    let mut ids = SeenIds::default();
    ids.read(text, 0, 0);
    finish(&mut c, ids);
    c
}

#[test]
fn a_build_without_records_is_read_from_its_provider_ids() {
    let c = scanned(BYTECODE);
    let labels: Vec<String> = family_labels(Some(&c)).into_iter().map(|(_, l)| l).collect();
    assert_eq!(labels, ["Fable 5.2", "Opus 5.6", "Sonnet 5.6", "Haiku 5.5"]);
    assert_eq!(c.latest.get("opus").map(String::as_str), Some("claude-opus-5-6"));
    assert_eq!(friendly("opus[1m]", Some(&c)), "Opus 5.6[1M]");
    assert_eq!(
        friendly("claude-opus-4-5", Some(&c)),
        "Opus 4.5",
        "a pinned older id keeps its own label"
    );
    assert!(
        !c.names.contains_key("claude-opus-9-9"),
        "a bare id with no provider twin is no candidate"
    );
}

#[test]
fn provider_id_edge_cases() {
    // (text, family, the id that family's alias is read to start; `None` = the plain family name)
    let cases: [(&[u8], &str, Option<&str>); 16] = [
        (
            b"us.anthropic.claude-opus-4-5-20251101-v1 claude-opus-4-5 ",
            "opus",
            Some("claude-opus-4-5"),
        ),
        (
            b"us.anthropic.claude-opus-4-20250514-v1 claude-opus-4 ",
            "opus",
            Some("claude-opus-4"),
        ),
        (b"us.anthropic.claude-opus-5 claude-opus-5 ", "opus", Some("claude-opus-5")),
        (
            b"us.anthropic.claude-opus-5-6[1m] claude-opus-5-6 ",
            "opus",
            Some("claude-opus-5-6"),
        ),
        (
            b"us.anthropic.claude-opus-5-6us.anthropic.claude-opus-4-8 claude-opus-5-6claude-opus-4-8 ",
            "opus",
            Some("claude-opus-5-6"),
        ),
        (
            b"anthropic.claude-sonnet-4-6lean claude-sonnet-4-6 ",
            "sonnet",
            Some("claude-sonnet-4-6"),
        ),
        (b"us.anthropic.claude-opus-123 claude-opus-123 ", "opus", None),
        (b"claude-opus-5-6 bare, no provider ", "opus", None),
        (b"us.anthropic.claude-opus-5-6 provider, no bare ", "opus", None),
        (
            b"us.anthropic.claude-opus-5-10 us.anthropic.claude-opus-5-9 claude-opus-5-9 claude-opus-5-10 ",
            "opus",
            Some("claude-opus-5-10"),
        ),
        // "3D view" packed behind the provider id: no Opus 5.63, no older Opus 5.5 either.
        (
            b"us.anthropic.claude-opus-5-63D view us.anthropic.claude-opus-5-5 claude-opus-5-6 claude-opus-5-5 ",
            "opus",
            None,
        ),
        // "1020UsernamePassword" behind it: the id is unreadable, the older one must not win.
        (
            b"us.anthropic.claude-opus-5-61020UsernamePassword us.anthropic.claude-opus-5-5 claude-opus-5-6 claude-opus-5-5 ",
            "opus",
            None,
        ),
        // Eight digits, but no date: not Opus 5.
        (
            b"us.anthropic.claude-opus-5-61234567 us.anthropic.claude-opus-5 claude-opus-5 ",
            "opus",
            None,
        ),
        // The same two behind the bare id: it confirms nothing, not even `claude-opus-5`.
        (b"us.anthropic.claude-opus-5-6 claude-opus-5-63D view ", "opus", None),
        (b"us.anthropic.claude-opus-5 claude-opus-5-61020UsernamePassword ", "opus", None),
        // One family's doubt is its own.
        (
            b"us.anthropic.claude-opus-5-61020 us.anthropic.claude-haiku-5-5 claude-haiku-5-5 ",
            "haiku",
            Some("claude-haiku-5-5"),
        ),
    ];
    for (text, fam, want) in cases {
        let c = scanned(text);
        assert_eq!(c.latest.get(fam).map(String::as_str), want, "{}", latin1(text));
    }
}

#[test]
fn an_unsure_family_names_no_version_for_a_pinned_id_either() {
    let c = scanned(b"us.anthropic.claude-opus-5-63D view us.anthropic.claude-opus-5 claude-opus-5-6 claude-opus-5 ");
    assert_eq!(friendly("claude-opus-5-6", Some(&c)), "Opus", "not the shorter id's Opus 5");
}

#[test]
fn records_win_over_provider_ids() {
    let both = [FIXTURE.as_bytes(), BYTECODE].concat();
    assert_eq!(
        label(Some(&scanned(&both)), "opus"),
        "Opus 5",
        "latest_per_family decides when present"
    );
    let records_only_names = concat!(
        r#"{id:"claude-opus-5-5",family:"opus",display_name:"Opus Five Five"} "#,
        "us.anthropic.claude-opus-5-5 "
    );
    assert_eq!(
        label(Some(&scanned(records_only_names.as_bytes())), "opus"),
        "Opus Five Five",
        "a record's display name beats the label built from the id"
    );
}

#[test]
fn any_chunk_size_gives_the_whole_file_result() {
    // Two more families: one never bare (a chunk cut inside `anthropic.` must not make it so), one
    // with digits packed behind its id (a cut inside them must not make it readable).
    let unsure: &[u8] = b"us.anthropic.claude-mythos-5-1\x00us.anthropic.claude-saga-5-61020User claude-saga-5-6 claude-saga-5 ";
    let text = [b"x".repeat(100).as_slice(), unsure, BYTECODE].concat();
    let whole = scanned(&text);
    assert_eq!(
        whole.latest.keys().collect::<Vec<_>>(),
        ["fable", "haiku", "opus", "sonnet"],
        "the fixture's two unsure families stay out"
    );
    let dir = std::env::temp_dir().join(format!("claude-auto-rs-split-{}", crate::log::new_run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bin = dir.join("claude.exe");
    std::fs::write(&bin, &text).unwrap();
    for chunk in 1..=text.len() + 1 {
        assert_eq!(from_binary(&bin, chunk, 64).unwrap(), whole, "chunk {chunk}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_fallback_catalog_is_cached_and_rescanned_on_change() {
    let dir = std::env::temp_dir().join(format!("claude-auto-rs-fallback-{}", crate::log::new_run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (bin, cache) = (dir.join("claude.exe"), dir.join("models.json"));
    std::fs::write(&bin, BYTECODE).unwrap();
    assert_eq!(load(&bin, &cache, true), None, "preview: a cold cache is not scanned");
    assert!(!cache.exists(), "preview: nothing is written");
    assert_eq!(load(&bin, &cache, false).map(|c| c.1), Some(Source::Binary));
    let (hit, src) = load(&bin, &cache, false).unwrap();
    assert_eq!((src, label(Some(&hit), "sonnet")), (Source::Cache, "Sonnet 5.6".to_owned()));
    std::fs::write(&bin, [BYTECODE, b"us.anthropic.claude-sonnet-5-7 claude-sonnet-5-7 "].concat()).unwrap();
    let (changed, src) = load(&bin, &cache, false).unwrap();
    assert_eq!((src, label(Some(&changed), "sonnet")), (Source::Binary, "Sonnet 5.7".to_owned()));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_cache_of_an_earlier_scan_rule_is_rescanned() {
    let dir = std::env::temp_dir().join(format!("claude-auto-rs-scan-rev-{}", crate::log::new_run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (bin, cache) = (dir.join("claude.exe"), dir.join("models.json"));
    std::fs::write(&bin, BYTECODE).unwrap();
    let meta = std::fs::metadata(&bin).unwrap();
    let old = json!({
        "Key": format!("{}|{}|{}", bin.display(), meta.len(), ticks(meta.modified().unwrap())),
        "Latest": {"opus": "claude-opus-5-63"},
        "Names": {"claude-opus-5-63": "Opus 5.63"}
    });
    std::fs::write(&cache, old.to_string()).unwrap();
    let (cat, src) = load(&bin, &cache, false).unwrap();
    assert_eq!((src, label(Some(&cat), "opus")), (Source::Binary, "Opus 5.6".to_owned()));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore = "reads the installed claude.exe; run by hand after a Claude Code update"]
fn the_installed_binary_labels() {
    let home = PathBuf::from(std::env::var("USERPROFILE").unwrap());
    let bin = bin_path(&home);
    let cat = from_binary(&bin, CHUNK_BYTES, OVERLAP_BYTES).unwrap();
    let labels = family_labels(Some(&cat));
    println!("{} -> {labels:?}", bin.display());
    for (family, label) in labels {
        assert!(label.contains(|c: char| c.is_ascii_digit()), "{family} names no version: {label}");
    }
}

#[test]
fn chunked_read_and_cache_against_a_fake_binary() {
    let dir = std::env::temp_dir().join(format!("claude-auto-rs-catalog-{}", crate::log::new_run_id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (bin, cache) = (dir.join("claude.exe"), dir.join("models.json"));
    let padded = format!("{}{FIXTURE}{}", "x".repeat(4000), "y".repeat(9000));
    std::fs::write(&bin, &padded).unwrap();
    let chunked = from_binary(&bin, 4096, 1024).unwrap();
    assert_eq!(chunked.names.len(), 6, "records straddling a chunk boundary are still found");
    assert_eq!(chunked.latest.get("opus").map(String::as_str), Some("claude-opus-5"));

    assert_eq!(
        load(&bin, &cache, false).map(|c| c.1),
        Some(Source::Binary),
        "the first read scans the binary"
    );
    assert!(cache.exists(), "the scan result is written");
    let (second, src) = load(&bin, &cache, false).unwrap();
    assert_eq!(src, Source::Cache, "an unchanged binary is served from the cache");
    assert_eq!(second, chunked, "names and latest survive the JSON round trip");
    std::fs::write(&bin, padded.replace("Fable 5.1", "Fable 5.2")).unwrap();
    let (third, src) = load(&bin, &cache, false).unwrap();
    assert_eq!(
        (src, third.names.get("claude-fable-5-1").map(String::as_str)),
        (Source::Binary, Some("Fable 5.2"))
    );
    std::fs::write(&cache, "not json {{{").unwrap();
    assert_eq!(
        load(&bin, &cache, false).map(|c| c.1),
        Some(Source::Binary),
        "a corrupt cache is rescanned"
    );
    assert_eq!(load(&dir.join("missing.exe"), &cache, false), None);
    std::fs::write(&bin, "no catalog in this build").unwrap();
    assert_eq!(load(&bin, &cache, false), None, "a build without latest_per_family yields None");

    let (pbin, pcache) = (dir.join("p.exe"), dir.join("p.json"));
    std::fs::write(&pbin, FIXTURE).unwrap();
    assert_eq!(load(&pbin, &pcache, true), None, "preview: a cold cache is not scanned");
    assert!(!pcache.exists(), "preview: nothing is written");
    load(&pbin, &pcache, false).unwrap();
    assert_eq!(
        load(&pbin, &pcache, true).map(|c| c.1),
        Some(Source::Cache),
        "preview: a warm cache is served"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}
