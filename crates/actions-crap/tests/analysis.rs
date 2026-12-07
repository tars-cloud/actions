use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};

struct Fixture {
    directory: tempfile::TempDir,
    project: PathBuf,
    initial: String,
    revision: String,
}

impl Fixture {
    fn new() -> Self {
        Self::with_object_format("sha1")
    }

    fn with_object_format(object_format: &str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let project = directory.path().join("project");
        fs::create_dir_all(project.join("src")).unwrap();
        fs::create_dir_all(project.join(".cargo")).unwrap();
        fs::create_dir(directory.path().join("bin")).unwrap();
        fs::write(project.join("README.md"), "# fixture\n").unwrap();
        let object_format_arg = format!("--object-format={object_format}");
        for args in [
            vec!["init", &object_format_arg, "-b", "trunk"],
            vec!["config", "user.name", "Fixture"],
            vec!["config", "user.email", "fixture@example.invalid"],
            vec!["add", "README.md"],
            vec!["commit", "-m", "initial"],
        ] {
            assert!(
                Command::new("git")
                    .env("GIT_CONFIG_NOSYSTEM", "1")
                    .env("GIT_CONFIG_GLOBAL", "/dev/null")
                    .args(args)
                    .current_dir(&project)
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
        }
        let initial = String::from_utf8(
            Command::new("git")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .args(["rev-parse", "HEAD"])
                .current_dir(&project)
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .to_owned();
        fs::write(
            project.join("Cargo.toml"),
            "[package]\nname = 'fixture'\nversion = '0.1.0'\nedition = '2024'\n",
        )
        .unwrap();
        fs::write(project.join("Cargo.lock"), "# fixture lock\n").unwrap();
        fs::write(project.join("src/lib.rs"), "pub fn choose() {}\n").unwrap();
        fs::write(
            project.join(".cargo/config.toml"),
            "[build]\nrustflags = ['--cfg', 'selected']\n",
        )
        .unwrap();
        fs::write(
            project.join(".cargo-crap.toml"),
            "try-weight = 0.5\ntop = 1\nmin = 1000\n",
        )
        .unwrap();
        for args in [vec!["add", "."], vec!["commit", "-m", "baseline"]] {
            assert!(
                Command::new("git")
                    .env("GIT_CONFIG_NOSYSTEM", "1")
                    .env("GIT_CONFIG_GLOBAL", "/dev/null")
                    .args(args)
                    .current_dir(&project)
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
        }
        let revision = String::from_utf8(
            Command::new("git")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .args(["rev-parse", "HEAD"])
                .current_dir(&project)
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap()
        .trim()
        .to_owned();
        for args in [vec!["checkout", "--orphan", "crap"], vec!["rm", "-rf", "."]] {
            assert!(
                Command::new("git")
                    .env("GIT_CONFIG_NOSYSTEM", "1")
                    .env("GIT_CONFIG_GLOBAL", "/dev/null")
                    .args(args)
                    .current_dir(&project)
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
        }
        fs::write(project.join("baseline.json"), "{}\n").unwrap();
        for args in [
            vec!["add", "baseline.json"],
            vec!["commit", "-m", "chore(crap): record baseline"],
            vec!["checkout", "trunk"],
        ] {
            assert!(
                Command::new("git")
                    .env("GIT_CONFIG_NOSYSTEM", "1")
                    .env("GIT_CONFIG_GLOBAL", "/dev/null")
                    .args(args)
                    .current_dir(&project)
                    .output()
                    .unwrap()
                    .status
                    .success()
            );
        }
        let report = json!({"version":"0.6.1", "entries":[{"file":"src/lib.rs","function":"choose","line":1,"cyclomatic":2.0,"coverage":100.0,"crap":2.0}],"diagnostics":{"analyzed_files":1,"lcov_files":1,"matched_files":1,"source_only":{"count":0,"examples":[]},"lcov_only":{"count":0,"examples":[]}}});
        fs::write(directory.path().join("absolute.json"), report.to_string()).unwrap();
        fs::write(
            directory.path().join("badge.json"),
            json!({"schemaVersion":1,"label":"CRAP > 30","message":"passing","color":"brightgreen"}).to_string(),
        )
        .unwrap();
        let mut delta = report;
        delta["removed"] = json!([]);
        delta["entries"][0]["status"] = json!("regressed");
        delta["entries"][0]["baseline_crap"] = json!(1.0);
        delta["entries"][0]["delta"] = json!(1.0);
        fs::write(directory.path().join("delta.json"), delta.to_string()).unwrap();
        let script = directory.path().join("bin/cargo");
        let bash = std::env::split_paths(&std::env::var_os("PATH").unwrap())
            .map(|directory| directory.join("bash"))
            .find(|path| path.is_file())
            .expect("selected Bash for fixture scripts");
        let body = r#"set -euo pipefail
printf '%s\n' "$*" >> "$FIXTURE_DIRECTORY/calls"
if [[ $1 == metadata ]]; then
    printf '{"workspace_root":"%s"}\n' "$PWD"
    exit 0
fi
if [[ ${2:-} == --version ]]; then
    printf '%s 0.6.1\n' "$1"
    exit 0
fi
if [[ $1 != crap ]]; then
    [[ ${FAIL_COVERAGE:-} != true ]] || exit 7
    output=''
    for ((i=1; i<=$#; i++)); do
        case ${!i} in
            --output-path) ((i+=1)); output=${!i} ;;
        esac
    done
    printf 'SF:%s/src/lib.rs\nDA:1,1\nend_of_record\n' "$PWD" > "$output"
    exit 0
fi
format=''; output=''; report=absolute
for ((i=2; i<=$#; i++)); do
    case ${!i} in
        --format) ((i+=1)); format=${!i} ;;
        --output) ((i+=1)); output=${!i} ;;
        --baseline) report=delta ;;
    esac
done
if [[ $format == shields ]]; then
    cat "$FIXTURE_DIRECTORY/badge.json" > "$output"
else
    jq --arg root "$PWD" '.entries |= map(.file = ($root + "/" + .file))' "$FIXTURE_DIRECTORY/$report.json" > "$output"
fi
"#;
        // Nix build sandboxes have no /usr/bin/env interpreter.
        fs::write(&script, format!("#!{}\n{body}", bash.display())).unwrap();
        fs::set_permissions(script, fs::Permissions::from_mode(0o700)).unwrap();
        Self {
            directory,
            project,
            initial,
            revision,
        }
    }

    fn command(&self, operation: &str, baseline: &Path) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_actions-crap"));
        let path = std::env::join_paths(
            std::iter::once(self.directory.path().join("bin"))
                .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
        )
        .unwrap();
        command
            .current_dir(&self.project)
            .env_clear()
            .env("PATH", path)
            .env("HOME", self.directory.path())
            .env("FIXTURE_DIRECTORY", self.directory.path())
            .env("RUNNER_TEMP", self.directory.path())
            .env("CRAP_COMMIT", &self.revision)
            .env("CRAP_BASELINE_COMMIT", &self.revision)
            .env("CRAP_OPERATION", operation)
            .env("CRAP_BASELINE_DIRECTORY", baseline);
        if let Some(profile) = std::env::var_os("LLVM_PROFILE_FILE") {
            command.env("LLVM_PROFILE_FILE", profile);
        }
        command
    }

    fn analyze(&self, operation: &str, baseline: &Path) -> PathBuf {
        self.analyze_with_policy(operation, baseline, "any")
    }

    fn analyze_with_policy(&self, operation: &str, baseline: &Path, mode: &str) -> PathBuf {
        let outputs = self.directory.path().join("outputs");
        fs::write(&outputs, "").unwrap();
        let output = self
            .command(operation, baseline)
            .env("CRAP_LLVM_PROFILE_MERGE_FAILURE_MODE", mode)
            .env("GITHUB_OUTPUT", &outputs)
            .env("GITHUB_STEP_SUMMARY", self.directory.path().join("summary"))
            .output()
            .unwrap();
        success(&output);
        let text = fs::read_to_string(outputs).unwrap();
        PathBuf::from(
            text.lines()
                .find_map(|line| line.strip_prefix("report-directory="))
                .unwrap(),
        )
    }
}

fn success(output: &Output) {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn read(path: impl AsRef<Path>) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

#[test]
fn real_tool_compares_nested_workspace_paths_across_checkouts() {
    let fixture = Fixture::new();
    let project = fixture.project.join("nested");
    fs::create_dir_all(project.join("src")).unwrap();
    fs::write(
        project.join("Cargo.toml"),
        "[package]\nname = 'nested'\nversion = '0.1.0'\nedition = '2024'\n[workspace]\n",
    )
    .unwrap();
    fs::write(
        project.join("Cargo.lock"),
        "version = 4\n[[package]]\nname = 'nested'\nversion = '0.1.0'\n",
    )
    .unwrap();
    fs::write(
        project.join("src/lib.rs"),
        r#"pub fn choose(value: bool) -> u8 {
    if value {
        1
    } else {
        2
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn both_branches() {
        assert_eq!(super::choose(true), 1);
        assert_eq!(super::choose(false), 2);
    }
}
"#,
    )
    .unwrap();
    for args in [
        vec!["add", "nested"],
        vec!["commit", "-m", "nested project"],
    ] {
        success(
            &Command::new("git")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .args(args)
                .current_dir(&fixture.project)
                .output()
                .unwrap(),
        );
    }
    let revision = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(&fixture.project)
        .output()
        .unwrap();
    let revision = String::from_utf8(revision.stdout).unwrap();
    let run = |operation: &str, baseline: &Path| {
        let outputs = fixture.directory.path().join("real-outputs");
        fs::write(&outputs, "").unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_actions-crap"));
        // The inner collector must configure its own wrapper and analysis inputs instead of inheriting outer CRAP settings.
        for (key, _) in std::env::vars_os() {
            let name = key.to_string_lossy();
            if name.starts_with("__CARGO_LLVM_COV_")
                || name.starts_with("CARGO_LLVM_COV")
                || name.starts_with("CRAP_")
                || key == "ENVIRONMENT_TYPE"
                || key == "FLAKE_SHELL"
                || key == "RUSTC_WRAPPER"
            {
                command.env_remove(key);
            }
        }
        let output = command
            .current_dir(&project)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("RUNNER_TEMP", fixture.directory.path())
            .env("CRAP_COMMIT", revision.trim())
            .env("CRAP_BASELINE_COMMIT", revision.trim())
            .env("CRAP_OPERATION", operation)
            .env("CRAP_PACKAGES", "[]")
            .env("CRAP_FEATURES", "[]")
            .env("CRAP_BASELINE_DIRECTORY", baseline)
            .env("GITHUB_OUTPUT", &outputs)
            .env(
                "GITHUB_STEP_SUMMARY",
                fixture.directory.path().join("real-summary"),
            )
            .output()
            .unwrap();
        success(&output);
        let outputs = fs::read_to_string(outputs).unwrap();
        PathBuf::from(
            outputs
                .lines()
                .find_map(|line| line.strip_prefix("report-directory="))
                .unwrap(),
        )
    };
    let baseline = run("measure", Path::new(""));
    assert_eq!(
        read(baseline.join("baseline.json"))["entries"][0]["file"],
        "nested/src/lib.rs"
    );
    let comparison = run("compare", &baseline);
    let result = read(comparison.join("result.json"));
    assert_eq!(result["baseline_source"], "artifact");
    assert_eq!(result["new"], 0);
    assert_eq!(result["removed"], 0);
    assert_eq!(result["regressed"], 0);
}

#[test]
fn cli_version_validation_accepts_supported_stable_releases() {
    for (version, supported) in [
        ("cargo-crap 0.6.0", true),
        ("cargo-crap 0.6.1", true),
        ("cargo-crap 0.6.12", true),
        ("cargo-crap 0.7.0", true),
        ("cargo-crap 0.7.12+build.1", true),
        ("cargo-crap 0.8.0", true),
        ("cargo-crap 0.9.0", true),
        ("cargo-crap 0.9.12", true),
        ("cargo-crap 0.10.0", true),
        ("cargo-crap 1.0.0", true),
        ("cargo-crap 2.0.0", true),
        ("cargo-crap 0.5.9", false),
        ("cargo-crap 0.7.0-rc.1", false),
        ("cargo-crap 0.9.0-rc.1", false),
        ("cargo-crap 0.10.0-rc.1", false),
        ("cargo-crap 1.0.0-rc.1", false),
        ("cargo-crap 0.7.01", false),
        ("cargo-crap 0.7", false),
        ("another-tool 0.7.0", false),
        ("cargo-crap 0.7.0\nextra", false),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_actions-crap"))
            .args(["validate-tool", version])
            .output()
            .unwrap();
        assert_eq!(output.status.success(), supported, "{version}");
    }
}

#[test]
fn supported_tool_upgrade_remeasures_baselines_and_validates_delta_reports() {
    let fixture = Fixture::new();
    let baseline = fixture.analyze("measure", Path::new(""));
    for name in ["absolute.json", "delta.json"] {
        let path = fixture.directory.path().join(name);
        let mut report = read(&path);
        report["version"] = json!("0.7.0");
        fs::write(path, report.to_string()).unwrap();
    }
    let cargo = fixture.directory.path().join("bin/cargo");
    let script = fs::read_to_string(&cargo)
        .unwrap()
        .replace("0.6.1", "0.7.0");
    fs::write(cargo, script).unwrap();
    let current = fixture.analyze("compare", &baseline);
    assert_eq!(
        read(current.join("metadata.json"))["baseline_source"],
        "fresh"
    );
    assert_eq!(
        read(current.join("metadata.json"))["profile"]["cargo_crap"],
        "crap 0.7.0"
    );
    assert_eq!(read(current.join("baseline.json"))["version"], "0.7.0");
    let reused = fixture.analyze("compare", &current);
    assert_eq!(
        read(reused.join("metadata.json"))["baseline_source"],
        "artifact"
    );
}

#[test]
fn llvm_merge_policy_reaches_collection_and_invalidates_baselines() {
    let fixture = Fixture::new();
    let baseline = fixture.analyze("measure", Path::new(""));
    assert_eq!(
        read(baseline.join("metadata.json"))["profile"]["llvm_profile_merge"],
        json!({"failure_mode":"any","profdata_flags":""})
    );
    let current = fixture.analyze_with_policy("compare", &baseline, "all");
    let metadata = read(current.join("metadata.json"));
    assert_eq!(
        metadata["profile"]["llvm_profile_merge"]["failure_mode"],
        "all"
    );
    assert_eq!(metadata["baseline_source"], "fresh");
    let calls = fs::read_to_string(fixture.directory.path().join("calls")).unwrap();
    assert_eq!(calls.matches("--failure-mode any").count(), 1);
    assert_eq!(calls.matches("--failure-mode all").count(), 2);
    assert!(
        fs::read_to_string(current.join("summary.md"))
            .unwrap()
            .contains("LLVM profile merge failure mode: `all`")
    );
    let reused = fixture.analyze_with_policy("compare", &current, "all");
    assert_eq!(
        read(reused.join("metadata.json"))["baseline_source"],
        "artifact"
    );
    let mut legacy = read(baseline.join("metadata.json"));
    legacy["profile"]
        .as_object_mut()
        .unwrap()
        .remove("llvm_profile_merge");
    fs::write(baseline.join("metadata.json"), legacy.to_string()).unwrap();
    let fresh = fixture.analyze("compare", &baseline);
    assert_eq!(
        read(fresh.join("metadata.json"))["baseline_source"],
        "fresh"
    );
}

#[test]
fn llvm_merge_flags_are_recorded_and_cannot_override_the_policy() {
    let fixture = Fixture::new();
    for flags in [
        "--failure-mode all",
        "--failure-mode=all",
        "-failure-mode any",
        "-failure-mode=any",
        "--num-threads=1\n--failure-mode=all",
        "@merge-options.txt",
    ] {
        let output = fixture
            .command("measure", Path::new(""))
            .env("LLVM_PROFDATA_FLAGS", flags)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("must not set failure-mode"));
    }
    let outputs = fixture.directory.path().join("outputs");
    fs::write(&outputs, "").unwrap();
    success(
        &fixture
            .command("measure", Path::new(""))
            .env("LLVM_PROFDATA_FLAGS", "--num-threads=1")
            .env("GITHUB_OUTPUT", &outputs)
            .output()
            .unwrap(),
    );
    let outputs = fs::read_to_string(outputs).unwrap();
    let report = outputs
        .lines()
        .find_map(|line| line.strip_prefix("report-directory="))
        .unwrap();
    assert_eq!(
        read(Path::new(report).join("metadata.json"))["profile"]["llvm_profile_merge"]["profdata_flags"],
        "--num-threads=1"
    );
    let fresh = fixture.analyze("compare", Path::new(report));
    assert_eq!(
        read(fresh.join("metadata.json"))["baseline_source"],
        "fresh"
    );
}

#[test]
fn merge_policy_validation_and_failed_collection_never_publish_completion() {
    let fixture = Fixture::new();
    for mode in ["invalid", "", "ALL", "all; true"] {
        let output = fixture
            .command("measure", Path::new(""))
            .env("CRAP_LLVM_PROFILE_MERGE_FAILURE_MODE", mode)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("must be any or all"));
    }
    for mode in ["any", "all"] {
        let outputs = fixture.directory.path().join("outputs");
        fs::write(&outputs, "").unwrap();
        let output = fixture
            .command("measure", Path::new(""))
            .env("CRAP_LLVM_PROFILE_MERGE_FAILURE_MODE", mode)
            .env("FAIL_COVERAGE", "true")
            .env("GITHUB_OUTPUT", &outputs)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert!(String::from_utf8_lossy(&output.stderr).contains("no score gate evaluated"));
        assert_eq!(fs::read_to_string(outputs).unwrap(), "");
    }
}

#[test]
fn strict_bootstrap_enforces_absolute_scores_for_measure_and_compare() {
    let fixture = Fixture::new();
    success(
        &Command::new("git")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .current_dir(&fixture.project)
            .args(["branch", "-D", "crap"])
            .output()
            .unwrap(),
    );
    for operation in ["measure", "compare"] {
        for (strict, score, quality, severity) in [
            (false, 31.0, "pass", "warning"),
            (true, 30.0, "pass", "warning"),
            (true, 30.01, "fail", "error"),
        ] {
            let report_path = fixture.directory.path().join("absolute.json");
            let mut report = read(&report_path);
            report["entries"][0]["crap"] = json!(score);
            fs::write(report_path, report.to_string()).unwrap();
            let outputs = fixture.directory.path().join("outputs");
            fs::write(&outputs, "").unwrap();
            success(
                &fixture
                    .command(operation, Path::new(""))
                    .env("CRAP_STRICT_BOOTSTRAP", strict.to_string())
                    .env("CRAP_BASELINE_COMMIT", &fixture.initial)
                    .env("GITHUB_OUTPUT", &outputs)
                    .output()
                    .unwrap(),
            );
            let outputs = fs::read_to_string(outputs).unwrap();
            let directory = Path::new(
                outputs
                    .lines()
                    .find_map(|line| line.strip_prefix("report-directory="))
                    .unwrap(),
            );
            let result = read(directory.join("result.json"));
            assert_eq!(result["complete"], true);
            assert_eq!(result["quality"], quality);
            assert_eq!(result["severity"], severity);
            assert_eq!(result["baseline_source"], "bootstrap");
            assert_eq!(result["strict_bootstrap"], strict);
            assert_eq!(result["above_threshold"], u64::from(score > 30.0));
            let summary = fs::read_to_string(directory.join("summary.md")).unwrap();
            assert_eq!(summary.contains("CI passes"), quality == "pass");
            assert_eq!(summary.contains("CI fails"), quality == "fail");
            assert!(summary.contains("baseline comparison is unavailable"));
        }
    }
    let output = fixture
        .command("measure", Path::new(""))
        .env("CRAP_STRICT_BOOTSTRAP", "yes")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr).contains("strict-bootstrap must be true or false")
    );
    let output = fixture
        .command("measure", Path::new(""))
        .env("CRAP_BOOTSTRAPPED", "yes")
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("bootstrapped must be auto, true or false")
    );
}

#[test]
fn badges_preserve_upstream_counts_and_use_orange_for_minor_debt() {
    for (count, upstream_color, color) in [
        (0, "brightgreen", "brightgreen"),
        (1, "yellow", "orange"),
        (5, "yellow", "orange"),
        (6, "red", "red"),
        (18, "red", "red"),
    ] {
        let fixture = Fixture::new();
        let report_file = fixture.directory.path().join("absolute.json");
        let mut report = read(&report_file);
        let entry = report["entries"][0].clone();
        let mut entries = vec![entry.clone()];
        entries[0]["crap"] = json!(30.0);
        for index in 0..count {
            let mut offender = entry.clone();
            offender["function"] = json!(format!("offender_{index}"));
            offender["crap"] = json!(31.0);
            entries.push(offender);
        }
        report["entries"] = json!(entries);
        fs::write(report_file, report.to_string()).unwrap();
        let message = if count == 0 {
            "passing".to_owned()
        } else {
            format!("{count} crappy")
        };
        let badge =
            json!({"schemaVersion":1,"label":"CRAP > 30","message":message,"color":upstream_color});
        fs::write(
            fixture.directory.path().join("badge.json"),
            badge.to_string(),
        )
        .unwrap();
        let output = fixture.analyze("measure", Path::new(""));
        let mut expected = badge;
        expected["color"] = json!(color);
        assert_eq!(read(output.join("crap-badge.json")), expected);
        assert_eq!(
            read(output.join("current-reports/crap-badge.json")),
            expected
        );
        let result = read(output.join("result.json"));
        assert_eq!(result["existing_debt"], count);
        assert_eq!(result["above_threshold"], count);
        let (quality, severity, header) = if count == 0 {
            ("pass", "info", "🟢 Cargo CRAP: INFO")
        } else {
            ("fail", "error", "🔴 Cargo CRAP: ERROR")
        };
        assert_eq!(result["quality"], quality);
        assert_eq!(result["severity"], severity);
        let summary = fs::read_to_string(output.join("summary.md")).unwrap();
        assert!(summary.contains(header));
        if count > 0 {
            assert!(summary.contains("> [!CAUTION]"));
            assert!(summary.contains("offender_0"));
        }
    }
}

#[test]
fn warns_on_regressions_and_compares_exact_or_fresh_baselines() {
    let fixture = Fixture::new();
    let baseline = fixture.analyze("measure", Path::new(""));
    let metadata = read(baseline.join("metadata.json"));
    assert_eq!(metadata["complete"], true);
    assert_eq!(metadata["profile"]["packages"], json!([]));
    assert!(metadata["profile"]["declarations"][".cargo/config.toml"].is_string());
    assert_eq!(
        read(baseline.join("baseline.json"))["entries"][0]["file"],
        "src/lib.rs"
    );
    assert_eq!(read(baseline.join("result.json"))["quality"], "pass");
    assert!(
        fs::read_to_string(baseline.join("current/.cargo-crap.toml"))
            .unwrap()
            .contains("try-weight = 0.5")
    );
    assert!(
        !fs::read_to_string(baseline.join("current/.cargo-crap.toml"))
            .unwrap()
            .contains("top")
    );
    for (cached, source) in [
        (baseline.as_path(), "artifact"),
        (Path::new("missing"), "fresh"),
    ] {
        let comparison = fixture.analyze("compare", cached);
        let result = read(comparison.join("result.json"));
        assert_eq!(result["quality"], "pass");
        assert_eq!(result["severity"], "warning");
        assert_eq!(result["regressed"], 1);
        assert_eq!(result["baseline_source"], source);
        assert!(
            fs::read_to_string(comparison.join("summary.md"))
                .unwrap()
                .contains("🟠 Cargo CRAP: WARNING")
        );
        let summary = fs::read_to_string(comparison.join("summary.md")).unwrap();
        assert!(summary.contains("> [!WARNING]"));
        assert!(summary.contains("CI passes"));
        assert!(summary.contains("1.0 → 2.0"));
    }
    let mut incompatible = metadata;
    incompatible["profile"]["action"] = json!("other-revision");
    fs::write(baseline.join("metadata.json"), incompatible.to_string()).unwrap();
    let comparison = fixture.analyze("compare", &baseline);
    assert_eq!(
        read(comparison.join("result.json"))["baseline_source"],
        "fresh"
    );
    let bootstrap_outputs = fixture.directory.path().join("bootstrap-outputs");
    fs::write(&bootstrap_outputs, "").unwrap();
    let bootstrap_run = fixture
        .command("compare", Path::new("missing"))
        .env("CRAP_BASELINE_COMMIT", &fixture.initial)
        .env("GITHUB_OUTPUT", &bootstrap_outputs)
        .output()
        .unwrap();
    success(&bootstrap_run);
    let bootstrap_dir = PathBuf::from(
        fs::read_to_string(bootstrap_outputs)
            .unwrap()
            .lines()
            .find_map(|line| line.strip_prefix("report-directory="))
            .unwrap(),
    );
    let bootstrap_result = read(bootstrap_dir.join("result.json"));
    assert_eq!(bootstrap_result["quality"], "pass");
    assert_eq!(bootstrap_result["severity"], "warning");
    assert_eq!(bootstrap_result["baseline_source"], "bootstrap");
    assert!(
        fs::read_to_string(bootstrap_dir.join("summary.md"))
            .unwrap()
            .contains("bootstrap mode; CI passes")
    );
    assert!(
        fs::read_to_string(fixture.project.join(".cargo-crap.toml"))
            .unwrap()
            .contains("top = 1")
    );
}

#[test]
fn llvm_cov_scope_and_coverage_failures_preserve_the_contract() {
    let fixture = Fixture::new();
    let output = fixture
        .command("measure", Path::new(""))
        .env("CRAP_PACKAGES", "[\"fixture\"]")
        .env("CRAP_FEATURES", "[\"extra\",\"literal$(value)\"]")
        .output()
        .unwrap();
    success(&output);
    let calls = fs::read_to_string(fixture.directory.path().join("calls")).unwrap();
    assert!(calls.contains("llvm-cov --locked --package fixture --features extra,literal$(value) --failure-mode any --lcov"));
    assert!(calls.contains("--package fixture"));
    let failed = fixture
        .command("measure", Path::new(""))
        .env("FAIL_COVERAGE", "true")
        .output()
        .unwrap();
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stderr).contains("no score gate evaluated"));
    for args in [
        vec!["resolve-tool"],
        vec!["validate-smoke"],
        vec!["unexpected"],
    ] {
        assert!(
            !fixture
                .command("measure", Path::new(""))
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        );
    }
}

fn git_commit(project: &Path, message: &str) -> String {
    for args in [vec!["add", "-A"], vec!["commit", "-m", message]] {
        success(
            &Command::new("git")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .args(args)
                .current_dir(project)
                .output()
                .unwrap(),
        );
    }
    String::from_utf8(
        Command::new("git")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .args(["rev-parse", "HEAD"])
            .current_dir(project)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_owned()
}

#[test]
fn workspace_version_bumps_in_lockfile_preserve_baseline_profile_while_external_updates_remeasure()
{
    let mut fixture = Fixture::new();
    let lock_v1 = r#"version = 4

[[package]]
name = "fixture"
version = "0.1.0"
dependencies = [
 "fixture-helper 0.1.0",
 "serde",
]

[[package]]
name = "fixture-helper"
version = "0.1.0"

[[package]]
name = "fixture-helper"
version = "0.1.0"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "aaaa"

[[package]]
name = "serde"
version = "1.0.210"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "1111"
"#;
    fs::write(fixture.project.join("Cargo.lock"), lock_v1).unwrap();
    let base_sha = git_commit(&fixture.project, "lock baseline");
    fixture.revision = base_sha.clone();
    let baseline = fixture.analyze("measure", Path::new(""));
    let base_hash =
        read(baseline.join("metadata.json"))["profile"]["declarations"]["Cargo.lock"].clone();

    fs::write(
        fixture.project.join("Cargo.toml"),
        "[package]\nname = 'fixture'\nversion = '0.2.0'\nedition = '2024'\n",
    )
    .unwrap();
    let lock_v2 = lock_v1
        .replacen("version = \"0.1.0\"", "version = \"0.2.0\"", 2)
        .replace("fixture-helper 0.1.0", "fixture-helper 0.2.0");
    fs::write(fixture.project.join("Cargo.lock"), &lock_v2).unwrap();
    fs::write(
        fixture.project.join("src/lib.rs"),
        "pub fn choose() { let _ = 1; }\n",
    )
    .unwrap();
    let release_sha = git_commit(&fixture.project, "chore(release): v0.2.0");
    fixture.revision = release_sha;

    let outputs = fixture.directory.path().join("release-outputs");
    fs::write(&outputs, "").unwrap();
    success(
        &fixture
            .command("compare", &baseline)
            .env("CRAP_BASELINE_COMMIT", &base_sha)
            .env("GITHUB_OUTPUT", &outputs)
            .output()
            .unwrap(),
    );
    let release_dir = PathBuf::from(
        fs::read_to_string(outputs)
            .unwrap()
            .lines()
            .find_map(|line| line.strip_prefix("report-directory="))
            .unwrap(),
    );
    let release_meta = read(release_dir.join("metadata.json"));
    assert_eq!(release_meta["baseline_source"], "artifact");
    assert_eq!(
        release_meta["profile"]["declarations"]["Cargo.lock"],
        base_hash
    );

    let lock_dep_bump = lock_v2.replace("1.0.210", "1.0.211");
    fs::write(fixture.project.join("Cargo.lock"), lock_dep_bump).unwrap();
    let dep_sha = git_commit(&fixture.project, "build(deps): bump serde");
    fixture.revision = dep_sha;

    let outputs = fixture.directory.path().join("dep-outputs");
    fs::write(&outputs, "").unwrap();
    success(
        &fixture
            .command("compare", &baseline)
            .env("CRAP_BASELINE_COMMIT", &base_sha)
            .env("GITHUB_OUTPUT", &outputs)
            .output()
            .unwrap(),
    );
    let dep_dir = PathBuf::from(
        fs::read_to_string(outputs)
            .unwrap()
            .lines()
            .find_map(|line| line.strip_prefix("report-directory="))
            .unwrap(),
    );
    assert_eq!(
        read(dep_dir.join("metadata.json"))["baseline_source"],
        "fresh"
    );
}

#[test]
fn non_rust_and_release_commits_reuse_validated_reports_without_rerunning_coverage() {
    let mut fixture = Fixture::new();
    let manifest_v1 = r#"[workspace]
members = ["crates/member"]

[workspace.package]
version = "0.1.0"
edition = "2024"

[workspace.dependencies]
member = { path = "crates/member", version = "=0.1.0" }
serde = "1.0"

[package]
name = "fixture"
version.workspace = true
edition.workspace = true

[dependencies]
member.workspace = true
serde.workspace = true
"#;
    let lock_v1 = r#"version = 4

[[package]]
name = "fixture"
version = "0.1.0"
dependencies = [
 "member 0.1.0",
 "serde",
]

[[package]]
name = "member"
version = "0.1.0"

[[package]]
name = "serde"
version = "1.0.210"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "1111"
"#;
    fs::create_dir_all(fixture.project.join("crates/member/src")).unwrap();
    fs::write(fixture.project.join("Cargo.toml"), manifest_v1).unwrap();
    fs::write(
        fixture.project.join("crates/member/Cargo.toml"),
        "[package]\nname = \"member\"\nversion.workspace = true\nedition.workspace = true\n",
    )
    .unwrap();
    fs::write(
        fixture.project.join("crates/member/src/lib.rs"),
        "pub fn helper() -> u8 { 1 }\n",
    )
    .unwrap();
    fs::write(fixture.project.join("Cargo.lock"), lock_v1).unwrap();
    let base_sha = git_commit(&fixture.project, "feat: workspace baseline");
    fixture.revision = base_sha.clone();

    let baseline = fixture.analyze("measure", Path::new(""));
    let coverage_calls = || {
        fs::read_to_string(fixture.directory.path().join("calls"))
            .unwrap()
            .lines()
            .filter(|line| line.starts_with("llvm-cov ") && !line.contains("--version"))
            .count()
    };
    assert_eq!(coverage_calls(), 1);

    fs::create_dir_all(fixture.project.join("skills/guide")).unwrap();
    fs::write(fixture.project.join("skills/guide/SKILL.md"), "# Guide\n").unwrap();
    fs::write(fixture.project.join("README.md"), "# Updated docs\n").unwrap();
    let skills_sha = git_commit(&fixture.project, "feat(skills): add guide skill");

    fs::write(fixture.project.join("CHANGELOG.md"), "## 0.2.0\n").unwrap();
    fs::write(
        fixture.project.join("Cargo.toml"),
        manifest_v1.replace("0.1.0", "0.2.0"),
    )
    .unwrap();
    fs::write(
        fixture.project.join("Cargo.lock"),
        lock_v1.replace("0.1.0", "0.2.0"),
    )
    .unwrap();
    let release_sha = git_commit(&fixture.project, "chore(release): v0.2.0");

    fixture.revision = release_sha.clone();
    let measured = fixture.analyze("measure", &baseline);
    assert_eq!(coverage_calls(), 1);
    let measured_meta = read(measured.join("metadata.json"));
    assert_eq!(measured_meta["commit"], release_sha);
    assert_eq!(measured_meta["baseline_source"], "none");
    assert_eq!(read(measured.join("result.json"))["quality"], "pass");
    assert!(measured.join("current-reports/lcov.info").is_file());
    assert!(
        fs::read_to_string(measured.join("summary.md"))
            .unwrap()
            .contains(&format!("since `{base_sha}`"))
    );

    let outputs = fixture.directory.path().join("compare-reused");
    fs::write(&outputs, "").unwrap();
    success(
        &fixture
            .command("compare", &baseline)
            .env("CRAP_BASELINE_COMMIT", &skills_sha)
            .env("GITHUB_OUTPUT", &outputs)
            .output()
            .unwrap(),
    );
    assert_eq!(coverage_calls(), 1);
    let compared = PathBuf::from(
        fs::read_to_string(outputs)
            .unwrap()
            .lines()
            .find_map(|line| line.strip_prefix("report-directory="))
            .unwrap(),
    );
    let compared_result = read(compared.join("result.json"));
    assert_eq!(compared_result["quality"], "pass");
    assert_eq!(compared_result["severity"], "info");
    assert_eq!(compared_result["baseline_source"], "artifact");
    assert_eq!(compared_result["regressed"], 0);
    assert_eq!(
        read(compared.join("current-reports/delta.json"))["entries"][0]["status"],
        "unchanged"
    );

    fs::write(
        fixture.project.join("crates/member/src/lib.rs"),
        "pub fn helper() -> u8 { 2 }\n",
    )
    .unwrap();
    let rust_sha = git_commit(&fixture.project, "feat: update member source");
    fixture.revision = rust_sha;
    let outputs = fixture.directory.path().join("compare-rust");
    fs::write(&outputs, "").unwrap();
    success(
        &fixture
            .command("compare", &baseline)
            .env("CRAP_BASELINE_COMMIT", &release_sha)
            .env("GITHUB_OUTPUT", &outputs)
            .output()
            .unwrap(),
    );
    assert_eq!(coverage_calls(), 2);
    let rust_compared = PathBuf::from(
        fs::read_to_string(outputs)
            .unwrap()
            .lines()
            .find_map(|line| line.strip_prefix("report-directory="))
            .unwrap(),
    );
    assert_eq!(
        read(rust_compared.join("result.json"))["baseline_source"],
        "artifact"
    );

    let debt_report = json!({
        "version": "0.6.1",
        "entries": [{
            "file": "src/lib.rs",
            "function": "choose",
            "line": 1,
            "cyclomatic": 8.0,
            "coverage": 0.0,
            "crap": 72.0
        }],
        "diagnostics": {
            "analyzed_files": 1,
            "lcov_files": 1,
            "matched_files": 1,
            "source_only": {"count": 0, "examples": []},
            "lcov_only": {"count": 0, "examples": []}
        }
    });
    fs::write(
        fixture.directory.path().join("absolute.json"),
        debt_report.to_string(),
    )
    .unwrap();
    let debt_baseline = fixture.analyze("measure", Path::new(""));
    assert_eq!(coverage_calls(), 3);
    fs::write(fixture.project.join("README.md"), "# Debt docs\n").unwrap();
    fixture.revision = git_commit(&fixture.project, "docs: update readme with debt");
    let reused_debt = fixture.analyze("measure", &debt_baseline);
    assert_eq!(coverage_calls(), 3);
    let reused_debt_result = read(reused_debt.join("result.json"));
    assert_eq!(reused_debt_result["quality"], "fail");
    assert_eq!(reused_debt_result["severity"], "error");
    assert_eq!(reused_debt_result["above_threshold"], 1);
}

#[test]
fn sha256_repository_measures_and_compares_full_64_character_commits() {
    let fixture = Fixture::with_object_format("sha256");
    assert_eq!(fixture.revision.len(), 64);
    assert_eq!(fixture.initial.len(), 64);

    let baseline = fixture.analyze("measure", Path::new(""));
    let metadata = read(baseline.join("metadata.json"));
    assert_eq!(metadata["complete"], true);
    assert_eq!(metadata["commit"], fixture.revision);

    let compared = fixture.analyze("compare", &baseline);
    let result = read(compared.join("result.json"));
    assert_eq!(result["quality"], "pass");
    assert_eq!(result["severity"], "warning");
    assert_eq!(result["baseline_source"], "artifact");
    assert_eq!(result["commit"], fixture.revision);
    assert_eq!(result["baseline_commit"], fixture.revision);

    for invalid in [
        "a".repeat(39),
        "a".repeat(41),
        "a".repeat(63),
        "a".repeat(65),
        "g".repeat(40),
        "g".repeat(64),
    ] {
        let output = fixture
            .command("measure", Path::new(""))
            .env("CRAP_COMMIT", &invalid)
            .output()
            .unwrap();
        assert!(!output.status.success(), "{invalid}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("expected a full commit SHA"),
            "{invalid}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
