// SPDX-License-Identifier: FSL-1.1-ALv2

use assert_cmd::Command;
use std::{
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::TempDir;

pub(super) fn command_with_database() -> (Command, TempDir) {
    let tempdir = tempfile::tempdir().expect("tempdir");
    let database = tempdir.path().join("hoststamp.db");
    let cmd = command_for_database(&database);
    (cmd, tempdir)
}

pub(super) fn command_for_database(database: &Path) -> Command {
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");
    cmd.env(
        "HOSTSTAMP_DATABASE_URL",
        format!("sqlite://{}", database.display()),
    );
    cmd
}

pub(super) fn future_timestamp_ms() -> i64 {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("time")
        .as_millis();
    i64::try_from(millis).expect("timestamp") + 60_000
}

pub(super) fn set_default_config(database: &Path, args: &[&str]) {
    let mut cmd = command_for_database(database);
    cmd.arg("config")
        .arg("set")
        .args(args)
        .write_stdin("_\nreplace\n")
        .assert()
        .success();
}
