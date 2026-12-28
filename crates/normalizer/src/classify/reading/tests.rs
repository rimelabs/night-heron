use super::*;
use night_heron_structure::catalogue::Catalogues;

#[test]
fn an_email_ends_at_its_last_delegated_domain() {
    let mut tables = Catalogues::empty();
    for domain in [
        "ca",
        "com",
        "ac",
        "ai",
        "uk",
        "de",
        "dev",
        "jp",
        "\u{440}\u{444}",
        "\u{92d}\u{93e}\u{930}\u{924}",
    ] {
        tables.insert(TOP_LEVEL_DOMAIN_TABLE, domain, "delegated");
    }
    // A domain that is a word of the language too ends a host as any other.
    tables.insert(TOP_LEVEL_DOMAIN_TABLE, "it", "word");
    // Each `|` of `expected` is where the dot was cut with a full stop said.
    for (written, expected) in [
        // Before a lower-case letter the cut dot ends no sentence.
        ("a@mail.utoronto.ca.and I", "a@mail.utoronto.ca and I"),
        ("a@x.example.com.for it.", "a@x.example.com for it."),
        ("x@firma.de.termin", "x@firma.de termin"),
        // Before a capital, a German noun's too, or a letter of a script without
        // case it does.
        ("a@x.ca.I'll call", "a@x.ca|I'll call"),
        ("a@example.ai.Then", "a@example.ai|Then"),
        ("a@EXAMPLE.AI.Then", "a@EXAMPLE.AI|Then"),
        ("x@firma.de.Termin", "x@firma.de|Termin"),
        ("a@x.com.\u{5e9}\u{5dc}", "a@x.com|\u{5e9}\u{5dc}"),
        // A word of a script written without spaces is no part of the host.
        ("a@x.ac.jp\u{3078}", "a@x.ac.jp\u{3078}"),
        ("a@x.jp.\u{6771}\u{4eac}", "a@x.jp.\u{6771}\u{4eac}"),
        // Before a digit it ends none.
        ("a@example.ai.5", "a@example.ai 5"),
        // A host of another script's letters, its domain in capitals.
        ("info@m\u{fc}nchen.de.Danach", "info@m\u{fc}nchen.de|Danach"),
        // A host holds its letters' marks (hi `उदाहरण.भारत`).
        (
            "a@\u{909}\u{926}\u{93e}\u{939}\u{930}\u{923}.\u{92d}\u{93e}\u{930}\u{924}.Then",
            "a@\u{909}\u{926}\u{93e}\u{939}\u{930}\u{923}.\u{92d}\u{93e}\u{930}\u{924}|Then",
        ),
        // A name that ends in a combining mark ends at its letter.
        ("jose\u{301}@example.ai.Then", "jose\u{301}@example.ai|Then"),
        (
            "jos\u{e9}@\u{43f}\u{440}\u{438}.\u{420}\u{424}.\u{434}\u{430}",
            "jos\u{e9}@\u{43f}\u{440}\u{438}.\u{420}\u{424} \u{434}\u{430}",
        ),
        // A host that ends on a delegated domain, or has none, is not cut.
        ("a@example.ai. Then", "a@example.ai. Then"),
        ("a@example.ai.", "a@example.ai."),
        ("a@example.co.uk", "a@example.co.uk"),
        ("a@example.com.it", "a@example.com.it"),
        ("a@example.it.and I", "a@example.it and I"),
        ("info@m\u{fc}nchen.de", "info@m\u{fc}nchen.de"),
        ("a@intranet.local", "a@intranet.local"),
        // One for private or special use ends a host past a delegated label.
        ("admin@db.dev.local", "admin@db.dev.local"),
        ("ops@db.dev.internal", "ops@db.dev.internal"),
        ("admin@db.dev.local.and I", "admin@db.dev.local and I"),
        ("@giulia.b99 x@y", "@giulia.b99 x@y"),
    ] {
        let mut chars: Vec<char> = written.chars().collect();
        for stop in email_ends(&mut chars, &tables) {
            assert_eq!(chars[stop], ' ', "{written}");
            chars[stop] = '|';
        }
        assert_eq!(chars.into_iter().collect::<String>(), expected, "{written}");
    }
}

/// The words read around what no path reads keep each combining mark with
/// the letter it follows, in a script written without spaces too (ja
/// `か\u{3099}き`, Thai `\u{e01}\u{e49}\u{e02}`).
#[test]
fn a_written_word_keeps_its_combining_marks() {
    for (text, expected) in [
        (
            "\u{304b}\u{3099}\u{304d}",
            vec!["\u{304b}\u{3099}", "\u{304d}"],
        ),
        ("\u{e01}\u{e49}\u{e02}", vec!["\u{e01}\u{e49}", "\u{e02}"]),
        ("cafe\u{301} ~20", vec!["cafe\u{301}", "~20"]),
    ] {
        let chars: Vec<char> = text.chars().collect();
        let words: Vec<String> = written_word_ranges(&chars)
            .iter()
            .map(|word| chars[word.start..word.end].iter().collect())
            .collect();
        assert_eq!(words, expected, "{text}");
    }
}
