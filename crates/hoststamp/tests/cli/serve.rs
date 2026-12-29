// SPDX-License-Identifier: FSL-1.1-ALv2

use assert_cmd::Command;
use predicates::prelude::*;

#[test]
fn serve_help_prints_mode_option() {
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");

    cmd.args(["serve", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("--mode"));
}
