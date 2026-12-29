use super::*;

fn grammar(classify: &[u8], tables: &[u8], verbalize: &[u8]) -> String {
    GrammarFingerprint {
        classifier: ArtifactDigest::of_bytes(classify),
        verbalizer: VerbalizerFingerprint {
            tables: ArtifactDigest::of_bytes(tables),
            verbalizer: ArtifactDigest::of_bytes(verbalize),
        },
    }
    .to_string()
}

#[test]
fn fingerprint_is_the_md5sum_manifest_digest() {
    // md5sum of "C", "T" and "V", one line each in name order, then md5.
    let manifest = format!(
        "{}  classify.far\n{}  tables.tsv\n{}  verbalize.far\n",
        ArtifactDigest::of_bytes(b"C"),
        ArtifactDigest::of_bytes(b"T"),
        ArtifactDigest::of_bytes(b"V"),
    );
    assert_eq!(
        grammar(b"C", b"T", b"V"),
        ArtifactDigest::of_bytes(manifest.as_bytes()).to_string()
    );
}

#[test]
fn every_artifact_is_part_of_the_identity() {
    let base = grammar(b"C", b"T", b"V");
    assert_ne!(base, grammar(b"C2", b"T", b"V"));
    assert_ne!(base, grammar(b"C", b"T2", b"V"), "the tables count");
    assert_ne!(base, grammar(b"C", b"T", b"V2"));
    assert_ne!(base, grammar(b"V", b"T", b"C"), "names are part of it");
}
