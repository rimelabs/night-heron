//! `Grammar::open`, `Grammar::open_dir`, `Grammar::from_bytes`, and
//! `Verbalizer::from_bytes`: the toy archives read into memory normalize
//! identically to the same archives opened from disk, and disk-opened grammars
//! carry the exact same fingerprint as memory-opened grammars.

mod common;

use std::sync::Arc;

use night_heron_normalizer::{Grammar, GrammarConfig, Verbalizer};

#[test]
fn archives_from_memory_match_archives_from_disk() {
    let (classify, verbalize) = common::harness::toy_fars();
    let tables = common::harness::toy_tables();
    let from_disk = Grammar::open(
        &classify,
        common::harness::open_verbalizer(&verbalize, Arc::clone(&tables)),
        "en",
    )
    .expect("open toy FARs from disk");
    let from_dir = Grammar::open_dir(common::harness::toy_dir(), "en").expect("open toy dir");
    let from_dir_with = Grammar::open_dir_with(
        common::harness::toy_dir(),
        GrammarConfig {
            keep_paths: true,
            ..GrammarConfig::new("en")
        },
    )
    .expect("open toy dir with config");
    let classify_bytes = std::fs::read(&classify).expect("read classify.far");
    let verbalize_bytes = std::fs::read(&verbalize).expect("read verbalize.far");
    let verbalizer = Arc::new(
        Verbalizer::from_bytes(&verbalize_bytes, Arc::clone(&tables))
            .expect("open the toy verbalizer from memory"),
    );
    let from_memory =
        Grammar::from_bytes(&classify_bytes, verbalizer, "en").expect("open toy FARs from memory");
    for sentence in [
        "Flight 482 leaves on 4/20.",
        "It costs $4.20.",
        "Call (412) 553-7833.",
        "The total is 12345.",
    ] {
        let disk = from_disk.normalize(sentence).expect("disk");
        let dir = from_dir.normalize(sentence).expect("dir");
        let memory = from_memory.normalize(sentence).expect("memory");
        assert_eq!(memory.text, disk.text, "{sentence}");
        assert_eq!(memory.analysis, disk.analysis, "{sentence}");
        assert_eq!(dir.text, disk.text, "{sentence}");
        assert_eq!(dir.analysis, disk.analysis, "{sentence}");
    }
    assert!(
        !from_dir_with
            .normalize("Flight 482 leaves on 4/20.")
            .expect("dir_with")
            .paths
            .is_empty()
    );

    let fingerprint = from_memory.fingerprint().expect("fingerprinted");
    assert_eq!(from_disk.fingerprint(), Some(fingerprint));
    assert_eq!(from_dir.fingerprint(), Some(fingerprint));
    assert_eq!(from_dir_with.fingerprint(), Some(fingerprint));
    assert_eq!(fingerprint.verbalizer.tables, tables.digest());
    assert_eq!(
        Some(&fingerprint.verbalizer),
        from_memory.verbalizer().fingerprint()
    );
    assert_eq!(
        Some(&fingerprint.verbalizer),
        from_disk.verbalizer().fingerprint()
    );

    // A fake backend cannot open from memory: the default is an error.
    let backend = night_heron_normalizer::testing::fake_backend::FakeBackend::new();
    assert!(Verbalizer::from_bytes_with(&backend, &verbalize_bytes, tables).is_err());
    assert!(
        Grammar::from_bytes_with(
            &backend,
            &classify_bytes,
            Arc::clone(from_memory.verbalizer()),
            GrammarConfig::new("en")
        )
        .is_err()
    );
}
