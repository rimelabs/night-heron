use super::*;

#[test]
fn a_row_is_listed_once_per_time_under_the_sign_of_its_count() {
    let rows = [
        ("twice".to_string(), 2),
        ("taken off".to_string(), -1),
        ("unused".to_string(), 0),
    ];
    assert_eq!(times(&rows, 1), ["twice", "twice"]);
    assert_eq!(times(&rows, -1), ["taken off"]);
}

#[test]
fn lines_strips_crlf_and_trailing_newline() {
    assert_eq!(lines(b"one\r\ntwo\n"), vec![&b"one"[..], &b"two"[..]]);
    assert_eq!(lines(b"one\ntwo"), vec![&b"one"[..], &b"two"[..]]);
    assert!(lines(b"").is_empty());
}

#[test]
fn scorer_failure_diagnostic_includes_cause_when_present() {
    let with_cause = format_scorer_failure(&ScorerFailure::Inference {
        cause: "session error".into(),
    });
    assert!(with_cause.contains("inference"), "{with_cause}");
    assert!(with_cause.contains("session error"), "{with_cause}");

    let without_cause = format_scorer_failure(&ScorerFailure::Truncated);
    assert!(without_cause.contains("truncated"), "{without_cause}");
    assert!(!without_cause.contains("()"), "{without_cause}");
}
