//! Locales and the parameters the principles consult.
//!
//! A principle (a rule of `super::program`) holds in every locale; what
//! it consults that varies by locale is a [`Concept`]: the numeral systems
//! a digit field may be written in, the clocks an hour may be read on. A
//! concept's options are licensed by parameters, each attached to one
//! [`Level`] of a locale, a BCP 47 language-script-region tag
//! (`yue-Hant-HK`). The facts are the embedded parameter definitions
//! (`data/parameters.json`), the facts generated from CLDR and
//! libphonenumber (`data/locale_facts.json`), and the written forms of units
//! from language tables and CLDR ([`super::units`]); the resolution is
//! one Datalog program ([`Locale::resolve`]):
//!
//! * the language chain is CLDR's: a maximal tag whose script is its
//!   language's likely script drops it (`ar-Arab-EG` → `ar-EG`), then each
//!   tag's parent is CLDR's explicit parent (parentLocales) or else its
//!   truncation, down to `und`;
//! * the script chain is `und-<Script>`, then `und`; the region chain
//!   `und-<Region>`, then `und`;
//! * a locale takes each parameter from the nearest ancestor on the
//!   parameter's chain that sets it (`resolved`); a written form's units
//!   come from the nearest ancestor that sets that form, so a locale
//!   inherits every form it does not write differently;
//! * a concept's licensed options are the union of its parameters'
//!   (`licensed`);
//! * an option's weight is the one the nearest ancestor that weighs the
//!   parameter gives it, else the parameter's default; a concept's option
//!   takes the greatest weight of the parameters licensing it (`weight`);
//!   a written form's default unit weighs 1.
//!
//! The checker reads only what is licensed; the weights are exported for
//! the grammar and the scorer.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Mutex, OnceLock};

use ascent::aggregators::{max, min};
use ascent::ascent;
use serde::Deserialize;

use super::bcp47::{LanguageSubtags, canonical_language_tag};
use super::numeral::Numerals;
use super::units::UnitFacts;

/// The parameter declarations and baseline locale rules.
const PARAMETERS_JSON: &str = include_str!("../../data/parameters.json");
/// The facts generated from CLDR and libphonenumber.
const FACTS_JSON: &str = include_str!("../../data/locale_facts.json");

/// What a principle consults that varies by locale.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Concept {
    /// The numbering systems a digit field may be written in (`latn`,
    /// `arab`, `ethi`).
    NumeralSystem,
    /// The digit groupings a telephone number may be written in (`3,3,4`).
    TelephoneGrouping,
    /// The clocks a time may be read on: the hour cycles `h`, `H`, `K`, `k`,
    /// and `24:00`, `fractional_second`, `ethiopian`.
    Clock,
    /// The written ordinal suffixes, as `<language>:<category>:<suffix>`
    /// (`en:one:st`; category `*` for every value).
    OrdinalSuffix,
    /// The separators between a chapter and its verse (`colon`, `comma`).
    VerseSeparator,
    /// The units a written form writes, as `<written form>=<unit>`
    /// (`$=curr-usd`, `kr=curr-sek`, `km/h=kilometer`): the unit a
    /// structure names, or its denominator when it names none (`/day=day`).
    WrittenUnit,
    /// The language whose words a writer borrows for a code's numerals and
    /// ordinals, compact magnitudes and Latin month abbreviations (`en`: `F1`
    /// "エフワン", `21st`, `$650M`, `01 Jan`).
    CodeLanguage,
}

impl Concept {
    /// Every concept.
    pub const ALL: [Concept; 7] = [
        Concept::NumeralSystem,
        Concept::TelephoneGrouping,
        Concept::Clock,
        Concept::OrdinalSuffix,
        Concept::VerseSeparator,
        Concept::WrittenUnit,
        Concept::CodeLanguage,
    ];

    /// The concept's name in the parameter files: `numeral_system`.
    pub fn name(self) -> &'static str {
        match self {
            Concept::NumeralSystem => "numeral_system",
            Concept::TelephoneGrouping => "telephone_grouping",
            Concept::Clock => "clock",
            Concept::OrdinalSuffix => "ordinal_suffix",
            Concept::VerseSeparator => "verse_separator",
            Concept::WrittenUnit => "written_unit",
            Concept::CodeLanguage => "code_language",
        }
    }

    fn parse(name: &str) -> Result<Concept, String> {
        Concept::ALL
            .into_iter()
            .find(|concept| concept.name() == name)
            .ok_or_else(|| format!("unknown concept {name:?}"))
    }
}

/// The subtag of a locale a parameter attaches to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Level {
    /// The CLDR chain of the locale (`ar-EG`, `ar`, `und`).
    Language,
    /// `und-<Script>`, then `und`.
    Script,
    /// `und-<Region>`, then `und`.
    Region,
}

impl Level {
    /// The level's name in the parameter files: `language`.
    pub fn name(self) -> &'static str {
        match self {
            Level::Language => "language",
            Level::Script => "script",
            Level::Region => "region",
        }
    }
}

/// A weight from 0 to 1, in thousandths so that it orders and hashes.
///
/// Example: `Weight(600)` is 0.6.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Weight(pub u32);

impl Weight {
    /// The weight of a locale's own convention, 1.
    pub const FULL: Weight = Weight(1000);

    fn from_fraction(value: f64) -> Weight {
        Weight((value * 1000.0).round() as u32)
    }
}

impl std::fmt::Display for Weight {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:.3}", f64::from(self.0) / 1000.0)
    }
}

/// A clock option's meaning: the hours it reads, whether with a meridiem,
/// whether only on the whole hour, and the digit fields it lets carry a
/// decimal fraction (`TemporalName.second`).
#[derive(Clone, Debug, Default)]
pub struct ClockOption {
    /// The first and last hour, when the option reads hours.
    pub hours: Option<(u64, u64)>,
    /// Read with a meridiem (`3 pm`).
    pub twelve_hour: bool,
    /// The hour stands only with zero minutes and seconds (`24:00`).
    pub whole_hour: bool,
    /// `(type, field)` pairs that may carry a decimal fraction.
    pub fraction: Vec<(String, String)>,
}

/// A parameter's declaration.
#[derive(Clone, Debug)]
pub struct Parameter {
    /// `clock.hour_cycle`.
    pub name: String,
    /// The concept it licenses options of.
    pub concept: Concept,
    /// The level it attaches to.
    pub level: Level,
    /// The weight of an option no ancestor weighs.
    pub weight: Weight,
}

/// Everything a locale is resolved from.
#[derive(Debug)]
pub struct Parameters {
    /// The numbering systems.
    pub numerals: Numerals,
    /// Every parameter, by name.
    pub parameters: BTreeMap<String, Parameter>,
    /// `(locale, parameter, option, source)`.
    pub sets: Vec<(String, String, String, String)>,
    /// `(locale, parameter, option, weight, source)`.
    pub weighs: Vec<(String, String, String, Weight, String)>,
    /// `(locale, parameter, written form, option, default)`: a written form
    /// a locale sets, one row per unit it writes there.
    pub written_forms: Vec<(String, String, String, String, bool)>,
    /// By language with tables, each written form it reads as a unit,
    /// whitespace removed, with the units it reads it as
    /// ([`UnitFacts::read_units`]).
    read_units: BTreeMap<String, BTreeMap<String, BTreeSet<String>>>,
    /// CLDR's likely subtags, by the tag they complete: a language (`ar` →
    /// `ar-Arab-EG`), or a language with a script or region (`zh-Hant`,
    /// `zh-TW`).
    likely: HashMap<String, LanguageSubtags>,
    /// CLDR's explicit parents.
    parents: Vec<(String, String)>,
    /// Each language's CLDR ordinal rules, `(category, rule)` in CLDR order.
    ordinal_rules: HashMap<String, Vec<(String, String)>>,
    /// The clock options' meanings.
    pub clock: BTreeMap<String, ClockOption>,
    /// CLDR's algorithmic numbering systems without a value derivation.
    pub algorithmic_systems: Vec<String>,
}

#[derive(Deserialize)]
struct ParametersJson {
    parameters: BTreeMap<String, ParameterJson>,
    options: OptionsJson,
    /// The values each locale sets or weighs by hand, by locale tag.
    locales: BTreeMap<String, LocaleJson>,
}

#[derive(Deserialize)]
struct LocaleJson {
    #[serde(default)]
    sets: Vec<SetJson>,
    #[serde(default)]
    weighs: Vec<WeighJson>,
}

#[derive(Deserialize)]
struct ParameterJson {
    concept: String,
    level: String,
    weight: f64,
}

#[derive(Deserialize)]
struct OptionsJson {
    clock: BTreeMap<String, ClockJson>,
}

#[derive(Deserialize)]
struct ClockJson {
    hours: Option<RangeJson>,
    twelve_hour: bool,
    whole_hour: bool,
    fraction: Vec<String>,
}

#[derive(Deserialize)]
struct RangeJson {
    from: f64,
    to: f64,
}

#[derive(Deserialize)]
struct SetJson {
    parameter: String,
    option: String,
    source: String,
}

#[derive(Deserialize)]
struct WeighJson {
    parameter: String,
    option: String,
    weight: f64,
    source: String,
}

impl Parameters {
    /// The embedded parameters and facts.
    pub fn get() -> &'static Parameters {
        static PARAMETERS: OnceLock<Parameters> = OnceLock::new();
        PARAMETERS.get_or_init(|| {
            Parameters::from_exports(PARAMETERS_JSON, FACTS_JSON, UnitFacts::get())
                .unwrap_or_else(|error| panic!("the embedded locale parameters: {error}"))
        })
    }

    /// The parameters of a CUE export, a generated facts file and the unit
    /// facts' written forms.
    pub fn from_exports(
        parameters_json: &str,
        facts_json: &str,
        units: &UnitFacts,
    ) -> Result<Parameters, String> {
        let declared: ParametersJson =
            serde_json::from_str(parameters_json).map_err(|error| error.to_string())?;
        let facts: serde_json::Value =
            serde_json::from_str(facts_json).map_err(|error| error.to_string())?;
        let mut parameters = BTreeMap::new();
        for (name, json) in &declared.parameters {
            let level = match json.level.as_str() {
                "language" => Level::Language,
                "script" => Level::Script,
                "region" => Level::Region,
                other => return Err(format!("{name}: unknown level {other:?}")),
            };
            parameters.insert(
                name.clone(),
                Parameter {
                    name: name.clone(),
                    concept: Concept::parse(&json.concept)?,
                    level,
                    weight: Weight::from_fraction(json.weight),
                },
            );
        }
        let strings = |row: &serde_json::Value, index: usize| -> String {
            row[index].as_str().unwrap_or_default().to_string()
        };
        let mut sets: Vec<(String, String, String, String)> = declared
            .locales
            .iter()
            .flat_map(|(locale, values)| {
                values.sets.iter().map(move |set| {
                    (
                        locale.clone(),
                        set.parameter.clone(),
                        set.option.clone(),
                        set.source.clone(),
                    )
                })
            })
            .collect();
        for row in facts["sets"].as_array().ok_or("facts without sets")? {
            sets.push((
                strings(row, 0),
                strings(row, 1),
                strings(row, 2),
                strings(row, 3),
            ));
        }
        let mut weighs: Vec<(String, String, String, Weight, String)> = declared
            .locales
            .iter()
            .flat_map(|(locale, values)| {
                values.weighs.iter().map(move |weigh| {
                    (
                        locale.clone(),
                        weigh.parameter.clone(),
                        weigh.option.clone(),
                        Weight::from_fraction(weigh.weight),
                        weigh.source.clone(),
                    )
                })
            })
            .collect();
        for row in facts["weighs"].as_array().ok_or("facts without weighs")? {
            weighs.push((
                strings(row, 0),
                strings(row, 1),
                strings(row, 2),
                Weight::from_fraction(row[3].as_f64().unwrap_or_default()),
                strings(row, 4),
            ));
        }
        let mut written_forms = Vec::new();
        for written in &units.written_forms {
            for (form, units_of) in &written.forms {
                for (unit, default) in units_of {
                    written_forms.push((
                        written.locale.clone(),
                        written.parameter.clone(),
                        form.clone(),
                        written_unit_option(form, unit),
                        *default,
                    ));
                }
            }
        }
        let set_parameters = sets
            .iter()
            .map(|(_, parameter, ..)| parameter)
            .chain(written_forms.iter().map(|(_, parameter, ..)| parameter));
        for parameter in set_parameters {
            if !parameters.contains_key(parameter) {
                return Err(format!("a set of the undeclared parameter {parameter}"));
            }
        }
        let object = |key: &str| -> Result<&serde_json::Map<String, serde_json::Value>, String> {
            facts[key]
                .as_object()
                .ok_or_else(|| format!("facts without {key}"))
        };
        let likely = object("likely")?
            .iter()
            .map(|(key, value)| {
                let value = value.as_str().unwrap_or_default();
                let subtags = LanguageSubtags::parse(value)
                    .map_err(|error| format!("likely subtags of {key}: {error}"))?;
                Ok((key.clone(), subtags))
            })
            .collect::<Result<_, String>>()?;
        let parents = object("parents")?
            .iter()
            .map(|(key, value)| (key.clone(), value.as_str().unwrap_or_default().to_string()))
            .collect();
        let mut ordinal_rules = HashMap::new();
        for (language, categories) in object("ordinal_rules")? {
            let mut rules: Vec<(String, String)> = categories
                .as_object()
                .into_iter()
                .flatten()
                .map(|(category, rule)| {
                    (
                        category.clone(),
                        rule.as_str().unwrap_or_default().to_string(),
                    )
                })
                .collect();
            rules.sort_by_key(|(category, _)| category_rank(category));
            ordinal_rules.insert(language.clone(), rules);
        }
        let clock = declared
            .options
            .clock
            .into_iter()
            .map(|(name, json)| {
                let option = ClockOption {
                    hours: json.hours.map(|range| (range.from as u64, range.to as u64)),
                    twelve_hour: json.twelve_hour,
                    whole_hour: json.whole_hour,
                    fraction: json
                        .fraction
                        .iter()
                        .filter_map(|field| field.split_once('.'))
                        .map(|(type_name, field)| (type_name.to_string(), field.to_string()))
                        .collect(),
                };
                (name, option)
            })
            .collect();
        Ok(Parameters {
            numerals: Numerals::from_facts(&facts)?,
            parameters,
            sets,
            weighs,
            written_forms,
            read_units: units
                .read_units
                .iter()
                .map(|(language, forms)| {
                    let mut keyed: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
                    for (form, read) in forms {
                        keyed
                            .entry(written_form_key(form))
                            .or_default()
                            .extend(read.iter().cloned());
                    }
                    (language.clone(), keyed)
                })
                .collect(),
            likely,
            parents,
            ordinal_rules,
            clock,
            algorithmic_systems: string_list(
                facts
                    .get("algorithmic_systems")
                    .ok_or("facts without algorithmic_systems")?,
            ),
        })
    }

    /// The language-script-region form of a tag by CLDR likely subtags:
    /// `yue` is `yue-Hant-HK`, `zh-Hant` is `zh-Hant-TW`, `pa-Arab` is
    /// `pa-Arab-PK`. The tag is canonicalized first (`sr-latn` is
    /// `sr-Latn`, `EN` is `en`; private-use and extension subtags are
    /// dropped); its likely subtags fill in the
    /// script and region it leaves out. An error for a tag that is
    /// malformed, or `und` (`und-TW` included: a locale names its language),
    /// or that CLDR completes from none of its subtags (``, `english`,
    /// `en_US`).
    pub fn maximal(&self, tag: &str) -> Result<String, String> {
        let canonical = canonical_language_tag(tag)
            .map_err(|error| format!("the tag {tag:?}: {error}"))?
            .ok_or_else(|| format!("the tag {tag:?} names no language"))?;
        let requested = LanguageSubtags::from(&canonical);
        let likely = self.likely_subtags(&requested).ok_or_else(|| {
            format!("the tag {tag:?} names no language the locale parameters know")
        })?;
        let script = requested.script().or(likely.script());
        let region = requested.region().or(likely.region());
        Ok(format!(
            "{}-{}-{}",
            requested.language(),
            script.unwrap_or(""),
            region.unwrap_or("")
        ))
    }

    /// CLDR's likely subtags for a tag, looked up as UTS #35's Add Likely
    /// Subtags does: the first of its language_script_region,
    /// language_script, language_region and language that CLDR lists; `None`
    /// where none is listed.
    pub(crate) fn likely_subtags(&self, tag: &LanguageSubtags) -> Option<&LanguageSubtags> {
        let (language, script, region) = (tag.language(), tag.script(), tag.region());
        [
            script
                .zip(region)
                .map(|(script, region)| format!("{language}-{script}-{region}")),
            script.map(|script| format!("{language}-{script}")),
            region.map(|region| format!("{language}-{region}")),
            Some(language.to_string()),
        ]
        .into_iter()
        .flatten()
        .find_map(|key| self.likely.get(&key))
    }

    /// The CLDR ordinal category of a whole number in a language: the first
    /// category whose rule holds, `other` when none does or the language has
    /// no rules.
    pub fn ordinal_category(&self, language: &str, number: u64) -> &str {
        // A language that does not parse has no rules.
        let language = LanguageSubtags::parse(language).map(|tag| tag.language().to_string());
        language
            .ok()
            .and_then(|language| self.ordinal_rules.get(&language))
            .into_iter()
            .flatten()
            .find(|(_, rule)| super::plural::holds(rule, number) == Some(true))
            .map_or("other", |(category, _)| category.as_str())
    }
}

/// CLDR's order of plural categories.
fn category_rank(category: &str) -> usize {
    ["zero", "one", "two", "few", "many", "other"]
        .iter()
        .position(|known| *known == category)
        .unwrap_or(usize::MAX)
}

/// The CLDR ordinal category of a whole number in a language.
pub fn ordinal_category(language: &str, number: u64) -> &'static str {
    Parameters::get().ordinal_category(language, number)
}

/// The subtags of a maximal tag, which [`Parameters::maximal`] wrote and
/// so parses.
fn maximal_subtags(tag: &str) -> LanguageSubtags {
    LanguageSubtags::parse(tag).expect("a maximal tag parses")
}

/// The tag without its last subtag; `und` for a bare subtag.
fn truncation(tag: &str) -> Option<String> {
    if tag == "und" {
        return None;
    }
    Some(
        tag.rsplit_once('-')
            .map_or("und".to_string(), |(rest, _)| rest.to_string()),
    )
}

/// A maximal tag's language, its script, and the tag without the script:
/// `ar-Arab-EG` is `ar`, `Arab` and `ar-EG`.
fn script_dropped(tag: &str) -> Option<(String, String, String)> {
    let subtags = maximal_subtags(tag);
    let language = subtags.language();
    let rest = match subtags.region() {
        Some(region) => format!("{language}-{region}"),
        None => language.to_string(),
    };
    Some((language.to_string(), subtags.script()?.to_string(), rest))
}

ascent! {
  struct Resolution;

  relation requested(String);
  // `(language, script)`: the script is the language's likely script.
  relation likely_script(String, String);
  relation explicit_parent(String, String);
  relation parameter(String, Concept, Level);
  relation default_weight(String, Weight);
  relation sets(String, String, String);
  relation weighs(String, String, String, Weight);
  // `(locale, parameter, written form, option, default)`.
  relation sets_form(String, String, String, String, bool);

  // ------------------------------------------------------------ chains

  // A requested tag in its language's likely script drops the script.
  relation drops_script(String, String);
  drops_script(t, rest.clone()) <--
    requested(t), if let Some((language, script, rest)) = script_dropped(t),
    likely_script(language, script);
  relation has_explicit_parent(String);
  has_explicit_parent(c) <-- explicit_parent(c, _);

  relation tag(String);
  tag(t) <-- requested(t);
  relation parent(String, String);
  parent(c, p) <-- drops_script(c, p);
  parent(c, p) <-- tag(c), explicit_parent(c, p), !drops_script(c, _);
  parent(c, p) <-- tag(c), !has_explicit_parent(c), !drops_script(c, _), if let Some(p) = truncation(c);
  tag(p) <-- parent(_, p);

  // `(level, locale, ancestor, depth)`: the ancestor `depth` steps up the
  // level's chain of the locale, the locale itself at depth 0.
  relation ancestor(Level, String, String, usize);
  ancestor(Level::Language, l, l, 0) <-- requested(l);
  ancestor(Level::Language, l, p, d + 1) <-- ancestor(Level::Language, l, c, d), parent(c, p);
  ancestor(Level::Script, l, format!("und-{s}"), 1) <-- requested(l), if let Some(s) = maximal_subtags(l).script().map(str::to_string);
  ancestor(Level::Region, l, format!("und-{r}"), 1) <-- requested(l), if let Some(r) = maximal_subtags(l).region().map(str::to_string);
  ancestor(Level::Script, l, "und".to_string(), 2) <-- requested(l);
  ancestor(Level::Region, l, "und".to_string(), 2) <-- requested(l);

  // -------------------------------------------------------- resolution

  // `(locale, parameter, ancestor, depth)`: an ancestor that sets it.
  relation setter(String, String, String, usize);
  setter(l, p, a, d) <-- parameter(p, _, level), ancestor(level, l, a, d), sets(a, p, _);
  relation nearest_setter(String, String, usize);
  nearest_setter(l, p, nearest) <-- setter(l, p, _, _), agg nearest = min(d) in setter(l, p, _, d);
  // `(locale, parameter, option, ancestor)`.
  relation resolved(String, String, String, String);
  resolved(l, p, o, a) <-- nearest_setter(l, p, d), setter(l, p, a, d), sets(a, p, o);

  // A written form is set per form: `(locale, parameter, form, ancestor,
  // depth)`, an ancestor that sets the form.
  relation form_setter(String, String, String, String, usize);
  form_setter(l, p, f, a, d) <--
    parameter(p, _, level), ancestor(level, l, a, d), sets_form(a, p, f, _, _);
  relation nearest_form_setter(String, String, String, usize);
  nearest_form_setter(l, p, f, nearest) <--
    form_setter(l, p, f, _, _), agg nearest = min(d) in form_setter(l, p, f, _, d);
  resolved(l, p, o, a) <--
    nearest_form_setter(l, p, f, d), form_setter(l, p, f, a, d), sets_form(a, p, f, o, _);

  relation effective(String, String, String, String);
  effective(l, p, o, a) <-- resolved(l, p, o, a);
  relation licensed(String, Concept, String);
  licensed(l, c, o) <-- effective(l, p, o, _), parameter(p, c, _);

  relation weigher(String, String, String, usize);
  weigher(l, p, a, d) <-- parameter(p, _, level), ancestor(level, l, a, d), weighs(a, p, _, _);
  relation nearest_weigher(String, String, usize);
  nearest_weigher(l, p, nearest) <-- weigher(l, p, _, _), agg nearest = min(d) in weigher(l, p, _, d);
  relation weighed(String, String, String, Weight);
  weighed(l, p, o, *w) <--
    nearest_weigher(l, p, d), weigher(l, p, a, d), weighs(a, p, o, w), resolved(l, p, o, _);
  // A written form's default unit weighs fully.
  weighed(l, p, o, Weight::FULL) <--
    nearest_form_setter(l, p, f, d), form_setter(l, p, f, a, d), sets_form(a, p, f, o, true);
  relation is_weighed(String, String, String);
  is_weighed(l, p, o) <-- weighed(l, p, o, _);
  relation option_weight(String, Concept, String, Weight);
  option_weight(l, *c, o, *w) <-- weighed(l, p, o, w), parameter(p, c, _);
  option_weight(l, *c, o, *w) <--
    effective(l, p, o, _), !is_weighed(l, p, o), parameter(p, c, _), default_weight(p, w);
  relation weight(String, Concept, String, Weight);
  weight(l, *c, o, greatest) <-- option_weight(l, c, o, _), agg greatest = max(w) in option_weight(l, c, o, w);
}

/// Where a resolved option comes from.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Provenance {
    /// The parameter.
    pub parameter: String,
    /// The option.
    pub option: String,
    /// The ancestor that set it (`ar-EG`, `und-Arab`, `und`).
    pub from: String,
}

/// A locale resolved: its chains and its concepts' licensed options and
/// their weights.
#[derive(Debug)]
pub struct Locale {
    /// The language-script-region tag: `yue-Hant-HK`.
    pub tag: String,
    /// Each level's chain, nearest first, the locale itself excluded.
    pub chains: BTreeMap<Level, Vec<String>>,
    /// The licensed options of each concept.
    pub licensed: BTreeMap<Concept, BTreeSet<String>>,
    /// The weight of each licensed option.
    pub weights: BTreeMap<(Concept, String), Weight>,
    /// Where each resolved option comes from.
    pub provenance: Vec<Provenance>,
    /// Each written form the locale's language reads as a unit, whitespace
    /// removed (`sq ft` is `sqft`, as a structure's `unit_written` writes
    /// it), with the units it reads it as: those of the nearest of the
    /// locale and its language chain that has tables (en-GB reads en's, as
    /// its tables are en's: the facts hold one set per language with tables,
    /// along that language's chain, the root's rows among them but those it
    /// removes, en's `K` kilometer); for a locale none of which has tables,
    /// the forms it licenses (CLDR's, the root's and its region layer's).
    units_read: BTreeMap<String, BTreeSet<String>>,
}

impl Locale {
    /// Resolve a locale from the embedded parameters. A tag is maximized by
    /// likely subtags first (`hi` is `hi-Deva-IN`); a tag that does not
    /// maximize is an error ([`Parameters::maximal`]). Each distinct maximal
    /// tag is resolved once per process and kept for its life, so the tags
    /// are the process's configured languages rather than arbitrary per-request
    /// inputs. The cache's lock is held only to find a tag's cell; the locale
    /// resolves outside it, once.
    pub fn get(tag: &str) -> Result<&'static Locale, String> {
        type Cells = HashMap<String, &'static OnceLock<Locale>>;
        static LOCALES: OnceLock<Mutex<Cells>> = OnceLock::new();
        let parameters = Parameters::get();
        let tag = parameters.maximal(tag)?;
        let cell: &'static OnceLock<Locale> = LOCALES
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .entry(tag.clone())
            .or_insert_with(|| Box::leak(Box::new(OnceLock::new())));
        Ok(cell.get_or_init(|| Locale::resolve(parameters, &tag)))
    }

    /// Resolve a maximal tag.
    pub fn resolve(parameters: &Parameters, tag: &str) -> Locale {
        let mut program = Resolution {
            requested: vec![(tag.to_string(),)],
            ..Default::default()
        };
        for (language, maximal) in &parameters.likely {
            if language.contains('-') {
                continue;
            }
            if let Some(script) = maximal.script() {
                program
                    .likely_script
                    .push((language.clone(), script.to_string()));
            }
        }
        program.explicit_parent = parameters.parents.clone();
        for parameter in parameters.parameters.values() {
            program
                .parameter
                .push((parameter.name.clone(), parameter.concept, parameter.level));
            program
                .default_weight
                .push((parameter.name.clone(), parameter.weight));
        }
        program.sets_form = parameters.written_forms.clone();
        program.sets = parameters
            .sets
            .iter()
            .map(|(locale, parameter, option, _)| {
                (locale.clone(), parameter.clone(), option.clone())
            })
            .collect();
        program.weighs = parameters
            .weighs
            .iter()
            .map(|(locale, parameter, option, weight, _)| {
                (locale.clone(), parameter.clone(), option.clone(), *weight)
            })
            .collect();
        program.run();

        let mut chains: BTreeMap<Level, Vec<(usize, String)>> = BTreeMap::new();
        for (level, _, ancestor, depth) in &program.ancestor {
            if *depth > 0 {
                chains
                    .entry(*level)
                    .or_default()
                    .push((*depth, ancestor.clone()));
            }
        }
        let chains: BTreeMap<Level, Vec<String>> = chains
            .into_iter()
            .map(|(level, mut chain)| {
                chain.sort();
                (level, chain.into_iter().map(|(_, tag)| tag).collect())
            })
            .collect();
        let mut licensed: BTreeMap<Concept, BTreeSet<String>> = BTreeMap::new();
        for (_, concept, option) in &program.licensed {
            licensed.entry(*concept).or_default().insert(option.clone());
        }
        let weights = program
            .weight
            .iter()
            .map(|(_, concept, option, weight)| ((*concept, option.clone()), *weight))
            .collect();
        let mut provenance: Vec<Provenance> = program
            .effective
            .iter()
            .map(|(_, parameter, option, from)| Provenance {
                parameter: parameter.clone(),
                option: option.clone(),
                from: from.clone(),
            })
            .collect();
        provenance.sort();
        let units_read = std::iter::once(tag)
            .chain(
                chains
                    .get(&Level::Language)
                    .into_iter()
                    .flatten()
                    .map(String::as_str),
            )
            .find_map(|locale| parameters.read_units.get(locale))
            .cloned()
            .unwrap_or_else(|| licensed_units(&licensed));
        Locale {
            tag: tag.to_string(),
            chains,
            licensed,
            weights,
            provenance,
            units_read,
        }
    }

    /// The units a written form writes in the locale's licensed options,
    /// whatever its language reads; empty where it licenses no such form.
    /// The form is compared by its [`written_form_key`] (`sq ft` is `sqft`).
    pub fn written_units(&self, form: &str) -> BTreeSet<String> {
        licensed_units(&self.licensed)
            .remove(&written_form_key(form))
            .unwrap_or_default()
    }

    /// The units a written form writes in the locale as U2 judges it: the
    /// units its language reads it as, whatever else the written forms
    /// license (en's lone `P` writes no pula), or, for a locale with no
    /// tables, those it licenses; `None` where the form is not listed.
    pub fn units_read(&self, form: &str) -> Option<&BTreeSet<String>> {
        self.units_read.get(&written_form_key(form))
    }

    /// The licensed options of a concept.
    pub fn options(&self, concept: Concept) -> impl Iterator<Item = &str> + '_ {
        self.licensed
            .get(&concept)
            .into_iter()
            .flatten()
            .map(String::as_str)
    }
}

/// Each written form the licensed written-unit options name, whitespace
/// removed, with the units it writes.
fn licensed_units(
    licensed: &BTreeMap<Concept, BTreeSet<String>>,
) -> BTreeMap<String, BTreeSet<String>> {
    let mut units: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for option in licensed.get(&Concept::WrittenUnit).into_iter().flatten() {
        if let Some((form, unit)) = written_unit(option) {
            units
                .entry(written_form_key(form))
                .or_default()
                .insert(unit.to_string());
        }
    }
    units
}

/// A telephone grouping's groups: `3,3..4` is `[(3, 3), (3, 4)]`.
pub fn grouping(option: &str) -> Option<Vec<(usize, usize)>> {
    option
        .split(',')
        .map(|group| match group.split_once("..") {
            Some((low, high)) => Some((low.parse().ok()?, high.parse().ok()?)),
            None => {
                let length = group.parse().ok()?;
                Some((length, length))
            }
        })
        .collect()
}

/// A written form as the locale compares it: its whitespace removed, as a
/// structure's `unit_written` writes it (`sq ft` is `sqft`).
pub fn written_form_key(form: &str) -> String {
    form.split_whitespace().collect()
}

/// A written-unit option: `$` writes `curr-usd` as `$=curr-usd`.
pub fn written_unit_option(form: &str, unit: &str) -> String {
    format!("{form}={unit}")
}

/// A written-unit option's form and unit: `$=curr-usd` is `$` and
/// `curr-usd`. A unit key never holds `=`, so the last one separates them.
pub fn written_unit(option: &str) -> Option<(&str, &str)> {
    option.rsplit_once('=')
}

/// An ordinal suffix option's language, category and suffix:
/// `en:one:st`.
pub fn ordinal_suffix(option: &str) -> Option<(&str, &str, &str)> {
    let (language, rest) = option.split_once(':')?;
    let (category, suffix) = rest.split_once(':')?;
    Some((language, category, suffix))
}

/// The strings of a facts file's list; none where it has no such list.
fn string_list(list: &serde_json::Value) -> Vec<String> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(|value| value.as_str().map(str::to_string))
        .collect()
}

#[cfg(test)]
mod tests;
