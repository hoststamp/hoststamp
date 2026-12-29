// SPDX-License-Identifier: FSL-1.1-ALv2

use assert_cmd::Command;
use predicates::prelude::*;

#[test]
fn health_prints_status_payload() {
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");

    cmd.arg("health").assert().success().stdout(
        predicate::str::contains(r#""status":"ok""#)
            .and(predicate::str::contains(r#""service":"hoststamp""#)),
    );
}

#[test]
fn version_prints_cli_name_and_version() {
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");

    cmd.arg("--version")
        .assert()
        .success()
        .stdout(predicate::str::contains(format!(
            "hoststamp {}",
            env!("CARGO_PKG_VERSION")
        )));
}

#[test]
fn help_prints_generation_flags() {
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");

    cmd.arg("--help").assert().success().stdout(
        predicate::str::contains("--capacity")
            .and(predicate::str::contains("--json"))
            .and(predicate::str::contains("--profile"))
            .and(predicate::str::contains("--database-url"))
            .and(predicate::str::contains("random"))
            .and(predicate::str::contains("regenerate"))
            .and(predicate::str::contains("lookup"))
            .and(predicate::str::contains("fleet"))
            .and(predicate::str::contains("profile"))
            .and(predicate::str::contains("config"))
            .and(predicate::str::contains("completions"))
            .and(predicate::str::contains("openapi"))
            .and(predicate::str::contains("man")),
    );
}

#[test]
fn openapi_prints_api_contract() {
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");
    let assert = cmd.arg("openapi").assert().success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let payload: serde_json::Value = serde_json::from_str(&output).expect("json");

    assert_eq!(payload["openapi"], "3.1.0");
    assert_eq!(payload["info"]["title"], "Hoststamp API");
    assert!(payload["paths"].get("/api/openapi.json").is_some());
    assert!(payload["paths"].get("/api/generate").is_some());
    assert_eq!(
        payload["components"]["schemas"]["GenerateResponse"]["properties"]["hostnames"]["items"]["$ref"],
        "#/components/schemas/GeneratedHostname"
    );
}

#[test]
fn openapi_prints_yaml_contract() {
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");
    let assert = cmd.args(["openapi", "--format", "yaml"]).assert().success();
    let output = String::from_utf8(assert.get_output().stdout.clone()).expect("utf8");
    let payload: serde_json::Value = serde_yaml_ng::from_str(&output).expect("yaml");

    assert_eq!(payload["openapi"], "3.1.0");
    assert!(payload["paths"].get("/api/openapi.yaml").is_some());
    assert!(payload["paths"].get("/api/openapi.yml").is_some());
}

#[test]
fn completions_print_supported_shell_scripts() {
    for (shell, expected) in [
        ("bash", "_hoststamp()"),
        ("zsh", "#compdef hoststamp"),
        ("fish", "complete -c hoststamp"),
    ] {
        let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");
        cmd.args(["completions", shell]).assert().success().stdout(
            predicate::str::contains(expected)
                .and(predicate::str::contains("profile"))
                .and(predicate::str::contains("serve")),
        );
    }
}

#[test]
fn completions_reject_unsupported_shells() {
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");

    cmd.args(["completions", "powershell"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("invalid value"));
}

#[test]
fn man_prints_generated_roff_page() {
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");

    cmd.arg("man").assert().success().stdout(
        predicate::str::contains(".TH hoststamp 1")
            .and(predicate::str::contains(".SH SUBCOMMANDS"))
            .and(predicate::str::contains("hoststamp\\-completions(1)"))
            .and(predicate::str::contains("hoststamp\\-man(1)")),
    );
}

#[test]
fn credits_print_license_and_source_attribution() {
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");

    cmd.arg("--credits").assert().success().stdout(
        predicate::str::contains("FSL-1.1-ALv2")
            .and(predicate::str::contains("EFF large Diceware wordlist"))
            .and(predicate::str::contains("golang-petname"))
            .and(predicate::str::contains("Sqids default blocklist"))
            .and(predicate::str::contains("CC-BY-3.0-US"))
            .and(predicate::str::contains("SHA-256:")),
    );
}

#[test]
fn hidden_notices_command_prints_generated_notices() {
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");

    cmd.arg("notices").assert().success().stdout(
        predicate::str::starts_with("# Third-Party Notices")
            .and(predicate::str::contains("EFF large Diceware wordlist")),
    );
}

#[test]
fn hidden_category_table_command_prints_markdown_table() {
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");

    cmd.arg("category-table").assert().success().stdout(
        predicate::str::starts_with("| Category | Available entries | Word lengths |")
            .and(predicate::str::contains("| `diceware` |")),
    );
}

#[test]
fn list_categories_prints_category_counts() {
    let mut cmd = Command::cargo_bin("hoststamp").expect("binary exists");

    cmd.arg("--list-categories").assert().success().stdout(
        predicate::str::contains("adjective\t")
            .and(predicate::str::contains("animal\t"))
            .and(predicate::str::contains("diceware\t")),
    );
}
