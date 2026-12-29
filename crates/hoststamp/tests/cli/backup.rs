// SPDX-License-Identifier: FSL-1.1-ALv2

use predicates::prelude::*;
use std::fs;

use super::helpers::command_for_database;

#[test]
fn backup_export_prints_profiles_token_metadata_and_events_without_secrets() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let database = tempdir.path().join("hoststamp.db");

    let mut create = command_for_database(&database);
    create
        .args(["--profile", "team-a", "profile", "new"])
        .assert()
        .success();

    let mut generate = command_for_database(&database);
    generate
        .args(["--profile", "team-a", "generate", "--count", "2"])
        .assert()
        .success();

    let mut token = command_for_database(&database);
    token
        .env("HOSTSTAMP_TOKEN_HASH_KEY", "hash-key")
        .args([
            "--profile",
            "team-a",
            "profile",
            "token",
            "create",
            "--name",
            "deploy",
        ])
        .assert()
        .success();

    let mut export = command_for_database(&database);
    let assert = export.args(["backup", "export"]).assert().success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let payload: serde_json::Value = serde_json::from_str(&output).expect("json");

    assert_eq!(payload["format"], "hoststamp-backup-v1");
    assert!(payload["exported_at_ms"].as_i64().expect("exported_at_ms") > 0);

    let profiles = payload["profiles"].as_array().expect("profiles");
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0]["slug"], "team-a");
    assert_eq!(profiles[0]["last_atomic_value"], 2);

    let profile_tokens = payload["profile_tokens"]
        .as_array()
        .expect("profile tokens");
    assert_eq!(profile_tokens.len(), 1);
    assert_eq!(profile_tokens[0]["name"], "deploy");
    assert!(profile_tokens[0].get("profile_token").is_none());
    assert!(profile_tokens[0].get("token_hash").is_none());

    let events = payload["events"].as_array().expect("events");
    for action in ["profile.create", "generate", "profile.token.create"] {
        assert!(
            events.iter().any(|event| event["action"] == action),
            "missing action {action}"
        );
    }
    assert!(
        !events
            .iter()
            .any(|event| event["action"] == "backup.export")
    );
    assert!(!output.contains("hspt_"));
    assert!(!output.contains("hash-key"));

    let mut audit = command_for_database(&database);
    let assert = audit
        .args(["--json", "events", "--action", "backup.export"])
        .assert()
        .success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let payload: serde_json::Value = serde_json::from_str(&output).expect("json");
    let backup_events = payload["events"].as_array().expect("events");
    assert_eq!(backup_events.len(), 1);
    let backup_event = backup_events.iter().next().expect("backup event");
    assert_eq!(backup_event["metadata"]["profile_count"], 1);
    assert_eq!(backup_event["metadata"]["profile_token_count"], 1);
    assert_eq!(backup_event["metadata"]["event_count"], 3);
}

#[test]
fn backup_import_restores_profiles_and_events_into_empty_database() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let source_database = tempdir.path().join("source.db");
    let target_database = tempdir.path().join("target.db");
    let json_target_database = tempdir.path().join("json-target.db");
    let backup_path = tempdir.path().join("hoststamp-backup.json");

    let mut create = command_for_database(&source_database);
    create
        .args(["--profile", "team-a", "profile", "new"])
        .assert()
        .success();

    let mut generate = command_for_database(&source_database);
    let assert = generate
        .args(["--profile", "team-a", "generate", "--count", "2"])
        .assert()
        .success();
    let generated = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let hostnames = generated.lines().collect::<Vec<_>>();
    assert_eq!(hostnames.len(), 2);

    let mut token = command_for_database(&source_database);
    token
        .env("HOSTSTAMP_TOKEN_HASH_KEY", "hash-key")
        .args([
            "--profile",
            "team-a",
            "profile",
            "token",
            "create",
            "--name",
            "deploy",
        ])
        .assert()
        .success();

    let mut export = command_for_database(&source_database);
    let assert = export.args(["backup", "export"]).assert().success();
    fs::write(&backup_path, &assert.get_output().stdout).expect("backup file");

    let mut import = command_for_database(&target_database);
    import
        .args([
            "backup",
            "import",
            backup_path.to_str().expect("backup path"),
        ])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("imported_profiles = 1")
                .and(predicate::str::contains("imported_events = 3"))
                .and(predicate::str::contains("skipped_profile_tokens = 1")),
        )
        .stderr(predicate::str::contains("skipped profile token metadata"));

    let mut json_import = command_for_database(&json_target_database);
    json_import
        .args([
            "--json",
            "backup",
            "import",
            backup_path.to_str().expect("backup path"),
        ])
        .assert()
        .success()
        .stdout(
            predicate::str::contains(r#""profile_count": 1"#)
                .and(predicate::str::contains(r#""event_count": 3"#))
                .and(predicate::str::contains(
                    r#""skipped_profile_token_count": 1"#,
                )),
        )
        .stderr(predicate::str::contains("skipped profile token metadata"));

    let mut regenerate = command_for_database(&target_database);
    regenerate
        .args(["--profile", "team-a", "regenerate", "--atomic-value", "1"])
        .assert()
        .success()
        .stdout(predicate::str::contains(hostnames[0]));

    let mut list_tokens = command_for_database(&target_database);
    list_tokens
        .args(["--profile", "team-a", "profile", "token", "list"])
        .assert()
        .success()
        .stdout(predicate::str::contains("deploy").not());

    let mut events = command_for_database(&target_database);
    let assert = events
        .args(["--json", "events", "--action", "backup.import"])
        .assert()
        .success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let payload: serde_json::Value = serde_json::from_str(&output).expect("json");
    let events = payload["events"].as_array().expect("events");
    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["metadata"]["profile_count"], 1);
    assert_eq!(events[0]["metadata"]["event_count"], 3);
    assert_eq!(events[0]["metadata"]["skipped_profile_token_count"], 1);
}

#[test]
fn backup_import_restores_deleted_profiles_as_deleted() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let source_database = tempdir.path().join("source.db");
    let target_database = tempdir.path().join("target.db");
    let backup_path = tempdir.path().join("hoststamp-backup.json");

    let mut create = command_for_database(&source_database);
    create
        .args(["--profile", "team-a", "profile", "new"])
        .assert()
        .success();

    let mut generate = command_for_database(&source_database);
    let assert = generate
        .args(["--profile", "team-a", "generate"])
        .assert()
        .success();
    let generated = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");

    let mut delete = command_for_database(&source_database);
    delete
        .args(["--profile", "team-a", "profile", "delete"])
        .write_stdin("team-a\ndelete\n")
        .assert()
        .success();

    let mut export = command_for_database(&source_database);
    let assert = export.args(["backup", "export"]).assert().success();
    let bundle = assert.get_output().stdout.clone();
    fs::write(&backup_path, &bundle).expect("backup file");
    let payload: serde_json::Value = serde_json::from_slice(&bundle).expect("json");
    let deleted = &payload["profiles"][0];
    assert!(deleted["replaced_at_ms"].is_number());
    assert_eq!(deleted["replaced_by_id"], serde_json::Value::Null);
    let deleted_id = deleted["id"].as_str().expect("id");

    let mut import = command_for_database(&target_database);
    import
        .args([
            "backup",
            "import",
            backup_path.to_str().expect("backup path"),
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("imported_profiles = 1"));

    let mut show = command_for_database(&target_database);
    show.args(["--profile", "team-a", "profile", "show"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "profile \"team-a\" does not exist",
        ));

    let mut regenerate = command_for_database(&target_database);
    regenerate
        .args([
            "regenerate",
            "--profile-id",
            deleted_id,
            "--atomic-value",
            "1",
        ])
        .assert()
        .success()
        .stdout(predicate::eq(generated));
}
