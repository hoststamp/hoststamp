// SPDX-License-Identifier: FSL-1.1-ALv2

use assert_cmd::Command;
use hoststamp_core::{
    generator::{GenerateOptions, is_base36_suffix},
    profile::{ProfileConfig, ProfileSlug},
    storage::{ProfileStore, StorageUrl, config_hash},
};
use predicates::prelude::*;
use rusqlite::{Connection, params};

use super::helpers::{command_for_database, command_with_database, set_default_config};

#[test]
fn generate_prints_word_word_hash_by_default() {
    let (mut cmd, _tempdir) = command_with_database();
    let assert = cmd.arg("generate").assert().success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let hostname = output.trim();
    let parts = hostname.split('-').collect::<Vec<_>>();

    assert_eq!(parts.len(), 3);
    assert_ne!(parts[0], parts[1]);
    assert!(parts[..2].iter().all(|part| part.chars().count() == 5));
    assert!(parts[2].len() >= 5);
    assert!(is_base36_suffix(parts[2]));
}

#[test]
fn generate_is_the_default_command() {
    let (mut cmd, _tempdir) = command_with_database();
    let assert = cmd.assert().success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let hostname = output.trim();
    let parts = hostname.split('-').collect::<Vec<_>>();

    assert_eq!(parts.len(), 3);
    assert_ne!(parts[0], parts[1]);
    assert!(parts[..2].iter().all(|part| part.chars().count() == 5));
    assert!(parts[2].len() >= 5);
    assert!(is_base36_suffix(parts[2]));
}

#[test]
fn default_generate_accepts_top_level_flags() {
    let (mut cmd, _tempdir) = command_with_database();
    let assert = cmd.args(["--count", "2"]).assert().success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let hostnames = output.lines().collect::<Vec<_>>();

    assert_eq!(hostnames.len(), 2);
    assert!(hostnames.iter().all(|hostname| {
        let parts = hostname.split('-').collect::<Vec<_>>();
        parts.len() == 3 && parts[..2].iter().all(|part| part.chars().count() == 5)
    }));
}

#[test]
fn generate_supports_multiple_hostnames() {
    let (mut cmd, _tempdir) = command_with_database();
    let assert = cmd.args(["generate", "--count", "3"]).assert().success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let hostnames = output.lines().collect::<Vec<_>>();

    assert_eq!(hostnames.len(), 3);
    assert!(hostnames.iter().all(|hostname| {
        let parts = hostname.split('-').collect::<Vec<_>>();
        parts.len() == 3 && parts[0] != parts[1]
    }));
}

#[test]
fn random_prints_stateless_word_word_hash_by_default() {
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");
    let assert = cmd.arg("random").assert().success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let hostname = output.trim();
    let parts = hostname.split('-').collect::<Vec<_>>();

    assert_eq!(parts.len(), 3);
    assert_ne!(parts[0], parts[1]);
    assert!(parts[..2].iter().all(|part| part.chars().count() == 5));
    assert!(parts[2].len() >= 5);
    assert!(is_base36_suffix(parts[2]));
}

#[test]
fn random_accepts_ad_hoc_generation_options() {
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");
    let assert = cmd
        .args([
            "random",
            "--word1-lengths",
            "4",
            "--word2-lengths",
            "4",
            "--suffix-enabled",
            "false",
        ])
        .assert()
        .success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let parts = output.trim().split('-').collect::<Vec<_>>();

    assert_eq!(parts.len(), 2);
    assert!(parts.iter().all(|part| part.chars().count() == 4));
}

#[test]
fn random_json_omits_profile_metadata() {
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");
    let assert = cmd
        .args(["random", "--count", "2", "--json"])
        .assert()
        .success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let payload: serde_json::Value = serde_json::from_str(&output).expect("json");
    let hostnames = payload["hostnames"].as_array().expect("hostnames");

    assert_eq!(hostnames.len(), 2);
    assert!(hostnames[0].get("profile").is_none());
    assert!(hostnames[0].get("atomic_value").is_none());
    assert!(
        hostnames[0]["hostname"]
            .as_str()
            .expect("hostname")
            .contains('-')
    );
}

#[test]
fn generate_filters_words_by_single_length() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let database = tempdir.path().join("hoststamp.db");
    set_default_config(
        &database,
        &[
            "--word1-lengths",
            "4",
            "--word2-lengths",
            "4",
            "--suffix-enabled",
            "false",
        ],
    );

    let mut cmd = command_for_database(&database);
    let assert = cmd.arg("generate").assert().success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let parts = output.trim().split('-').collect::<Vec<_>>();

    assert_eq!(parts.len(), 2);
    assert!(parts.iter().all(|part| part.chars().count() == 4));
}

#[test]
fn generate_accepts_length_set() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let database = tempdir.path().join("hoststamp.db");
    set_default_config(
        &database,
        &[
            "--word1-lengths",
            "4,5,6",
            "--word2-lengths",
            "4,5,6",
            "--suffix-enabled",
            "false",
        ],
    );

    let mut cmd = command_for_database(&database);
    let assert = cmd.arg("generate").assert().success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let parts = output.trim().split('-').collect::<Vec<_>>();

    assert_eq!(parts.len(), 2);
    assert!(parts.iter().all(|part| {
        let n = part.chars().count();
        (4..=6).contains(&n)
    }));
}

#[test]
fn generate_accepts_any_length() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let database = tempdir.path().join("hoststamp.db");
    set_default_config(
        &database,
        &[
            "--word1-lengths",
            "any",
            "--word2-lengths",
            "any",
            "--suffix-enabled",
            "false",
        ],
    );

    let mut cmd = command_for_database(&database);
    let assert = cmd.arg("generate").assert().success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let parts = output.trim().split('-').collect::<Vec<_>>();

    assert_eq!(parts.len(), 2);
}

#[test]
fn generate_rejects_count_above_cap() {
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");

    cmd.args(["generate", "--count", "51"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("count must be between 1 and 50"));
}

#[test]
fn capacity_reports_word_and_suffix_space() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let database = tempdir.path().join("hoststamp.db");
    set_default_config(
        &database,
        &[
            "--word1-categories",
            "diceware",
            "--word2-categories",
            "diceware",
            "--word1-lengths",
            "5",
            "--word2-lengths",
            "5",
            "--suffix-min-length",
            "5",
        ],
    );

    let mut cmd = command_for_database(&database);
    cmd.arg("--capacity").assert().success().stdout(
        predicate::str::contains("word1_words\t")
            .and(predicate::str::contains("word2_words\t"))
            .and(predicate::str::contains("overlapping_words\t"))
            .and(predicate::str::contains("unique_word_combinations\t"))
            .and(predicate::str::contains(
                "fixed_suffix_variants\t60,466,176",
            ))
            .and(predicate::str::contains("suffix_bits\t25"))
            .and(predicate::str::contains(
                "random_fallback_max_value\t30,233,088",
            ))
            .and(predicate::str::contains(
                "atomic_storage_max_value\t9,223,372,036,854,775,807",
            ))
            .and(predicate::str::contains("total_variants\t")),
    );
}

#[test]
fn capacity_reports_suffix_number_bounds() {
    let (mut cmd, _tempdir) = command_with_database();

    cmd.arg("--capacity").assert().success().stdout(
        predicate::str::contains("fixed_suffix_variants\t60,466,176")
            .and(predicate::str::contains("suffix_bits\t25"))
            .and(predicate::str::contains("random_fallback_min_value\t1"))
            .and(predicate::str::contains(
                "random_fallback_max_value\t30,233,088",
            ))
            .and(predicate::str::contains("atomic_min_value\t1"))
            .and(predicate::str::contains(
                "atomic_storage_max_value\t9,223,372,036,854,775,807",
            )),
    );
}

#[test]
fn capacity_json_reports_structured_capacity() {
    let (mut cmd, _tempdir) = command_with_database();

    let assert = cmd.args(["--capacity", "--json"]).assert().success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let payload: serde_json::Value = serde_json::from_str(&output).expect("json");

    assert_eq!(payload["suffix_enabled"], true);
    assert_eq!(payload["suffix_min_length"], 5);
    assert_eq!(payload["suffix_variants"], "60466176");
    assert_eq!(payload["suffix_bits"], 25);
    assert_eq!(payload["random_fallback_max_value"], 30233088);
    assert_eq!(
        payload["atomic_storage_max_value"],
        9_223_372_036_854_775_807i64
    );
}

#[test]
fn capacity_reports_disabled_suffix_bounds() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let database = tempdir.path().join("hoststamp.db");
    set_default_config(&database, &["--suffix-enabled", "false"]);

    let mut cmd = command_for_database(&database);
    cmd.arg("--capacity").assert().success().stdout(
        predicate::str::contains("fixed_suffix_variants\tdisabled")
            .and(predicate::str::contains("suffix_bits\t0"))
            .and(predicate::str::contains(
                "random_fallback_min_value\tdisabled",
            ))
            .and(predicate::str::contains(
                "random_fallback_max_value\tdisabled",
            ))
            .and(predicate::str::contains("atomic_min_value\tdisabled"))
            .and(predicate::str::contains(
                "atomic_storage_max_value\tdisabled",
            )),
    );
}

#[test]
fn generate_uses_profile_backed_suffix_by_default() {
    let (mut cmd, _tempdir) = command_with_database();

    let assert = cmd.args(["generate", "--count", "2"]).assert().success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let hostnames = output.lines().collect::<Vec<_>>();

    assert_eq!(hostnames.len(), 2);
    assert!(hostnames.iter().all(|hostname| {
        let parts = hostname.split('-').collect::<Vec<_>>();
        parts.len() == 3 && parts[2].len() >= 5 && is_base36_suffix(parts[2])
    }));
}

#[test]
fn generate_json_prints_atomic_metadata() {
    let (mut cmd, _tempdir) = command_with_database();

    let assert = cmd
        .args(["generate", "--count", "2", "--json"])
        .assert()
        .success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let payload: serde_json::Value = serde_json::from_str(&output).expect("json");
    let hostnames = payload["hostnames"].as_array().expect("hostnames");

    assert_eq!(hostnames.len(), 2);
    assert_eq!(hostnames[0]["profile"], "_");
    assert_eq!(hostnames[0]["atomic_value"], 1);
    assert_eq!(hostnames[1]["profile"], "_");
    assert_eq!(hostnames[1]["atomic_value"], 2);
    assert!(
        hostnames[0]["hostname"]
            .as_str()
            .expect("hostname")
            .contains('-')
    );
}

#[test]
fn regenerate_recreates_profile_hostname_without_incrementing_counter() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let database = tempdir.path().join("hoststamp.db");
    let mut generate = command_for_database(&database);

    let assert = generate
        .args(["generate", "--count", "2"])
        .assert()
        .success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let generated = output.lines().collect::<Vec<_>>();
    assert_eq!(generated.len(), 2);

    let mut regenerate_first = command_for_database(&database);
    regenerate_first
        .args(["regenerate", "--atomic-value", "1"])
        .assert()
        .success()
        .stdout(predicate::str::contains(generated[0]));

    let mut regenerate_second = command_for_database(&database);
    regenerate_second
        .args(["regenerate", "--atomic-value", "2"])
        .assert()
        .success()
        .stdout(predicate::str::contains(generated[1]));

    let mut show = command_for_database(&database);
    show.args(["config", "show"])
        .assert()
        .success()
        .stdout(predicate::str::contains("last_atomic_value = 2"));
}

#[test]
fn regenerate_supports_count() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let database = tempdir.path().join("hoststamp.db");
    let mut generate = command_for_database(&database);

    let assert = generate
        .args(["generate", "--count", "3"])
        .assert()
        .success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let generated = output.lines().collect::<Vec<_>>();
    assert_eq!(generated.len(), 3);

    let mut regenerate = command_for_database(&database);
    let assert = regenerate
        .args([
            "regenerate",
            "--atomic-value",
            "2",
            "--count",
            "2",
            "--json",
        ])
        .assert()
        .success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let payload: serde_json::Value = serde_json::from_str(&output).expect("json");
    let hostnames = payload["hostnames"].as_array().expect("hostnames");

    assert_eq!(hostnames.len(), 2);
    assert_eq!(hostnames[0]["hostname"], generated[1]);
    assert_eq!(hostnames[0]["atomic_value"], 2);
    assert_eq!(hostnames[1]["hostname"], generated[2]);
    assert_eq!(hostnames[1]["atomic_value"], 3);
}

#[test]
fn regenerate_json_prints_atomic_metadata() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let database = tempdir.path().join("hoststamp.db");
    let mut generate = command_for_database(&database);

    let assert = generate.arg("generate").assert().success();
    let generated = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let generated = generated.trim();

    let mut regenerate = command_for_database(&database);
    let assert = regenerate
        .args(["regenerate", "--atomic-value", "1", "--json"])
        .assert()
        .success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let payload: serde_json::Value = serde_json::from_str(&output).expect("json");
    let hostnames = payload["hostnames"].as_array().expect("hostnames");

    assert_eq!(hostnames.len(), 1);
    assert_eq!(hostnames[0]["hostname"], generated);
    assert_eq!(hostnames[0]["profile"], "_");
    assert_eq!(hostnames[0]["atomic_value"], 1);
}

#[test]
fn regenerate_rejects_invalid_atomic_value() {
    let (mut cmd, _tempdir) = command_with_database();

    cmd.args(["regenerate", "--atomic-value", "0"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("atomic value must be at least 1"));
}

#[test]
fn regenerate_rejects_values_that_have_not_been_issued() {
    let (mut generate, tempdir) = command_with_database();
    generate.arg("generate").assert().success();

    let database = tempdir.path().join("hoststamp.db");
    let mut regenerate = command_for_database(&database);
    regenerate
        .args(["regenerate", "--atomic-value", "1", "--count", "2"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("never generated"));
}

#[test]
fn regenerate_rejects_generation_options() {
    let (mut cmd, _tempdir) = command_with_database();

    cmd.args(["regenerate", "--atomic-value", "1", "--capacity"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "regenerate only supports --profile, --profile-id, --atomic-value, --count, and --json",
        ));
}

#[test]
fn regenerate_requires_profile_backed_suffixes() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let database = tempdir.path().join("hoststamp.db");
    let mut store = ProfileStore::open(&StorageUrl::Sqlite(database.clone())).expect("store");
    let config = ProfileConfig::from(&GenerateOptions {
        suffix_enabled: false,
        ..GenerateOptions::default()
    });
    store
        .load_or_seed_profile(&ProfileSlug::default_profile(), &config)
        .expect("profile");

    let mut cmd = command_for_database(&database);
    cmd.args(["regenerate", "--atomic-value", "1"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "atomic values are only tracked when suffixes are enabled",
        ));
}

#[test]
fn generate_rejects_stale_dictionary_pool_hash() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let database = tempdir.path().join("hoststamp.db");
    let slug = ProfileSlug::default_profile();
    let stale_config = ProfileConfig {
        word1: hoststamp_core::profile::WordProfileConfig {
            pool_hash: Some("old".to_owned()),
            ..ProfileConfig::default().word1
        },
        ..ProfileConfig::default()
    };
    let mut store = ProfileStore::open(&StorageUrl::Sqlite(database.clone())).expect("store");
    store
        .load_or_seed_profile(&slug, &stale_config)
        .expect("profile");
    drop(store);

    let stale_json = serde_json::to_string(&stale_config).expect("json");
    let stale_hash = config_hash(&stale_config).expect("hash");
    Connection::open(&database)
        .expect("connection")
        .execute(
            "UPDATE hoststamp_profiles
             SET config_json = ?1, config_hash = ?2
             WHERE slug = ?3 AND replaced_at_ms IS NULL",
            params![stale_json, stale_hash.as_slice(), slug.as_str()],
        )
        .expect("stale profile");

    let mut cmd = command_for_database(&database);
    cmd.arg("generate")
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "profile-backed generation cannot run safely across generation contract changes",
        ));
}

#[test]
fn generate_can_disable_word2() {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let database = tempdir.path().join("hoststamp.db");
    set_default_config(
        &database,
        &["--word2-enabled", "false", "--suffix-enabled", "false"],
    );

    let mut cmd = command_for_database(&database);
    let assert = cmd.arg("generate").assert().success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let parts = output.trim().split('-').collect::<Vec<_>>();

    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].chars().count(), 5);
}
