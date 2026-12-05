use quasar::cli::usage::{QuotaSnapshot, UsageTarget, fetch, format_iso_utc};
use std::path::PathBuf;

const SAMPLE_USAGE: &str = r#"{"conversation_id":"","status":"SUCCESS","response":"...","command":{"name":"usage","data":{"description":"Shared quota.","groups":[{"name":"Gemini Models","description":"Models within this group: Gemini 4 Neon","buckets":[{"id":"gemini-weekly","name":"Weekly Limit Remaining","description":"Weekly","window":"weekly","remaining_fraction":0.997,"reset_time":"2026-12-11T19:30:46Z"},{"id":"gemini-5h","name":"Five Hour Limit Remaining","description":"5h","window":"5h","remaining_fraction":0.941,"reset_time":"2026-12-05T19:09:50Z"}]},{"name":"Claude and GPT models","description":"Models within this group: Claude Sonnet 5.5","buckets":[{"id":"3p-weekly","name":"Weekly Limit Remaining","description":"Weekly","window":"weekly","remaining_fraction":0.80,"reset_time":"2026-12-12T16:51:58Z"},{"id":"3p-5h","name":"Five Hour Limit Remaining","description":"5h","window":"5h","remaining_fraction":0.42,"reset_time":"2026-12-05T21:51:58Z"}]}]}}}"#;

#[test]
fn parses_usage_json_and_picks_group_for_model() {
    let snapshot = QuotaSnapshot::parse(&format!("some log line\n{SAMPLE_USAGE}\n")).unwrap();
    assert_eq!(snapshot.groups.len(), 2);
    assert_eq!(
        snapshot.compact_summary(Some("gemini-4-neon-medium")),
        "5ч 94% · Нед 100%"
    );
    assert_eq!(
        snapshot.compact_summary(Some("claude-sonnet-5-5-high")),
        "5ч 42% · Нед 80%"
    );
    // When no model is selected, picks the group with the lowest remaining quota.
    assert_eq!(snapshot.compact_summary(None), "5ч 42% · Нед 80%");
    assert!((snapshot.lowest_fraction() - 0.42).abs() < 1e-6);
}

#[test]
fn rejects_error_and_empty_usage_payloads() {
    assert!(
        QuotaSnapshot::parse(r#"{"status":"ERROR","error":"auth expired"}"#)
            .unwrap_err()
            .to_string()
            .contains("auth expired")
    );
    assert!(
        QuotaSnapshot::parse(
            r#"{"status":"SUCCESS","command":{"name":"usage","data":{"groups":[]}}}"#
        )
        .is_err()
    );
}

#[test]
fn formats_iso_utc_timestamps() {
    assert_eq!(format_iso_utc("2026-12-05T19:09:50Z"), "05.12 19:09 UTC");
    assert_eq!(format_iso_utc(""), "—");
}

#[test]
fn fetches_usage_from_fake_cli_subprocess() {
    let python = std::env::var("QUASAR_TEST_PYTHON").unwrap_or_else(|_| "python".into());
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fake_cli.py");
    let snapshot = fetch(UsageTarget {
        executable: PathBuf::from(python),
        arguments: vec![script.to_string_lossy().into()],
        cwd: Some(PathBuf::from(env!("CARGO_MANIFEST_DIR"))),
        ssh_host: None,
    })
    .unwrap();
    assert_eq!(snapshot.groups.len(), 2);
    assert_eq!(
        snapshot.compact_summary(Some("gemini-test-high")),
        "5ч 84% · Нед 95%"
    );
    assert_eq!(
        snapshot.compact_summary(Some("claude-test-high")),
        "5ч 61% · Нед 72%"
    );
}
