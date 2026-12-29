// SPDX-License-Identifier: FSL-1.1-ALv2

use hoststamp_core::{
    profile::ProfileSlug,
    storage::{ProfileStore, StorageUrl},
};
use predicates::prelude::*;
use std::fs;

use super::helpers::{command_for_database, command_with_database, future_timestamp_ms};

#[test]
fn profile_show_seeds_default_profile() {
    let (mut cmd, _tempdir) = command_with_database();
    cmd.args(["profile", "--profile", "_", "show"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("[profile]")
                .and(predicate::str::contains(r#"slug = "_""#))
                .and(predicate::str::contains(r#"access = "private""#))
                .and(predicate::str::contains("last_atomic_value = 0"))
                .and(predicate::str::contains("[profile.config.word1]")),
        );
}

#[test]
fn profile_commands_create_show_list_and_delete_profiles() {
    let (mut create, tempdir) = command_with_database();
    create
        .args(["--profile", "team-a", "profile", "new"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("[profile]")
                .and(predicate::str::contains(r#"slug = "team-a""#))
                .and(predicate::str::contains("last_atomic_value = 0")),
        );

    let database = tempdir.path().join("hoststamp.db");
    let mut list = command_for_database(&database);
    list.arg("profile").arg("list").assert().success().stdout(
        predicate::str::contains("slug\tid\taccess\tlast_atomic_value")
            .and(predicate::str::contains("team-a\t"))
            .and(predicate::str::contains("\tprivate\t"))
            .and(predicate::str::contains("\t0")),
    );

    let mut show = command_for_database(&database);
    show.args(["--profile", "team-a", "profile", "show"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains(r#"slug = "team-a""#)
                .and(predicate::str::contains("[profile.config.word1]")),
        );

    let mut delete = command_for_database(&database);
    delete
        .args(["--profile", "team-a", "profile", "delete"])
        .write_stdin("team-a\ndelete\n")
        .assert()
        .success()
        .stdout(predicate::str::contains(r#"deleted profile "team-a""#))
        .stderr(predicate::str::contains("confirm profile deletion"));

    let mut deleted_show = command_for_database(&database);
    deleted_show
        .args(["--profile", "team-a", "profile", "show"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "profile \"team-a\" does not exist",
        ));
}

#[test]
fn profile_clone_copies_config_to_private_zero_counter_profile() {
    let (mut create, tempdir) = command_with_database();
    create
        .args(["--profile", "team-a", "profile", "new"])
        .assert()
        .success();

    let database = tempdir.path().join("hoststamp.db");
    let mut config = command_for_database(&database);
    config
        .args([
            "--profile",
            "team-a",
            "config",
            "set",
            "--word1-lengths",
            "4",
        ])
        .write_stdin("team-a\nreplace\n")
        .assert()
        .success();

    let mut access = command_for_database(&database);
    access
        .args([
            "--profile",
            "team-a",
            "profile",
            "set-access",
            "--access",
            "public",
        ])
        .assert()
        .success();

    let mut generate = command_for_database(&database);
    generate
        .args(["--profile", "team-a", "generate", "--count", "2"])
        .assert()
        .success();

    let mut clone = command_for_database(&database);
    clone
        .args(["--profile", "team-a", "profile", "clone", "team-a-test"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains(r#"slug = "team-a-test""#)
                .and(predicate::str::contains(r#"access = "private""#))
                .and(predicate::str::contains("last_atomic_value = 0"))
                .and(predicate::str::contains("lengths = [4]")),
        );

    let mut source = command_for_database(&database);
    source
        .args(["--profile", "team-a", "profile", "show"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains(r#"access = "public""#)
                .and(predicate::str::contains("last_atomic_value = 2")),
        );

    let mut duplicate = command_for_database(&database);
    duplicate
        .args(["--profile", "team-a", "profile", "clone", "team-a-test"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("already exists"));

    let mut events = command_for_database(&database);
    let assert = events
        .args([
            "--json",
            "events",
            "--profile-slug",
            "team-a-test",
            "--action",
            "profile.clone",
        ])
        .assert()
        .success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let payload: serde_json::Value = serde_json::from_str(&output).expect("json");
    let events = payload["events"].as_array().expect("events");

    assert_eq!(events.len(), 1);
    assert_eq!(events[0]["action"], "profile.clone");
    assert_eq!(events[0]["profile_slug"], "team-a-test");
    assert_eq!(events[0]["metadata"]["source_profile_slug"], "team-a");
    assert_eq!(events[0]["metadata"]["source_access"], "public");
    assert_eq!(events[0]["metadata"]["access"], "private");
}

#[test]
fn profile_export_import_preserves_profile_identity() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let source_database = tempdir.path().join("source.db");
    let target_database = tempdir.path().join("target.db");
    let export_path = tempdir.path().join("team-a.json");

    let mut create = command_for_database(&source_database);
    create
        .args(["--profile", "team-a", "profile", "new"])
        .assert()
        .success();

    let mut access = command_for_database(&source_database);
    access
        .args([
            "--profile",
            "team-a",
            "profile",
            "set-access",
            "--access",
            "public",
        ])
        .assert()
        .success();

    let mut generate = command_for_database(&source_database);
    generate
        .args(["--profile", "team-a", "generate", "--count", "2"])
        .assert()
        .success();

    let mut export = command_for_database(&source_database);
    let assert = export
        .args(["--profile", "team-a", "profile", "export"])
        .assert()
        .success();
    let exported = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let payload: serde_json::Value = serde_json::from_str(&exported).expect("json");
    let exported_id = payload["id"].as_str().expect("id").to_owned();

    assert_eq!(payload["format"], "hoststamp-profile-v1");
    assert_eq!(payload["slug"], "team-a");
    assert_eq!(payload["access"], "public");
    assert_eq!(payload["last_atomic_value"], 2);
    assert_eq!(payload["config_hash"].as_str().expect("hash").len(), 64);

    fs::write(&export_path, exported).expect("export file");

    let mut import = command_for_database(&target_database);
    import
        .args(["profile", "import", export_path.to_str().expect("path")])
        .assert()
        .success()
        .stdout(
            predicate::str::contains(format!(r#"id = "{exported_id}""#))
                .and(predicate::str::contains(r#"slug = "team-a""#))
                .and(predicate::str::contains(r#"access = "public""#))
                .and(predicate::str::contains("last_atomic_value = 2")),
        );

    let mut next = command_for_database(&target_database);
    let assert = next
        .args(["--profile", "team-a", "generate", "--json"])
        .assert()
        .success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let payload: serde_json::Value = serde_json::from_str(&output).expect("json");
    assert_eq!(payload["hostnames"][0]["profile"], "team-a");
    assert_eq!(payload["hostnames"][0]["atomic_value"], 3);
}

#[test]
fn profile_import_replacement_requires_confirmation() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let source_database = tempdir.path().join("source.db");
    let target_database = tempdir.path().join("target.db");
    let export_path = tempdir.path().join("team-a.json");

    let mut create = command_for_database(&source_database);
    create
        .args(["--profile", "team-a", "profile", "new"])
        .assert()
        .success();

    let mut export = command_for_database(&source_database);
    let assert = export
        .args(["--profile", "team-a", "profile", "export"])
        .assert()
        .success();
    let exported = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    fs::write(&export_path, &exported).expect("export file");

    let mut import = command_for_database(&target_database);
    import
        .args(["profile", "import", export_path.to_str().expect("path")])
        .assert()
        .success();

    let mut replacement: serde_json::Value = serde_json::from_str(&exported).expect("json");
    replacement["last_atomic_value"] = serde_json::json!(9);
    fs::write(
        &export_path,
        serde_json::to_string_pretty(&replacement).expect("json"),
    )
    .expect("replacement file");

    let mut cancelled = command_for_database(&target_database);
    cancelled
        .args(["profile", "import", export_path.to_str().expect("path")])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "profile import replacement requires interactive confirmation",
        ));

    let mut wrong_slug = command_for_database(&target_database);
    wrong_slug
        .args(["profile", "import", export_path.to_str().expect("path")])
        .write_stdin("wrong-slug\n")
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "profile import replacement cancelled",
        ));

    let mut wrong_action = command_for_database(&target_database);
    wrong_action
        .args(["profile", "import", export_path.to_str().expect("path")])
        .write_stdin("team-a\nno\n")
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "profile import replacement cancelled",
        ));

    let mut confirmed = command_for_database(&target_database);
    confirmed
        .args(["profile", "import", export_path.to_str().expect("path")])
        .write_stdin("team-a\nreplace\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("last_atomic_value = 9"))
        .stderr(predicate::str::contains("confirm profile import"));
}

#[test]
fn profile_import_rejects_invalid_export_hash() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let source_database = tempdir.path().join("source.db");
    let target_database = tempdir.path().join("target.db");
    let export_path = tempdir.path().join("team-a.json");

    let mut create = command_for_database(&source_database);
    create
        .args(["--profile", "team-a", "profile", "new"])
        .assert()
        .success();

    let mut export = command_for_database(&source_database);
    let assert = export
        .args(["--profile", "team-a", "profile", "export"])
        .assert()
        .success();
    let exported = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let mut payload: serde_json::Value = serde_json::from_str(&exported).expect("json");
    payload["config_hash"] = serde_json::json!("bad-hash");
    fs::write(
        &export_path,
        serde_json::to_string_pretty(&payload).expect("json"),
    )
    .expect("export file");

    let mut import = command_for_database(&target_database);
    import
        .args(["profile", "import", export_path.to_str().expect("path")])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "profile import config_hash does not match config",
        ));
}

#[test]
fn profile_reset_atomic_value_sets_the_stored_counter() {
    let (mut generate, tempdir) = command_with_database();
    generate.arg("generate").assert().success();

    let database = tempdir.path().join("hoststamp.db");
    let mut reset = command_for_database(&database);
    reset
        .args(["profile", "reset-atomic-value", "--atomic-value", "10"])
        .write_stdin("_\nreset\n")
        .assert()
        .success()
        .stdout(predicate::str::contains("last_atomic_value = 10"))
        .stderr(
            predicate::str::contains("changes its stored atomic value from 1 to 10").and(
                predicate::str::contains(
                    "The next profile-backed generation will use atomic value 11",
                ),
            ),
        );

    let mut next = command_for_database(&database);
    let assert = next.args(["generate", "--json"]).assert().success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let payload: serde_json::Value = serde_json::from_str(&output).expect("json");
    assert_eq!(payload["hostnames"][0]["atomic_value"], 11);
}

#[test]
fn profile_access_and_token_commands_manage_api_auth() {
    let (mut create, tempdir) = command_with_database();
    create
        .args(["--profile", "team-a", "profile", "new"])
        .assert()
        .success();

    let database = tempdir.path().join("hoststamp.db");
    let mut access = command_for_database(&database);
    access
        .args([
            "--profile",
            "team-a",
            "profile",
            "set-access",
            "--access",
            "public",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains(r#"access = "public""#));

    let mut create_token = command_for_database(&database);
    create_token.env("HOSTSTAMP_TOKEN_HASH_KEY", "hash-key");
    let expires_at_ms = future_timestamp_ms();
    let expires_at_ms_arg = expires_at_ms.to_string();
    let assert = create_token
        .args([
            "--profile",
            "team-a",
            "profile",
            "token",
            "create",
            "--name",
            "deploy",
            "--expires-at-ms",
            &expires_at_ms_arg,
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("token = \"hspt_"))
        .stdout(predicate::str::contains(format!(
            "expires_at_ms = {expires_at_ms}"
        )));
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let token_id = output
        .lines()
        .find_map(|line| line.strip_prefix("token_id = \""))
        .and_then(|value| value.strip_suffix('"'))
        .expect("token id")
        .to_owned();

    let mut list = command_for_database(&database);
    list.args(["--profile", "team-a", "profile", "token", "list"])
        .assert()
        .success()
        .stdout(predicate::str::contains("deploy"))
        .stdout(predicate::str::contains(expires_at_ms.to_string()));

    let mut revoke = command_for_database(&database);
    revoke
        .args([
            "--profile",
            "team-a",
            "profile",
            "token",
            "revoke",
            &token_id,
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("revoked_at_ms = "));
}

#[test]
fn profile_token_create_rejects_non_positive_expiration() {
    let (mut create, tempdir) = command_with_database();
    create
        .args(["--profile", "team-a", "profile", "new"])
        .assert()
        .success();

    let database = tempdir.path().join("hoststamp.db");
    let mut create_token = command_for_database(&database);
    create_token
        .env("HOSTSTAMP_TOKEN_HASH_KEY", "hash-key")
        .args([
            "--profile",
            "team-a",
            "profile",
            "token",
            "create",
            "--name",
            "deploy",
            "--expires-at-ms",
            "0",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "token expiration must be a positive",
        ));
}

#[test]
fn profile_history_supports_regenerating_replaced_profiles_by_id() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let database = tempdir.path().join("hoststamp.db");
    let mut generate = command_for_database(&database);

    let assert = generate
        .args(["--profile", "team-a", "generate"])
        .assert()
        .success();
    let generated = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let generated = generated.trim().to_owned();

    let mut replace = command_for_database(&database);
    replace
        .args([
            "--profile",
            "team-a",
            "config",
            "set",
            "--word1-lengths",
            "4",
        ])
        .write_stdin("team-a\nreplace\n")
        .assert()
        .success();

    let store = ProfileStore::open(&StorageUrl::Sqlite(database.clone())).expect("store");
    let slug = "team-a".parse::<ProfileSlug>().expect("slug");
    let history = store.list_profile_history(&slug).expect("history");
    assert_eq!(history.len(), 2);
    assert!(history[0].replaced_at_ms.is_some());
    assert_eq!(history[0].replaced_by_id, Some(history[1].id));
    assert!(history[1].replaced_at_ms.is_none());
    let retired_id = history[0].id.to_string();
    let replacement_id = history[1].id.to_string();

    let mut history_cmd = command_for_database(&database);
    history_cmd
        .args(["--profile", "team-a", "profile", "history"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("slug\tid\tstate\taccess\tlast_atomic_value")
                .and(predicate::str::contains(&retired_id))
                .and(predicate::str::contains(&replacement_id))
                .and(predicate::str::contains("\treplaced\t"))
                .and(predicate::str::contains("\tactive\t")),
        );

    let mut regenerate = command_for_database(&database);
    regenerate
        .args([
            "regenerate",
            "--profile-id",
            &retired_id,
            "--atomic-value",
            "1",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains(generated));
}
