//! Closed vocabularies, one enum each, spelled exactly as the quark wire
//! schema spells them.

/// A closed vocabulary: a finite set of spellings with one enum variant each.
pub trait ClosedVocabulary: Sized + Copy {
    /// Every spelling, in schema order.
    const VALUES: &'static [&'static str];
    /// Parse a wire spelling.
    fn parse(text: &str) -> Option<Self>;
    /// The wire spelling.
    fn as_str(&self) -> &'static str;
}

macro_rules! closed_vocabulary {
    ($(#[$meta:meta])* $name:ident { $($(#[$variant_meta:meta])* $variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[allow(missing_docs)]
        pub enum $name { $($(#[$variant_meta])* $variant),+ }

        impl $name {
            /// Every variant, in schema order.
            pub const ALL: &'static [$name] = &[$($name::$variant),+];
        }

        impl ClosedVocabulary for $name {
            const VALUES: &'static [&'static str] = &[$($text),+];
            fn parse(text: &str) -> Option<Self> {
                match text { $($text => Some($name::$variant),)+ _ => None }
            }
            fn as_str(&self) -> &'static str {
                match self { $($name::$variant => $text),+ }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(ClosedVocabulary::as_str(self))
            }
        }
    };
}

// ------------------------------------------------------------ core fields

closed_vocabulary!(
    /// `Quantity.sign`. Absent is unsigned.
    Sign { Negative = "negative", ExplicitPositive = "explicit_positive" }
);

closed_vocabulary!(
    /// `Quantity.magnitude` / `Interval.magnitude`: the power of ten a
    /// written magnitude token denotes (K 3, 万 4, लाख 5, M 6, crore 7,
    /// 億 8, B 9, 百億 10, 千億 11, trillion 12, quadrillion 15, 경 16, es trillón 18).
    PowerOfTen {
        Two = "2", Three = "3", Four = "4", Five = "5", Six = "6", Seven = "7",
        Eight = "8", Nine = "9", Ten = "10", Eleven = "11", Twelve = "12",
        Fifteen = "15", Sixteen = "16", Eighteen = "18",
    }
);

impl PowerOfTen {
    /// The exponent.
    pub fn exponent(self) -> u8 {
        match self {
            PowerOfTen::Two => 2,
            PowerOfTen::Three => 3,
            PowerOfTen::Four => 4,
            PowerOfTen::Five => 5,
            PowerOfTen::Six => 6,
            PowerOfTen::Seven => 7,
            PowerOfTen::Eight => 8,
            PowerOfTen::Nine => 9,
            PowerOfTen::Ten => 10,
            PowerOfTen::Eleven => 11,
            PowerOfTen::Twelve => 12,
            PowerOfTen::Fifteen => 15,
            PowerOfTen::Sixteen => 16,
            PowerOfTen::Eighteen => 18,
        }
    }
}

closed_vocabulary!(
    /// `Quantity.unit_class`: derived from the unit's catalogue entry;
    /// `none` when there is no unit. The `ORDER` discriminator for Quantity.
    UnitClass { Currency = "currency", Measurement = "measurement", Counter = "counter", Percent = "percent", None = "none" }
);

closed_vocabulary!(
    /// `Quantity.denomination`: the amount is in the minor unit of the
    /// currency `unit` names (50¢: unit curr-usd, denomination minor).
    /// Absent is the major unit.
    Denomination { Minor = "minor" }
);

closed_vocabulary!(
    /// `Quantity.approximation` / `Interval.approximation`.
    Approximation {
        Approximately = "approximately", PlusOrMinus = "plus_or_minus", GreaterThan = "greater_than",
        LessThan = "less_than", AtLeast = "at_least", AtMost = "at_most", SquareRootOf = "square_root_of",
    }
);

closed_vocabulary!(
    /// `Identifier.scheme`: the kind of label.
    IdentifierScheme {
        Unknown = "unknown", Telephone = "telephone", Postal = "postal", Transit = "transit", Room = "room",
        Docket = "docket", Product = "product", Account = "account", Plate = "plate", Electronic = "electronic",
        ErrorCode = "error_code", RadioOrCode = "radio_or_code", IdNumber = "id_number",
        Combination = "combination", Model = "model", Reference = "reference",
    }
);

closed_vocabulary!(
    /// `Identifier.separator`: what preceded a segment in the written form.
    IdentifierSeparator {
        None = "none", Hyphen = "hyphen", Dot = "dot", Space = "space", Paren = "paren", Slash = "slash",
        Hash = "hash", Colon = "colon", At = "at", Underscore = "underscore", Star = "star",
        Backslash = "backslash", Plus = "plus", CloseParen = "close_paren", Superscript = "superscript",
    }
);

closed_vocabulary!(
    /// `Identifier.electronic_kind`.
    ElectronicKind {
        Email = "email", Url = "url", Domain = "domain", Handle = "handle", Hashtag = "hashtag", File = "file",
        Technical = "technical",
    }
);

closed_vocabulary!(
    /// `TemporalName.written_order`: which written field went to which slot.
    WrittenOrder {
        DayMonthYear = "dmy", MonthDayYear = "mdy", YearMonthDay = "ymd", MonthYear = "my", MonthDay = "md",
        DayMonth = "dm", MonthWordDay = "month_word_day", DayMonthWord = "day_month_word",
        MonthWordYear = "month_word_year",
        MonthWordDayYear = "month_word_day_year",
        DayMonthWordYear = "day_month_word_year",
        YearMonth = "ym", DayYear = "dy",
    }
);

closed_vocabulary!(
    /// `TemporalName.weekday`.
    Weekday {
        Monday = "monday", Tuesday = "tuesday", Wednesday = "wednesday", Thursday = "thursday",
        Friday = "friday", Saturday = "saturday", Sunday = "sunday",
    }
);

closed_vocabulary!(
    /// `TemporalName.month`, canonical 1..12 (month words resolve here).
    Month {
        January = "1", February = "2", March = "3", April = "4", May = "5", June = "6", July = "7",
        August = "8", September = "9", October = "10", November = "11", December = "12",
    }
);

impl Month {
    /// 1..=12.
    pub fn number(self) -> u8 {
        Month::ALL.iter().position(|m| *m == self).expect("variant") as u8 + 1
    }

    /// Days in the month of the given year. Without a year February has 29:
    /// the leap check applies only when the year is present (T3).
    pub fn days(self, year: Option<u32>) -> u8 {
        match self {
            Month::February => {
                let leap = year.is_none_or(|y| (y % 4 == 0 && y % 100 != 0) || y % 400 == 0);
                if leap { 29 } else { 28 }
            }
            Month::April | Month::June | Month::September | Month::November => 30,
            _ => 31,
        }
    }
}

closed_vocabulary!(
    /// `TemporalName.named_era`.
    NamedEra { Reiwa = "reiwa", Heisei = "heisei", Showa = "showa", Taisho = "taisho", Meiji = "meiji", Minguo = "minguo" }
);

closed_vocabulary!(
    /// `TemporalName.part_of_period`.
    PartOfPeriod { Early = "early", Mid = "mid", Late = "late" }
);

closed_vocabulary!(
    /// `TemporalName.role`: how a year pair's second year stands to its
    /// first (`1476/77`, either year).
    YearPairRole {
        /// One of the two, said with "or" (`1476/77-1515` "fourteen
        /// seventy-six or seventy-seven to fifteen fifteen").
        Alternative = "alternative",
        /// A slashed year pair whose relation the text doesn't state, read
        /// with "slash" (`1476/77` "fourteen seventy-six slash
        /// seventy-seven").
        Unstated = "unstated",
    }
);

closed_vocabulary!(
    /// `TemporalName.meridiem`.
    Meridiem { Am = "am", Pm = "pm" }
);

closed_vocabulary!(
    /// `TemporalName.named_time`.
    NamedTime { Noon = "noon", Midnight = "midnight" }
);

closed_vocabulary!(
    /// `TemporalName.day_part`, when written.
    DayPart {
        Morning = "morning", Afternoon = "afternoon", Evening = "evening", Night = "night", Dawn = "dawn",
        LateAfternoon = "late_afternoon", Midday = "midday", Daytime = "daytime",
    }
);

closed_vocabulary!(
    /// `TemporalName.fiscal_period`.
    FiscalPeriod { Q1 = "q1", Q2 = "q2", Q3 = "q3", Q4 = "q4", H1 = "h1", H2 = "h2", Year = "year" }
);

impl FiscalPeriod {
    /// The month of the fiscal year the period opens with, its place in the
    /// year: `q2` opens with the fourth, `h2` with the seventh; `None` for the
    /// whole year, which has no place in one.
    pub fn opening_month(self) -> Option<u8> {
        match self {
            FiscalPeriod::Q1 | FiscalPeriod::H1 => Some(1),
            FiscalPeriod::Q2 => Some(4),
            FiscalPeriod::Q3 | FiscalPeriod::H2 => Some(7),
            FiscalPeriod::Q4 => Some(10),
            FiscalPeriod::Year => None,
        }
    }
}

closed_vocabulary!(
    /// `SequencePosition.construction`.
    PositionConstruction { Plain = "plain", Regnal = "regnal", Series = "series", NumberedName = "numbered_name" }
);

closed_vocabulary!(
    /// `SequencePosition.written_form`.
    PositionWrittenForm {
        ArabicSuffixed = "arabic_suffixed", ArabicPrefixed = "arabic_prefixed", ArabicBare = "arabic_bare",
        Roman = "roman", Ethiopic = "ethiopic",
    }
);

closed_vocabulary!(
    /// `IndexVector.scheme`.
    IndexScheme {
        Version = "version", NetworkAddress = "network_address", Section = "section", ChapterVerse = "chapter_verse",
        Outline = "outline", Accession = "accession", Ticker = "ticker", Other = "other",
    }
);

closed_vocabulary!(
    /// `IndexVector.separator`.
    IndexSeparator { Dot = "dot", Colon = "colon", Hyphen = "hyphen", Comma = "comma", Paren = "paren" }
);

closed_vocabulary!(
    /// `DistributivePair.role`: the content of the pairing.
    PairRole {
        Score = "score", WinLossRecord = "win_loss_record", Vitals = "vitals", VisualAcuity = "visual_acuity",
        Odds = "odds", Ratio = "ratio", Split = "split", OutOf = "out_of", AttemptLine = "attempt_line",
        RateInPopulation = "rate_in_population", Dimensions = "dimensions", RaceSplit = "race_split",
        RadioCode = "radio_code", DrugStrength = "drug_strength", Juxtaposition = "juxtaposition",
        SetsRepetitions = "sets_repetitions", TeamFormat = "team_format", Series = "series",
        RunsWickets = "runs_wickets", StatLine = "stat_line", FertilizerGrade = "fertilizer_grade", Conversion = "conversion",
    }
);

impl PairRole {
    /// The structural rule that bounds the values of this role's parts, if
    /// one does: an out-of or attempt line (P3), a split (P4), vitals (P5),
    /// odds, a ratio or a rate in a population (P6), a cricket total (P8).
    pub fn value_rule(self) -> Option<crate::constraints::Rule> {
        use crate::constraints::Rule;
        match self {
            PairRole::OutOf | PairRole::AttemptLine => Some(Rule::P3),
            PairRole::Split => Some(Rule::P4),
            PairRole::Vitals => Some(Rule::P5),
            PairRole::Odds | PairRole::Ratio | PairRole::RateInPopulation => Some(Rule::P6),
            PairRole::RunsWickets => Some(Rule::P8),
            _ => None,
        }
    }
}

closed_vocabulary!(
    /// `Interval.end_abbreviated`: the only spelling is `true`.
    EndAbbreviated { True = "true" }
);

closed_vocabulary!(
    /// `Text.expansion_class`.
    ExpansionClass { Abbreviation = "abbreviation", Symbol = "symbol", Whitelist = "whitelist" }
);

closed_vocabulary!(
    /// `HeadedNumber.head_position`.
    HeadPosition { Before = "before", After = "after" }
);

closed_vocabulary!(
    /// `proclitic_function` and `enclitic_function` (attachments): the
    /// function of a clitic on either side, named by its gloss.
    CliticFunction {
        In = "in", To = "to", From = "from", As = "as", Like = "like", Definite = "definite", And = "and", Also = "also",
        That = "that", On = "on", Then = "then", By = "by", For = "for", Of = "of", With = "with", Every = "every",
    }
);

closed_vocabulary!(
    /// `suffix_function` (attachment).
    SuffixFunction {
        Plural = "plural", Possessive = "possessive", CaseMarker = "case_marker", CountingNoun = "counting_noun",
        Collective = "collective", OrdinalMarker = "ordinal_marker", Particle = "particle", Derivation = "derivation",
        Copula = "copula", PhoneticComplement = "phonetic_complement", Cohort = "cohort",
    }
);

// ------------------------------------------------------------ attributes

closed_vocabulary!(
    /// `~grouping`. `chunked` = group sizes follow the scheme/separators.
    DigitGrouping {
        WholeNumber = "whole_number", Pairs = "pairs", DigitByDigit = "digit_by_digit", Hundreds = "hundreds",
        Chunked = "chunked",
    }
);
closed_vocabulary!(
    /// `~zero_word`.
    ZeroWord { Oh = "oh", Zero = "zero", Nought = "nought", Nil = "nil" }
);
closed_vocabulary!(
    /// `~gender`.
    Gender { Masculine = "masculine", Feminine = "feminine", Neuter = "neuter", Common = "common" }
);
closed_vocabulary!(
    /// `~number`.
    GrammaticalNumber { Singular = "singular", Dual = "dual", Plural = "plural" }
);
closed_vocabulary!(
    /// `~case`.
    GrammaticalCase {
        Nominative = "nominative", Accusative = "accusative", Genitive = "genitive", Dative = "dative",
        Oblique = "oblique", Construct = "construct", Ablative = "ablative", Absolutive = "absolutive",
        Allative = "allative", Equative = "equative", Instrumental = "instrumental", Locative = "locative",
        Prosecutive = "prosecutive", Relative = "relative",
    }
);
closed_vocabulary!(
    /// `~definiteness`.
    Definiteness { Definite = "definite", Indefinite = "indefinite" }
);
closed_vocabulary!(
    /// `~agreement_provenance`.
    AgreementProvenance { WrittenEvidence = "written_evidence", Context = "context", Default = "default" }
);
closed_vocabulary!(
    /// `~numeral_system`.
    NumeralSystem {
        Sino = "sino", Native = "native", WesternDigits = "western_digits",
        EasternArabicDigits = "eastern_arabic_digits", Devanagari = "devanagari", NkoDigits = "nko_digits",
        TibetanDigits = "tibetan_digits", Vigesimal = "vigesimal", Ethiopic = "ethiopic",
    }
);
closed_vocabulary!(
    /// `~register`.
    Register { Formal = "formal", Colloquial = "colloquial" }
);
closed_vocabulary!(
    /// `~article`.
    ArticleUse { With = "with", Bare = "bare" }
);
closed_vocabulary!(
    /// `~unit_wording`.
    UnitWording {
        Expanded = "expanded", Symbol = "symbol", Letters = "letters", Clipped = "clipped",
        Incorporated = "incorporated",
    }
);
closed_vocabulary!(
    /// `~year_reading`.
    YearReading { Pairs = "pairs", Full = "full", Hundreds = "hundreds", DigitByDigit = "digit_by_digit" }
);
closed_vocabulary!(
    /// `~date_order`.
    DateOrder { DayMonthYear = "day_month_year", MonthDayYear = "month_day_year", YearMonthDay = "year_month_day" }
);
closed_vocabulary!(
    /// `~day_form`.
    DayForm { Ordinal = "ordinal", Cardinal = "cardinal" }
);
closed_vocabulary!(
    /// `~clock_style`.
    ClockStyle {
        TwentyFourHour = "twenty_four_hour", TwelveHour = "twelve_hour", Relative = "relative",
        DialNumeral = "dial_numeral", Military = "military",
    }
);
closed_vocabulary!(
    /// `~connector`.
    Connector {
        To = "to", Through = "through", Until = "until", And = "and", Over = "over", By = "by", For = "for",
        OutOf = "out_of", Of = "of", In = "in", Versus = "versus", None = "none", Pause = "pause", Slash = "slash",
        With = "with",
    }
);
closed_vocabulary!(
    /// `~separator_reading`.
    SeparatorReading { Silent = "silent", Pause = "pause", Spoken = "spoken" }
);
closed_vocabulary!(
    /// `~minor_unit_style`.
    MinorUnitStyle { AndMinor = "and_minor", Juxtaposed = "juxtaposed", Decimal = "decimal" }
);
closed_vocabulary!(
    /// `~magnitude_wording`.
    MagnitudeWording { Word = "word", Letter = "letter" }
);
closed_vocabulary!(
    /// `~position_form`.
    PositionForm { Ordinal = "ordinal", Cardinal = "cardinal" }
);
closed_vocabulary!(
    /// `~letter_pronunciation`: `FLOWERS` as "F L O W E R S" / "flowers";
    /// `expanded` each letter as the word it abbreviates (`24L` "two four left").
    LetterPronunciation { Spelled = "spelled", AsWord = "as_word", Expanded = "expanded" }
);
closed_vocabulary!(
    /// `~unit_once`.
    UnitOnce { True = "true", False = "false" }
);
closed_vocabulary!(
    /// `~prefix_letter`: `v1.2.3` as silent / "vee" / "version".
    PrefixLetter { Silent = "silent", Letter = "letter", Word = "word" }
);
closed_vocabulary!(
    /// `~letter_separator`.
    LetterSeparator { None = "none", Pause = "pause" }
);
closed_vocabulary!(
    /// `~case_style`.
    CaseStyle { AsWritten = "as_written", Lower = "lower", Upper = "upper" }
);
closed_vocabulary!(
    /// `~decimal_mark`: the decimal mark as written, by its Unicode name
    /// (es-419 `1,5` comma "uno coma cinco", `4.25` full_stop "cuatro punto
    /// veinticinco").
    DecimalMark { Comma = "comma", FullStop = "full_stop" }
);

#[cfg(test)]
mod tests;
