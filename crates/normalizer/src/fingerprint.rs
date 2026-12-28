//! The identity of a grammar: its classifier archive, its locale tables and
//! its verbalizer archive. A span scorer model names the grammar it was
//! trained against and is used only with that grammar. An
//! [`Analysis`](crate::Analysis) names the verbalizer its candidates were
//! heard through and is spoken only by that verbalizer.
//!
//! Every artifact is identified by the md5 of its bytes
//! ([`ArtifactDigest`]). A set of artifacts is identified by the md5 of its
//! manifest: one `<digest>  <name>\n` line per artifact in name order, the
//! lines `md5sum` prints, so a directory holding the artifacts under their
//! names is fingerprinted by
//!
//! ```text
//! md5sum classify.far tables.tsv verbalize.far | md5sum
//! ```

use md5::{Digest, Md5};

/// The name the classifier archive is fingerprinted under.
pub const CLASSIFY_FAR_NAME: &str = "classify.far";
/// The name the locale tables are fingerprinted under.
pub const TABLES_NAME: &str = "tables.tsv";
/// The name the verbalizer archive is fingerprinted under.
pub const VERBALIZE_FAR_NAME: &str = "verbalize.far";

/// The md5 of one artifact's bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ArtifactDigest([u8; 16]);

impl ArtifactDigest {
    /// The digest of `bytes`.
    pub fn of_bytes(bytes: &[u8]) -> Self {
        ArtifactDigest(Md5::digest(bytes).into())
    }
}

impl std::fmt::Display for ArtifactDigest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}

/// The hexadecimal md5 of the manifest of `artifacts`, given in name order.
fn manifest_digest(artifacts: &[(&str, ArtifactDigest)]) -> String {
    let mut manifest = String::new();
    for (name, digest) in artifacts {
        manifest.push_str(&format!("{digest}  {name}\n"));
    }
    ArtifactDigest::of_bytes(manifest.as_bytes()).to_string()
}

/// The identity of a verbalizer: its locale tables and its archive. An
/// analysis is spoken only by the verbalizer it was heard through.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VerbalizerFingerprint {
    /// The locale tables (`tables.tsv`).
    pub tables: ArtifactDigest,
    /// The verbalizer archive (`verbalize.far`).
    pub verbalizer: ArtifactDigest,
}

impl std::fmt::Display for VerbalizerFingerprint {
    /// The manifest digest of `tables.tsv` and `verbalize.far`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&manifest_digest(&[
            (TABLES_NAME, self.tables),
            (VERBALIZE_FAR_NAME, self.verbalizer),
        ]))
    }
}

/// The identity of a grammar: its classifier archive and its verbalizer.
/// The locale tables are part of it: they decide the derived fields a
/// candidate is spoken with, and so the spoken forms a span scorer model
/// learned from. Displayed as the manifest digest of `classify.far`,
/// `tables.tsv` and `verbalize.far`, which is how a span scorer export's
/// `io.json` names the grammar it was trained against, for example
/// `9db1cbfe16622020de92b2e74550df35`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GrammarFingerprint {
    /// The classifier archive (`classify.far`).
    pub classifier: ArtifactDigest,
    /// The verbalizer and its locale tables.
    pub verbalizer: VerbalizerFingerprint,
}

impl std::fmt::Display for GrammarFingerprint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&manifest_digest(&[
            (CLASSIFY_FAR_NAME, self.classifier),
            (TABLES_NAME, self.verbalizer.tables),
            (VERBALIZE_FAR_NAME, self.verbalizer.verbalizer),
        ]))
    }
}

#[cfg(test)]
mod tests;
