//! A grammar's locale tables: the catalogues its derived fields are computed
//! from (`structure::catalogue`), read from the tables file the grammar
//! toolchain writes beside the two archives (`tables.tsv`, UTF-8 text under
//! the `# quark TABLES v1` header).

use night_heron_structure::catalogue::Catalogues;

use crate::classify::TOP_LEVEL_DOMAIN_TABLE;
use crate::directive::{DigitGroups, SPELL_NAME_TABLE};
use crate::error::Error;
use crate::fingerprint::ArtifactDigest;
use crate::letters::LETTER_JOINER;
use crate::normalize::LINEARIZER_TABLE;

/// The [`LINEARIZER_TABLE`] key whose class is the BCP 47 tag of the
/// grammar the tables are of (`en`, `es-419`), which every load error
/// names. Required.
pub const LANGUAGE: &str = "language";

/// Parsed locale tables and the digest of the bytes they were read from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LocaleTables {
    catalogues: Catalogues,
    digit_groups: DigitGroups,
    digest: ArtifactDigest,
}

impl LocaleTables {
    /// Read the tables file's bytes. Text that is not UTF-8, lacks the
    /// header or has a malformed row, and tables that name no language
    /// ([`LANGUAGE`]) or lack a table the runtime reads, or hold a malformed
    /// value of one, are [`Error::Tables`], which names the table and the
    /// language (`en: the tables have no mark_table`).
    pub fn from_bytes(bytes: &[u8]) -> Result<LocaleTables, Error> {
        let text = std::str::from_utf8(bytes)
            .map_err(|_| Error::Tables("the tables file is not UTF-8".into()))?;
        let catalogues = Catalogues::parse(text).map_err(Error::Tables)?;
        let language = catalogues
            .class_of(LINEARIZER_TABLE, LANGUAGE)
            .filter(|language| !language.is_empty())
            .ok_or_else(|| {
                Error::Tables(format!(
                    "the tables name no language ({LINEARIZER_TABLE} {LANGUAGE})"
                ))
            })?;
        let refused = |error: String| Error::Tables(format!("{language}: {error}"));
        crate::normalize::Linearization::parse(&catalogues).map_err(refused)?;
        if !catalogues.has_table(SPELL_NAME_TABLE) {
            return Err(refused(format!("the tables have no {SPELL_NAME_TABLE}")));
        }
        let digit_groups =
            DigitGroups::parse(&catalogues).map_err(|error| refused(error.to_string()))?;
        if catalogues
            .class_of(LINEARIZER_TABLE, LETTER_JOINER)
            .is_none()
        {
            return Err(refused(format!("the tables have no {LETTER_JOINER}")));
        }
        if !catalogues.has_table(TOP_LEVEL_DOMAIN_TABLE) {
            return Err(refused(format!(
                "the tables have no {TOP_LEVEL_DOMAIN_TABLE}"
            )));
        }
        crate::distribution::AbbreviatedEnd::parse(&catalogues).map_err(refused)?;
        Ok(LocaleTables {
            catalogues,
            digit_groups,
            digest: ArtifactDigest::of_bytes(bytes),
        })
    }

    /// The catalogues.
    pub fn catalogues(&self) -> &Catalogues {
        &self.catalogues
    }

    /// How a `spell()` directive's digit runs are grouped.
    pub fn digit_groups(&self) -> DigitGroups {
        self.digit_groups
    }

    /// The md5 of the bytes the tables were read from.
    pub fn digest(&self) -> ArtifactDigest {
        self.digest
    }

    /// Load-time warnings (unknown attribute names).
    pub fn warnings(&self) -> &[String] {
        self.catalogues.warnings()
    }
}

#[cfg(test)]
mod tests;
