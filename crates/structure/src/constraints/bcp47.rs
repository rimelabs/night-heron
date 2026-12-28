//! Minimal BCP 47 language tag parsing and canonicalization for locale lookup.

use oxilangtag::LanguageTag;
use std::str::FromStr;
use thiserror::Error;

/// Why a string does not name a valid single language tag.
#[derive(Clone, Debug, Error, Eq, PartialEq)]
pub(crate) enum LanguageTagError {
    #[error("empty language tag")]
    Empty,
    #[error("malformed language tag '{tag}': {reason}")]
    Malformed { tag: String, reason: String },
    #[error("'und' leaves the language undetermined")]
    Undetermined,
    #[error("'{code}' does not name a single language")]
    NotALanguage { code: String },
    #[error("'{extended_language}' is not a language of the macrolanguage '{macrolanguage}'")]
    ExtendedLanguageOutsideMacrolanguage {
        macrolanguage: String,
        extended_language: String,
    },
    #[error("unknown language code '{code}'")]
    Unknown { code: String },
}

fn iso639_entry(subtag: &str) -> Option<rust_iso639::LanguageCode<'_>> {
    match subtag.len() {
        2 => rust_iso639::from_code_1(subtag),
        3 => rust_iso639::from_code_3(subtag)
            .or_else(|| rust_iso639::from_code_2t(subtag))
            .or_else(|| rust_iso639::from_code_2b(subtag)),
        _ => None,
    }
}

fn canonical_language_subtag(subtag: &str) -> Result<&'static str, LanguageTagError> {
    let subtag = subtag.to_ascii_lowercase();
    let entry = iso639_entry(&subtag).ok_or_else(|| LanguageTagError::Unknown {
        code: subtag.clone(),
    })?;
    if !entry.code.is_empty() {
        return Ok(entry.code);
    }
    match entry.code_3 {
        "und" => Err(LanguageTagError::Undetermined),
        "" | "mis" | "mul" | "zxx" => Err(LanguageTagError::NotALanguage { code: subtag }),
        code => Ok(code),
    }
}

fn parse_tag(input: &str) -> Result<LanguageTag<String>, LanguageTagError> {
    let input = input.trim();
    if input.is_empty() {
        return Err(LanguageTagError::Empty);
    }
    LanguageTag::from_str(input).map_err(|error| LanguageTagError::Malformed {
        tag: input.to_string(),
        reason: error.to_string(),
    })
}

fn join_subtags(language: &str, script: Option<&str>, region: Option<&str>) -> String {
    let mut joined = language.to_string();
    for subtag in [script, region].into_iter().flatten() {
        joined.push('-');
        joined.push_str(subtag);
    }
    joined
}

/// Parse a BCP 47 tag into its canonical language-script-region form, or
/// `None` for `und`.
pub(crate) fn canonical_language_tag(
    input: &str,
) -> Result<Option<LanguageTag<String>>, LanguageTagError> {
    let tag = parse_tag(input)?;
    let language = match (
        canonical_language_subtag(tag.primary_language()),
        tag.extended_language(),
    ) {
        (Err(LanguageTagError::Undetermined), None) => return Ok(None),
        (primary, None) => primary?,
        (primary, Some(extended_language)) => {
            let macrolanguage = primary?;
            let extended_language = extended_language.to_ascii_lowercase();
            let member = iso639_entry(macrolanguage).is_some_and(|entry| {
                entry
                    .individual_languages
                    .iter()
                    .any(|individual| individual.code == extended_language)
            });
            if !member {
                return Err(LanguageTagError::ExtendedLanguageOutsideMacrolanguage {
                    macrolanguage: macrolanguage.to_string(),
                    extended_language,
                });
            }
            canonical_language_subtag(&extended_language)?
        }
    };
    let canonical = join_subtags(language, tag.script(), tag.region());
    parse_tag(&canonical).map(Some)
}

/// A parsed tag's language, script, and region subtags in conventional case
/// without an ISO 639 lookup.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub(crate) struct LanguageSubtags {
    language: String,
    script: Option<String>,
    region: Option<String>,
}

impl LanguageSubtags {
    pub(crate) fn language(&self) -> &str {
        &self.language
    }

    pub(crate) fn script(&self) -> Option<&str> {
        self.script.as_deref()
    }

    pub(crate) fn region(&self) -> Option<&str> {
        self.region.as_deref()
    }

    pub(crate) fn parse(input: &str) -> Result<Self, LanguageTagError> {
        parse_tag(input).map(|tag| Self::from(&tag))
    }
}

impl From<&LanguageTag<String>> for LanguageSubtags {
    fn from(tag: &LanguageTag<String>) -> Self {
        Self {
            language: tag.primary_language().to_string(),
            script: tag.script().map(str::to_string),
            region: tag.region().map(str::to_string),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonicalizes_iso639_aliases_and_subtag_case() {
        for (input, expected) in [
            ("fr", "fr"),
            ("fra", "fr"),
            ("fre", "fr"),
            ("eng", "en"),
            ("sr-latn", "sr-Latn"),
            ("es-mx", "es-MX"),
            ("zh-yue-HK", "yue-HK"),
            ("en-US-u-ca-gregory", "en-US"),
            ("en-x-private", "en"),
        ] {
            let tag = canonical_language_tag(input).unwrap().unwrap();
            assert_eq!(tag.as_str(), expected, "{input}");
        }
        assert_eq!(canonical_language_tag("und"), Ok(None));
    }

    #[test]
    fn rejects_invalid_or_collective_tags() {
        assert_eq!(canonical_language_tag("  "), Err(LanguageTagError::Empty));
        assert!(matches!(
            canonical_language_tag("en_US"),
            Err(LanguageTagError::Malformed { .. })
        ));
        assert_eq!(
            canonical_language_tag("mul"),
            Err(LanguageTagError::NotALanguage {
                code: "mul".to_string()
            })
        );
        assert_eq!(
            canonical_language_tag("en-cmn"),
            Err(LanguageTagError::ExtendedLanguageOutsideMacrolanguage {
                macrolanguage: "en".to_string(),
                extended_language: "cmn".to_string(),
            })
        );
        assert_eq!(
            canonical_language_tag("english"),
            Err(LanguageTagError::Unknown {
                code: "english".to_string()
            })
        );
    }

    #[test]
    fn parses_subtags_without_registry_lookup() {
        let parsed = LanguageSubtags::parse("und-TW").unwrap();
        assert_eq!(parsed.language(), "und");
        assert_eq!(parsed.script(), None);
        assert_eq!(parsed.region(), Some("TW"));
        assert!(LanguageSubtags::parse("").is_err());
    }
}
