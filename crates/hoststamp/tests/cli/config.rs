// SPDX-License-Identifier: FSL-1.1-ALv2

use assert_cmd::Command;
use predicates::prelude::*;
use std::fs;
#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

use super::helpers::{command_for_database, command_with_database, set_default_config};

#[test]
fn config_set_help_prints_profile_config_flags() {
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");

    cmd.args(["config", "set", "--help"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("--word1-lengths")
                .and(predicate::str::contains("--word1-categories"))
                .and(predicate::str::contains("--word1-enabled"))
                .and(predicate::str::contains("--word2-lengths"))
                .and(predicate::str::contains("--word2-categories"))
                .and(predicate::str::contains("--word2-enabled"))
                .and(predicate::str::contains("--suffix-enabled"))
                .and(predicate::str::contains("--suffix-min-length")),
        );
}

#[test]
fn config_init_writes_bootstrap_template() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let config_path = tempdir.path().join("hoststamp").join("config.toml");
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");

    cmd.arg("--config")
        .arg(&config_path)
        .args(["config", "init"])
        .assert()
        .success()
        .stdout(predicate::str::contains(format!(
            "created config file {}",
            config_path.display()
        )));

    let contents = fs::read_to_string(&config_path).expect("config");
    assert!(contents.contains("[server]"));
    assert!(contents.contains("[storage]"));
    assert!(contents.contains("[api.auth]"));
    assert!(contents.contains("openssl rand -base64 24"));
    assert!(contents.contains("chmod 600"));
    assert!(contents.contains("HOSTSTAMP_ADMIN_TOKEN"));
    assert!(contents.contains("HOSTSTAMP_TOKEN_HASH_KEY"));

    #[cfg(unix)]
    assert_eq!(
        fs::metadata(&config_path)
            .expect("config metadata")
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
}

#[test]
fn config_init_uses_env_config_path() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let config_path = tempdir.path().join("hoststamp").join("config.toml");
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");

    cmd.env("HOSTSTAMP_CONFIG", &config_path)
        .args(["config", "init"])
        .assert()
        .success()
        .stdout(predicate::str::contains(format!(
            "created config file {}",
            config_path.display()
        )));

    assert!(config_path.exists());
}

#[test]
fn config_init_refuses_to_overwrite_existing_file() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let config_path = tempdir.path().join("config.toml");
    fs::write(&config_path, "existing = true\n").expect("existing config");
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");

    cmd.arg("--config")
        .arg(&config_path)
        .args(["config", "init"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("refusing to overwrite"));

    assert_eq!(
        fs::read_to_string(&config_path).expect("config"),
        "existing = true\n"
    );
}

#[test]
fn config_set_errors_when_word_filter_has_no_matches() {
    let (mut cmd, _tempdir) = command_with_database();

    cmd.args(["config", "set", "--word1-lengths", "100"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("do not contain"));
}

#[test]
fn config_show_prints_bootstrap_profile_and_effective_generate_config() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let database = tempdir.path().join("hoststamp.db");
    set_default_config(&database, &["--word1-lengths", "4"]);

    let mut cmd = command_for_database(&database);
    cmd.args(["config", "show", "--count", "2"])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("[bootstrap]")
                .and(predicate::str::contains("[profile]"))
                .and(predicate::str::contains("[profile.config.word1]"))
                .and(predicate::str::contains("[effective.generate.word1]"))
                .and(predicate::str::contains("lengths = [4]"))
                .and(predicate::str::contains("[effective.generate.request]"))
                .and(predicate::str::contains("count = 2")),
        );
}

#[test]
fn config_set_rejects_empty_category_list() {
    let (mut cmd, _tempdir) = command_with_database();

    cmd.args(["config", "set", "--word1-categories", ","])
        .assert()
        .failure()
        .stderr(predicate::str::contains("category list must not be empty"));
}

#[test]
fn config_set_rejects_unknown_category() {
    let (mut cmd, _tempdir) = command_with_database();

    cmd.args(["config", "set", "--word1-categories", "missing"])
        .assert()
        .failure()
        .stderr(
            predicate::str::contains("unknown category")
                .and(predicate::str::contains("panicked").not()),
        );
}

#[test]
fn config_set_replacement_requires_confirmation() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let database = tempdir.path().join("hoststamp.db");
    let mut cancelled = command_for_database(&database);

    cancelled
        .args([
            "config",
            "set",
            "--profile",
            "team-a",
            "--word1-lengths",
            "4",
        ])
        .write_stdin("team-a\nno\n")
        .assert()
        .failure()
        .stderr(predicate::str::contains("profile replacement cancelled"));

    let mut confirmed = command_for_database(&database);
    confirmed
        .args([
            "config",
            "set",
            "--profile",
            "team-a",
            "--word1-lengths",
            "4",
        ])
        .write_stdin("team-a\nreplace\n")
        .assert()
        .success()
        .stderr(
            predicate::str::contains("reset the atomic counter")
                .and(predicate::str::contains("[profile.config.replacement]"))
                .and(predicate::str::contains("replacement_profile_id = \"new\""))
                .and(predicate::str::contains(
                    "replacement_last_atomic_value = 0",
                ))
                .and(predicate::str::contains(
                    "existing_profile_tokens = \"invalidated\"",
                ))
                .and(predicate::str::contains("[profile.config.diff]"))
                .and(predicate::str::contains("field\tcurrent\treplacement"))
                .and(predicate::str::contains("word1.lengths\t[5]\t[4]"))
                .and(predicate::str::contains("word1.pool_hash\t").not()),
        );

    let mut reused = command_for_database(&database);
    let assert = reused
        .args(["--profile", "team-a", "generate"])
        .assert()
        .success()
        .stderr(predicate::str::is_empty());
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let parts = output.trim().split('-').collect::<Vec<_>>();

    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0].chars().count(), 4);
    assert!(parts[2].len() >= 5);
}

#[test]
fn config_set_rejects_suffix_min_length_below_floor() {
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");

    cmd.args(["config", "set", "--suffix-min-length", "2"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "suffix minimum length must be between",
        ));
}

#[test]
fn config_set_rejects_all_positions_disabled() {
    let (mut cmd, _tempdir) = command_with_database();

    cmd.args([
        "config",
        "set",
        "--word1-enabled",
        "false",
        "--word2-enabled",
        "false",
        "--suffix-enabled",
        "false",
    ])
    .assert()
    .failure()
    .stderr(predicate::str::contains("at least one position"));
}
