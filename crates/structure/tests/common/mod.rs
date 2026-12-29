//! What the toy corpus tests share.

/// A toy corpus entry, `"span text" <node> …`, as (span text, rest); the
/// span text may hold any character but `"`, `<` included.
pub fn split_quoted(entry: &str) -> (String, String) {
    let entry = entry.trim();
    assert!(entry.starts_with('"'), "{entry}");
    let close = entry[1..].find('"').expect("closing quote") + 1;
    (
        entry[1..close].to_string(),
        entry[close + 1..].trim().to_string(),
    )
}
