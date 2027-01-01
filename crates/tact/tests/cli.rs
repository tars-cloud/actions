use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use serde_json::{Value, json};
use tempfile::TempDir;

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

fn fixture(case: Value) -> TempDir {
    let scratch = repository().join(".tars/scratch/tact-cli");
    fs::create_dir_all(&scratch).unwrap();
    let root = tempfile::tempdir_in(scratch).unwrap();
    fs::create_dir_all(root.path().join("composite/sample")).unwrap();
    fs::write(
        root.path().join("composite/sample/action.yaml"),
        "---\nname: sample\n",
    )
    .unwrap();
    write_manifest(root.path(), json!({"version": 1, "tests": [case]}));
    root
}

fn write_manifest(root: &Path, manifest: Value) {
    fs::write(
        root.join("composite/sample/test.yaml"),
        format!(
            "---\n{}\n",
            serde_json::to_string_pretty(&manifest).unwrap()
        ),
    )
    .unwrap();
}

fn case() -> Value {
    json!({
        "id": "example", "description": "Example scenario",
        "command": ["bash", "-c", "exit 0"],
        "expect": {"exit": 0, "calls": []}
    })
}

fn cli(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tact"))
        .arg("--root")
        .arg(root)
        .args(args)
        .output()
        .unwrap()
}

fn success(output: &Output) -> String {
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn failure(output: &Output, expected: &str) {
    assert!(!output.status.success(), "unexpected success: {output:?}");
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(expected),
        "stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn help_and_argument_errors() {
    let root = fixture(case());
    assert!(success(&cli(root.path(), &["--help"])).contains("Test actions"));
    assert_eq!(cli(root.path(), &["unknown"]).status.code(), Some(2));
}

#[test]
fn mirror_validation_is_offline_and_execution_requires_devenv_and_oras() {
    let root = fixture(case());
    fs::write(
        root.path().join("tact.yaml"),
        r#"---
version: 1
mirrors:
  retention-days: 3
  packages:
    - name: example
      kind: oci
      destination: ghcr.io/example/actions/database
      tags:
        - daily
      sources:
        - ghcr.io/upstream/database:2
"#,
    )
    .unwrap();
    let command = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tact"));
        command
            .arg("--root")
            .arg(root.path())
            .arg("mirror")
            .env("PATH", "");
        command
    };
    assert!(
        success(
            &command()
                .arg("--check")
                .env_remove("DEVENV_ROOT")
                .output()
                .unwrap()
        )
        .contains("Validated 1 mirror")
    );
    failure(
        &command().env_remove("DEVENV_ROOT").output().unwrap(),
        "inside the repository devenv shell",
    );
    failure(
        &command()
            .env("DEVENV_ROOT", root.path())
            .env("GITHUB_REPOSITORY", "example/actions")
            .output()
            .unwrap(),
        "oras is required",
    );
    failure(
        &command()
            .env("DEVENV_ROOT", root.path())
            .env("GITHUB_REPOSITORY", "another/repository")
            .output()
            .unwrap(),
        "destinations must belong to",
    );
    assert!(!root.path().join(".tars/scratch/mirror").exists());
}

#[test]
fn public_crap_fixture_emits_a_standalone_checkout_and_its_commit() {
    let source = repository();
    let repository = fixture(case());
    let root = repository.path();
    for name in [
        "Cargo.toml",
        "Cargo.lock",
        "tests/fixtures/cargo-crap/Cargo.toml",
        "tests/fixtures/cargo-crap/src/lib.rs",
        "tests/fixtures/cargo-crap/devenv.nix",
        "tests/fixtures/cargo-crap/devenv.yaml",
        "tests/fixtures/cargo-crap/devenv.lock",
        "tests/fixtures/cargo-crap/flake.nix",
        "tests/fixtures/cargo-crap/flake.lock",
    ] {
        let target = root.join(name);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::copy(source.join(name), target).unwrap();
    }
    for args in [vec!["init"], vec!["add", "tests/fixtures/cargo-crap"]] {
        success(
            &Command::new("git")
                .args(args)
                .current_dir(root)
                .output()
                .unwrap(),
        );
    }
    let output_file = tempfile::NamedTempFile::new().unwrap();
    success(
        &Command::new(env!("CARGO_BIN_EXE_tact"))
            .arg("--root")
            .arg(root)
            .args(["integration", "cargo-crap-fixture"])
            .env("GITHUB_OUTPUT", output_file.path())
            .output()
            .unwrap(),
    );
    let outputs = fs::read_to_string(output_file.path()).unwrap();
    let value = |name: &str| {
        outputs
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .unwrap()
    };
    let project = PathBuf::from(value("directory="));
    let fixture = project.parent().unwrap();
    assert!(fixture.starts_with(root.join(".tars/scratch")));
    let revision = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(&project)
        .output()
        .unwrap();
    assert_eq!(success(&revision).trim(), value("commit="));
    let manifest = fs::read_to_string(project.join("Cargo.toml")).unwrap();
    assert!(manifest.contains("[workspace.dependencies]"));
    assert!(project.join("Cargo.lock").is_file());
    assert!(project.join("devenv.nix").is_file());
    assert!(project.join("flake.nix").is_file());
    assert!(
        !project
            .strip_prefix(root)
            .unwrap()
            .components()
            .any(|part| part.as_os_str() == "tests")
    );
    fs::remove_dir_all(fixture).unwrap();
}

#[test]
fn validation_and_listing_do_not_execute() {
    let mut case = case();
    case["command"] = json!(["bash", "-c", "exit 42"]);
    let root = fixture(case);
    assert!(success(&cli(root.path(), &["validate"])).contains("1 manifest"));
    assert!(
        success(&cli(root.path(), &["list"]))
            .contains("composite/sample/example: Example scenario")
    );
}

#[test]
fn action_selection_includes_owned_helpers_and_deletion_removes_them() {
    let root = fixture(case());
    for name in ["composite/sample/scripts/private", "composite/other"] {
        let directory = root.path().join(name);
        fs::create_dir_all(&directory).unwrap();
        fs::write(directory.join("action.yaml"), "---\nname: fixture\n").unwrap();
        fs::write(
            directory.join("test.yaml"),
            serde_json::to_string(&json!({"version": 1, "tests": [case()]})).unwrap(),
        )
        .unwrap();
    }
    // Repository fixtures outside the public collection are not action suites.
    let unrelated = root.path().join("tests/fixtures/action");
    fs::create_dir_all(&unrelated).unwrap();
    fs::write(unrelated.join("action.yaml"), "---\nname: fixture\n").unwrap();
    assert!(success(&cli(root.path(), &["validate"])).contains("3 manifest"));
    assert!(
        success(&cli(root.path(), &["run", "composite/sample"])).contains("2 passed; 0 failed")
    );
    assert!(
        success(&cli(
            root.path(),
            &["run", "composite/sample/scripts/private"]
        ))
        .contains("1 passed; 0 failed")
    );
    fs::remove_dir_all(root.path().join("composite/sample")).unwrap();
    let listed = success(&cli(root.path(), &["list"]));
    assert!(listed.contains("composite/other/example"));
    assert!(!listed.contains("composite/sample"));
    assert!(success(&cli(root.path(), &["validate"])).contains("1 manifest"));
}

#[test]
fn private_helpers_require_manifests_and_do_not_follow_symlinks() {
    let root = fixture(case());
    let scripts = root.path().join("composite/sample/scripts");
    fs::create_dir_all(scripts.join("private")).unwrap();
    fs::write(scripts.join("private/action.yaml"), "---\nname: private\n").unwrap();
    failure(
        &cli(root.path(), &["validate", "composite/sample"]),
        "composite/sample/scripts/private has no test.yaml",
    );
    fs::remove_dir_all(scripts.join("private")).unwrap();
    std::os::unix::fs::symlink(root.path().join("composite/sample"), scripts.join("loop")).unwrap();
    assert!(success(&cli(root.path(), &["validate"])).contains("1 manifest"));
}

#[test]
fn setup_nix_runs_real_script() {
    let output = cli(&repository(), &["run", "composite/setup-nix"]);
    assert!(success(&output).contains("6 passed; 0 failed"));
    assert!(
        success(&cli(
            &repository(),
            &[
                "run",
                "composite/setup-nix",
                "--case",
                "preserve-broken-nix-failure"
            ]
        ))
        .contains("1 passed; 0 failed")
    );
}

#[test]
fn empty_discovery_and_unknown_selections_fail() {
    let root = fixture(case());
    failure(
        &cli(
            root.path(),
            &["run", "composite/sample", "--case", "missing"],
        ),
        "zero tests",
    );
    failure(&cli(root.path(), &["run", "missing"]), "no test.yaml");
    fs::remove_file(root.path().join("composite/sample/test.yaml")).unwrap();
    failure(&cli(root.path(), &["run"]), "has no test.yaml");
    fs::remove_file(root.path().join("composite/sample/action.yaml")).unwrap();
    failure(&cli(root.path(), &["run"]), "no action test.yaml");
}

#[test]
fn schema_rejects_unknown_fields_types_versions_and_empty_cases() {
    let root = fixture(case());
    for invalid in [
        json!({"version": 2, "tests": [case()]}),
        json!({"version": 1, "tests": []}),
        json!({"version": 1, "tests": [case()], "typo": true}),
        json!({"version": 1, "tests": [{"id":"bad"}]}),
    ] {
        write_manifest(root.path(), invalid);
        failure(&cli(root.path(), &["validate"]), "test.yaml");
    }
    let mut invalid = case();
    invalid["expect"]["exit"] = json!("0");
    write_manifest(root.path(), json!({"version":1,"tests":[invalid]}));
    failure(&cli(root.path(), &["validate"]), "/tests/0/expect/exit");
}

#[test]
fn duplicate_ids_and_reserved_environment_fail() {
    let root = fixture(case());
    write_manifest(root.path(), json!({"version":1,"tests":[case(), case()]}));
    failure(&cli(root.path(), &["validate"]), "duplicate case id");
    let mut invalid = case();
    invalid["env"] = json!({"PATH":"/bin"});
    write_manifest(root.path(), json!({"version":1,"tests":[invalid]}));
    failure(
        &cli(root.path(), &["validate"]),
        "reserved environment variable",
    );
}

#[test]
fn traversal_is_rejected() {
    let mut invalid = case();
    invalid["files"] = json!({"../escape":"bad"});
    let root = fixture(invalid);
    failure(&cli(root.path(), &["validate"]), "without traversal");
}

#[test]
fn assertion_failure_reports_case_and_expected_actual() {
    let mut wrong = case();
    wrong["expect"]["stdout"] = json!("missing");
    let root = fixture(wrong);
    failure(&cli(root.path(), &["run"]), "FAIL composite/sample/example");
    failure(
        &cli(root.path(), &["run"]),
        "expected \"missing\", actual \"\"",
    );
}

#[test]
fn mocks_preserve_arguments_outputs_and_failure_codes() {
    let mut mock = case();
    mock["command"] = json!(["bash", "-c", "nix 'a b' '$(touch injected)'"]);
    mock["commands"] = json!({"nix":[{"args":["a b","$(touch injected)"],"stdout":"out","stderr":"err","exit":42}]});
    mock["expect"] = json!({"exit":42,"stdout":"out","stderr":"err","calls":[{"command":"nix","args":["a b","$(touch injected)"]}],"files":{"injected":null}});
    let root = fixture(mock);
    success(&cli(root.path(), &["run"]));
}

#[test]
fn unexpected_mock_calls_fail_even_when_script_swallows_exit() {
    let mut mock = case();
    mock["command"] = json!(["bash", "-c", "nix unexpected || true"]);
    mock["commands"] = json!({"nix":[{"args":["--version"],"exit":0}]});
    mock["expect"]["calls"] = json!([{"command":"nix","args":["unexpected"]}]);
    let root = fixture(mock);
    failure(&cli(root.path(), &["run"]), "unexpected mock call");
}

#[test]
fn wrong_call_order_and_extra_calls_fail() {
    let mut mock = case();
    mock["command"] = json!(["bash", "-c", "nix --version; nix --version"]);
    mock["commands"] = json!({"nix":[{"args":["--version"],"exit":0}]});
    mock["expect"]["calls"] = json!([{"command":"nix","args":["--version"]}]);
    let root = fixture(mock);
    failure(&cli(root.path(), &["run"]), "calls: expected");
}

#[test]
fn github_files_and_fixture_changes_are_checked() {
    let mut outputs = case();
    outputs["files"] = json!({"input":"before"});
    outputs["command"] = json!([
        "bash",
        "-c",
        "printf 'value<<END\nline1\nline2\nEND\n' >>\"$GITHUB_OUTPUT\"; printf 'KEY=value\n' >>\"$GITHUB_ENV\"; printf '/fixture/bin\n' >>\"$GITHUB_PATH\"; printf after >input"
    ]);
    outputs["expect"] = json!({"exit":0,"calls":[],"github-output":{"value":"line1\nline2"},"github-env":{"KEY":"value"},"github-path":["/fixture/bin"],"files":{"input":"after","absent":null}});
    let root = fixture(outputs);
    success(&cli(root.path(), &["run"]));
    assert!(!root.path().join("input").exists());
}

#[test]
fn child_environment_does_not_inherit_ambient_values() {
    let mut clean = case();
    clean["command"] = json!([
        "bash",
        "-c",
        "printf '%s' \"${TACT_AMBIENT-unset}\"; if command -v nix; then exit 1; fi"
    ]);
    clean["expect"]["stdout"] = json!("unset");
    let root = fixture(clean);
    let output = Command::new(env!("CARGO_BIN_EXE_tact"))
        .env("TACT_AMBIENT", "must-not-leak")
        .arg("--root")
        .arg(root.path())
        .arg("run")
        .output()
        .unwrap();
    success(&output);
}

#[test]
fn subprocess_coverage_keeps_the_collector_and_case_overrides() {
    let mut scenario = case();
    scenario["command"] = json!(["bash", "-c", "printf '%s' \"$LLVM_PROFILE_FILE\""]);
    let root = fixture(scenario.clone());
    let collector = root.path().join("coverage-%p.profraw");
    scenario["expect"]["stdout"] = json!(collector);
    write_manifest(root.path(), json!({"version":1,"tests":[scenario.clone()]}));
    let invoke = || {
        Command::new(env!("CARGO_BIN_EXE_tact"))
            .env("LLVM_PROFILE_FILE", &collector)
            .arg("--root")
            .arg(root.path())
            .arg("run")
            .output()
            .unwrap()
    };
    success(&invoke());
    scenario["env"]["LLVM_PROFILE_FILE"] = json!("explicit-case-collector");
    scenario["expect"]["stdout"] = json!("explicit-case-collector");
    write_manifest(root.path(), json!({"version":1,"tests":[scenario]}));
    success(&invoke());
}

#[test]
fn ci_prepares_consumer_action_at_the_requested_revision() {
    let root = fixture(case());
    let revision = "a".repeat(40);
    let invoke = |revision: &str| {
        Command::new(env!("CARGO_BIN_EXE_tact"))
            .args([
                "--root",
                root.path().to_str().unwrap(),
                "ci",
                "prepare-consumer",
            ])
            .env("GITHUB_WORKSPACE", root.path())
            .env("GITHUB_REPOSITORY", "example/actions")
            .env("GITHUB_SHA", revision)
            .output()
            .unwrap()
    };
    success(&invoke(&revision));
    let path = root
        .path()
        .join(".tars/scratch/consumer-action/action.yaml");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("---\n"));
    let action: Value = serde_norway::from_str(&text).unwrap();
    for step in action["runs"]["steps"].as_array().unwrap() {
        let reference = step["uses"].as_str().unwrap();
        assert!(reference.starts_with("example/actions/composite/"));
        assert!(reference.ends_with(&format!("@{revision}")));
    }
    assert!(!invoke("trunk").status.success());
    assert_eq!(std::fs::read_to_string(path).unwrap(), text);
}

#[test]
fn timeout_fails_and_removes_fixture() {
    let mut hanging = case();
    hanging["timeout-seconds"] = json!(1);
    hanging["command"] = json!(["bash", "-c", "bash -c 'while :; do :; done' & wait"]);
    let root = fixture(hanging);
    failure(&cli(root.path(), &["run"]), "timed out after 1 seconds");
    assert_eq!(
        fs::read_dir(root.path().join(".tars/scratch/tact"))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn every_action_has_a_valid_passing_manifest() {
    success(&cli(&repository(), &["validate"]));
    assert!(success(&cli(&repository(), &["run"])).contains("0 failed"));
    success(&cli(&repository(), &["check", "metadata"]));
    success(&cli(&repository(), &["check", "workflows"]));
}

#[test]
fn release_dependency_guards_do_not_require_host_project_tools() {
    let scratch = repository().join(".tars/scratch/tact-cli");
    fs::create_dir_all(&scratch).unwrap();
    let tools = tempfile::tempdir_in(scratch).unwrap();
    for name in ["bash", "dirname"] {
        let executable = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|directory| directory.join(name))
            .find(|path| path.is_file())
            .unwrap();
        std::os::unix::fs::symlink(executable, tools.path().join(name)).unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_tact"))
        .arg("--root")
        .arg(repository())
        .args(["run", "composite/release-rust"])
        .env("PATH", tools.path())
        .output()
        .unwrap();
    assert!(success(&output).contains("PASS composite/release-rust/reject-ambient-tools"));
}

#[test]
fn report_smoke_fixture_captures_failure_without_failing_the_step() {
    let root = repository();
    let workflow: Value = serde_norway::from_str(
        &fs::read_to_string(root.join(".github/workflows/repository-ci.yaml")).unwrap(),
    )
    .unwrap();
    let scratch = root.join(".tars/scratch");
    fs::create_dir_all(&scratch).unwrap();
    let directory = tempfile::tempdir_in(scratch).unwrap();
    let job = "direct";
    let steps = workflow["jobs"][job]["steps"].as_array().unwrap();
    let fixture = steps
        .iter()
        .find(|step| step["id"] == "create_report_fixture")
        .unwrap();
    let output = directory.path().join(job);
    let result = Command::new("bash")
        .args(["-euo", "pipefail", "-c", fixture["run"].as_str().unwrap()])
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap())
        .env("GITHUB_OUTPUT", &output)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{job} emitted an expected failure as a step failure"
    );
    assert_eq!(fs::read_to_string(output).unwrap(), "result=failure\n");
    assert!(result.stdout.is_empty() && result.stderr.is_empty());
}

#[test]
fn fixture_paths_and_forwarded_calls_preserve_context() {
    let mut scenario = case();
    scenario["command"] = json!(["bash", "-c", "cd nested; devenv bash -c 'tool --version'"]);
    scenario["files"] = json!({"nested/marker":"fixture"});
    scenario["env"] = json!({"PROFILE":"custom"});
    scenario["commands"] = json!({
        "devenv":[{"args":["bash","-c","tool --version"],"exit":0,"forward":0,"prepend-path":["${workspace}/package/bin"]}],
        "tool":[{"args":["--version"],"exit":0,"stdout":"declared\n"}]
    });
    scenario["command-paths"] = json!({"tool":["${workspace}/package/bin/tool"]});
    scenario["expect"] = json!({"exit":0,"stdout":"declared\n","calls":[
        {"command":"devenv","args":["bash","-c","tool --version"],"cwd":"${workspace}/nested","env":{"PROFILE":"custom"}},
        {"command":"tool","args":["--version"]}
    ]});
    let root = fixture(scenario);
    success(&cli(root.path(), &["run"]));
}

#[test]
fn ci_cache_evidence_survives_seed_and_rejects_wrong_run() {
    let root = fixture(case());
    let vars = [
        "CARGO_HOME",
        "CARGO_TARGET_DIR",
        "UV_CACHE_DIR",
        "PIP_CACHE_DIR",
        "BUN_INSTALL_CACHE_DIR",
        "TRIVY_CACHE_DIR",
    ];
    let invoke = |task: &str, id: &str| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tact"));
        command
            .arg("--root")
            .arg(root.path())
            .args(["ci", task])
            .env("GITHUB_RUN_ID", id);
        for name in vars {
            command.env(name, root.path().join(name));
        }
        command.output().unwrap()
    };
    success(&invoke("seed-cache", "fixture-run"));
    success(&invoke("verify-cache", "fixture-run"));
    failure(
        &invoke("verify-cache", "different-run"),
        "cache evidence mismatch",
    );
}

#[test]
fn ci_cache_hits_require_the_requested_backend_and_every_archive() {
    let root = fixture(case());
    let invoke = |expected: &str, actual_backend: &str, trivy: &str, status: &str| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tact"));
        command
            .arg("--root")
            .arg(root.path())
            .args([
                "ci",
                "verify-hits",
                "--backend",
                "s3",
                "--expected",
                expected,
            ])
            .env("BACKEND", actual_backend);
        for name in ["CARGO", "CARGO_TARGET", "UV", "PIP", "BUN"] {
            command.env(name, expected);
            command.env(
                format!("{name}_STATUS"),
                if expected == "true" {
                    "hit"
                } else {
                    "miss-or-unavailable"
                },
            );
        }
        command
            .env("TRIVY", trivy)
            .env("TRIVY_STATUS", status)
            .output()
            .unwrap()
    };
    success(&invoke("false", "s3", "false", "miss-or-unavailable"));
    success(&invoke("false", "s3", "false", "fallback"));
    success(&invoke("true", "s3", "true", "hit"));
    failure(
        &invoke("true", "github", "true", "hit"),
        "expected s3 cache backend",
    );
    failure(
        &invoke("true", "s3", "false", "fallback"),
        "TRIVY: expected exact-hit=true",
    );
    for status in ["", "skipped", "error", "hit"] {
        failure(
            &invoke("false", "s3", "false", status),
            "TRIVY: unexpected restore status",
        );
    }
    failure(
        &invoke("true", "s3", "true", "fallback"),
        "TRIVY: unexpected restore status",
    );
}

#[test]
fn ci_cache_hits_accept_empty_outputs_when_backend_is_none() {
    let root = fixture(case());
    let invoke = |expected: &str, trivy: &str, status: &str| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tact"));
        command
            .arg("--root")
            .arg(root.path())
            .args([
                "ci",
                "verify-hits",
                "--backend",
                "none",
                "--expected",
                expected,
            ])
            .env("BACKEND", "none");
        for name in ["CARGO", "CARGO_TARGET", "UV", "PIP", "BUN"] {
            command.env(name, "").env(format!("{name}_STATUS"), "");
        }
        command
            .env("TRIVY", trivy)
            .env("TRIVY_STATUS", status)
            .output()
            .unwrap()
    };
    success(&invoke("false", "", ""));
    failure(
        &invoke("true", "", ""),
        "none cache backend cannot expect cache hits",
    );
    failure(
        &invoke("false", "false", ""),
        "TRIVY: expected empty hit when backend=none",
    );
    failure(
        &invoke("false", "", "skipped"),
        "TRIVY: expected empty restore status when backend=none",
    );
}

#[test]
fn ci_cache_hits_allow_trivy_fallback_only_after_utc_midnight_rollover() {
    let root = fixture(case());
    let trivy_dir = root.path().join("TRIVY_CACHE_DIR");
    fs::create_dir_all(&trivy_dir).unwrap();
    let run_verify = |run_id: &str, trivy: &str, status: &str| {
        let mut command = Command::new(env!("CARGO_BIN_EXE_tact"));
        command
            .arg("--root")
            .arg(root.path())
            .args(["ci", "verify-hits", "--backend", "s3", "--expected", "true"])
            .env("BACKEND", "s3")
            .env("GITHUB_RUN_ID", run_id)
            .env("TRIVY_CACHE_DIR", &trivy_dir);
        for name in ["CARGO", "CARGO_TARGET", "UV", "PIP", "BUN"] {
            command
                .env(name, "true")
                .env(format!("{name}_STATUS"), "hit");
        }
        command
            .env("TRIVY", trivy)
            .env("TRIVY_STATUS", status)
            .output()
            .unwrap()
    };

    fs::write(trivy_dir.join("tars-cache-proof"), "run-123\n").unwrap();
    fs::write(trivy_dir.join("tars-cache-date"), "1970-01-01\n").unwrap();
    success(&run_verify("run-123", "false", "fallback"));

    failure(
        &run_verify("other-run", "false", "fallback"),
        "TRIVY: expected exact-hit=true",
    );
    failure(
        &run_verify("run-123", "false", "miss-or-unavailable"),
        "TRIVY: expected exact-hit=true",
    );

    fs::write(trivy_dir.join("tars-cache-date"), "9999-12-31\n").unwrap();
    failure(
        &run_verify("run-123", "false", "fallback"),
        "TRIVY: expected exact-hit=true",
    );

    // Seed reads the cold UTC date recorded by prepare-cache when available.
    let prepared = root.path().join(".tars/scratch/ci-cache");
    fs::create_dir_all(&prepared).unwrap();
    fs::write(prepared.join("utc-date"), "1970-01-01\n").unwrap();
    let mut seed = Command::new(env!("CARGO_BIN_EXE_tact"));
    seed.arg("--root")
        .arg(root.path())
        .args(["ci", "seed-cache"])
        .env("GITHUB_RUN_ID", "run-456");
    for name in [
        "CARGO_HOME",
        "CARGO_TARGET_DIR",
        "UV_CACHE_DIR",
        "PIP_CACHE_DIR",
        "BUN_INSTALL_CACHE_DIR",
        "TRIVY_CACHE_DIR",
    ] {
        seed.env(name, root.path().join(name));
    }
    success(&seed.output().unwrap());
    assert_eq!(
        fs::read_to_string(trivy_dir.join("tars-cache-date")).unwrap(),
        "1970-01-01\n"
    );
    success(&run_verify("run-456", "false", "fallback"));
}

#[test]
fn cache_fixture_keys_isolate_requested_architectures_on_amd64() {
    let root = fixture(case());
    for name in ["devenv.nix", "devenv.yaml", "devenv.lock"] {
        fs::write(root.path().join(name), "{}").unwrap();
    }
    let plan = |architecture: &str, attempt: &str| {
        success(
            &Command::new(env!("CARGO_BIN_EXE_tact"))
                .arg("--root")
                .arg(root.path())
                .args(["ci", "prepare-cache", "--architecture", architecture])
                .env("GITHUB_RUN_ID", "123")
                .env("GITHUB_RUN_ATTEMPT", attempt)
                .output()
                .unwrap(),
        );
        let input = json!({
            "config":{
                "working-directory":".tars/scratch/ci-cache",
                "cargo-target":"true",
                "system":if architecture == "ARM64" {"aarch64-linux"} else {"x86_64-linux"},
                "s3-endpoint":"https://cache.example.invalid",
                "s3-bucket":"fixture",
                "s3-region":"fixture-region",
                "s3-access-key":"fixture-access-key",
                "s3-secret-key":"fixture-secret-key"
            },
            "context":{"runner":"self-hosted","os":"Linux","arch":"X64","repository":"example/project","defaultBranch":"trunk","ref":"refs/heads/topic","workspace":root.path()},
            "env":{"HOME":root.path().join("home")},
        });
        let output = Command::new("node")
            .args([
                "-e",
                "const a=JSON.parse(process.argv[1]); process.stdout.write(JSON.stringify(require(process.argv[2]).cachePlan(a.config,a.context,a.env,new Date('2026-10-05T00:00:00Z'))));",
                &input.to_string(),
            ])
            .arg(repository().join("composite/setup-cache/scripts/cache-plan/main.cjs"))
            .output()
            .unwrap();
        serde_json::from_str::<Value>(&success(&output)).unwrap()["caches"].clone()
    };
    let amd64 = plan("AMD64", "1");
    assert_eq!(amd64, plan("AMD64", "1"), "cold and warm keys must match");
    let arm64 = plan("ARM64", "1");
    assert_eq!(arm64, plan("ARM64", "1"), "cold and warm keys must match");
    let rerun = plan("ARM64", "2");
    for name in ["cargo", "cargo-target", "uv", "pip", "bun", "trivy"] {
        assert_ne!(
            amd64[name]["key"], arm64[name]["key"],
            "{name}: architecture collision"
        );
        assert_ne!(
            arm64[name]["key"], rerun[name]["key"],
            "{name}: rerun collision"
        );
    }
}

#[test]
fn s3_fixture_reset_preserves_other_runs() {
    let root = fixture(case());
    for name in ["devenv.nix", "devenv.yaml", "devenv.lock"] {
        fs::write(root.path().join(name), "fixture").unwrap();
    }
    let temp = root.path().join("runner-temp");
    for name in ["tact-s3-123-1", "tact-s3-456-1"] {
        fs::create_dir_all(temp.join(name)).unwrap();
        fs::write(temp.join(name).join("proof"), "old").unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_tact"))
        .arg("--root")
        .arg(root.path())
        .args(["ci", "prepare-cache", "--reset-s3-fixture"])
        .env("GITHUB_RUN_ID", "123")
        .env("GITHUB_RUN_ATTEMPT", "1")
        .env("RUNNER_TEMP", &temp)
        .output()
        .unwrap();
    success(&output);
    assert!(!temp.join("tact-s3-123-1").exists());
    assert!(temp.join("tact-s3-456-1/proof").is_file());
}
