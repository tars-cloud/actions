use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

#[test]
fn consumer_release_requires_an_exact_commit_before_contacting_github() {
    let directory = tempfile::tempdir().unwrap();
    for invalid in [
        "main".to_owned(),
        "a".repeat(39),
        "a".repeat(41),
        "a".repeat(63),
        "a".repeat(65),
        "g".repeat(40),
        "g".repeat(64),
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_actions-release"))
            .args(["rust", "candidate", "--commit", &invalid])
            .current_dir(directory.path())
            .output()
            .unwrap();
        assert!(!output.status.success(), "{invalid}");
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("40- or 64-character commit SHA"),
            "{invalid}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    assert_eq!(fs::read_dir(directory.path()).unwrap().count(), 0);
}

fn run(root: &Path, program: &str, args: &[&str]) -> String {
    let output = Command::new(program)
        .args(args)
        .current_dir(root)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{program} {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

struct Fixture {
    directory: tempfile::TempDir,
    root: PathBuf,
    remote: PathBuf,
    branch: String,
}

impl Fixture {
    fn new(branch: &str, workspace: bool) -> Self {
        Self::with_object_format(branch, workspace, "sha1")
    }

    fn with_object_format(branch: &str, workspace: bool, object_format: &str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path().join("work");
        let remote = directory.path().join("remote.git");
        fs::create_dir_all(&root).unwrap();
        let fixture = Self {
            directory,
            root,
            remote,
            branch: branch.to_owned(),
        };
        let object_format_arg = format!("--object-format={object_format}");
        fixture.git(&[
            "init",
            &object_format_arg,
            &format!("--initial-branch={branch}"),
        ]);
        fixture.git(&["config", "user.name", "Release fixture"]);
        fixture.git(&["config", "user.email", "test@example.invalid"]);
        if workspace {
            fs::write(fixture.root.join("Cargo.toml"), "[workspace]\nmembers = [\"cli\", \"core\"]\nresolver = \"3\"\n[workspace.package]\nversion = \"1.2.3\"\n[workspace.dependencies]\ncore = { path = \"core\", version = \"1.2.3\" }\n").unwrap();
            for name in ["cli", "core"] {
                fs::create_dir_all(fixture.root.join(name).join("src")).unwrap();
                fs::write(fixture.root.join(name).join("Cargo.toml"), format!("[package]\nname = \"{name}\"\nversion.workspace = true\nedition = \"2024\"\n{}", if name == "cli" { "[dependencies]\ncore.workspace = true\n" } else { "" })).unwrap();
                fs::write(
                    fixture.root.join(name).join("src/lib.rs"),
                    "pub fn example() {}\n",
                )
                .unwrap();
            }
        } else {
            fs::create_dir_all(fixture.root.join("src")).unwrap();
            fs::write(
                fixture.root.join("Cargo.toml"),
                "[package]\nname = \"consumer\"\nversion = \"1.2.3\"\nedition = \"2024\"\n",
            )
            .unwrap();
            fs::write(fixture.root.join("src/lib.rs"), "pub fn example() {}\n").unwrap();
        }
        run(&fixture.root, "cargo", &["generate-lockfile", "--offline"]);
        fixture.commit("chore: initialize consumer");
        fixture.git(&["tag", "v1.2.3"]);
        fixture.git(&[
            "init",
            &object_format_arg,
            "--bare",
            fixture.remote.to_str().unwrap(),
        ]);
        fixture.git(&["remote", "add", "origin", fixture.remote.to_str().unwrap()]);
        fixture.git(&["push", "origin", branch, "--tags"]);
        fs::create_dir_all(fixture.directory.path().join("bin")).unwrap();
        let mock = fixture.directory.path().join("bin/gh");
        let bash = run(&fixture.root, "bash", &["-c", "command -v bash"]);
        fs::write(
            &mock,
            include_str!("fixtures/rust-gh.bash").replacen(
                "#!/usr/bin/env bash",
                &format!("#!{bash}"),
                1,
            ),
        )
        .unwrap();
        fs::set_permissions(mock, fs::Permissions::from_mode(0o755)).unwrap();
        fixture.reply("repository.json", json!({"default_branch":branch}));
        fixture.reply("workflow-runs.json", json!({"workflow_runs":[]}));
        fixture.reply("run.json", json!({"workflow_id":88}));
        for file in ["open.json", "closed.json", "releases.json", "assets.json"] {
            fixture.reply(file, json!([]));
        }
        fs::write(fixture.directory.path().join("writes"), "").unwrap();
        fixture
    }

    fn git(&self, args: &[&str]) -> String {
        run(&self.root, "git", args)
    }
    fn commit(&self, message: &str) -> String {
        self.git(&["add", "."]);
        self.git(&["commit", "--allow-empty", "-m", message]);
        self.git(&["rev-parse", "HEAD"])
    }
    fn change(&self, message: &str) -> String {
        self.git(&["checkout", &self.branch]);
        let sha = self.commit(message);
        self.git(&["push", "origin", &self.branch]);
        sha
    }
    fn reply(&self, path: &str, value: Value) {
        fs::write(
            self.directory.path().join(path),
            serde_json::to_vec(&value).unwrap(),
        )
        .unwrap();
    }
    fn read(&self, path: &str) -> Value {
        serde_json::from_slice(&fs::read(self.directory.path().join(path)).unwrap()).unwrap()
    }
    fn invoke(&self, command: &str, commit: &str) -> std::process::Output {
        self.invocation(command, commit, false).output().unwrap()
    }
    fn invocation(&self, command: &str, commit: &str, bootstrap: bool) -> Command {
        self.git(&["checkout", "--detach", commit]);
        let mut paths = std::iter::once(self.directory.path().join("bin"))
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap()))
            .collect::<Vec<_>>();
        let boundary = self.directory.path().join("runner-path-boundary");
        if bootstrap {
            paths.push(boundary.clone());
            paths.push(self.directory.path().join("ambient-runner-tools"));
        }
        let action_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../composite/release-rust")
            .canonicalize()
            .unwrap();
        let mut cli = if bootstrap {
            let mut cli = Command::new("bash");
            cli.arg(action_root.join("scripts/release.sh"));
            cli.env("RELEASE_ACTION_ROOT", action_root)
                .env("RELEASE_COMMAND", command)
                .env("RELEASE_COMMIT", commit)
                .env("RELEASE_PATH_BOUNDARY", boundary)
                .env("RUNNER_TEMP", self.directory.path());
            cli
        } else {
            let mut cli = Command::new(env!("CARGO_BIN_EXE_actions-release"));
            cli.args(["rust", command, "--commit", commit]);
            cli
        };
        if command == "publish" && !bootstrap {
            cli.args([
                "--artifact-run-id",
                "77",
                "--manifest-artifact",
                "release-manifest",
            ]);
        }
        cli.current_dir(&self.root)
            .env("PATH", std::env::join_paths(paths).unwrap())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GITHUB_ACTIONS", "true")
            .env("GITHUB_EVENT_NAME", "push")
            .env("GITHUB_SHA", commit)
            .env("GITHUB_RUN_ID", "77")
            .env("GITHUB_REF", format!("refs/heads/{}", self.branch))
            .env("GITHUB_REPOSITORY", "owner/consumer")
            .env("GH_TOKEN", "fixture-write-token")
            .env("GH_READ_TOKEN", "fixture-read-token")
            .env("RELEASE_FIXTURE", self.directory.path())
            .env("RELEASE_REMOTE", &self.remote)
            .env(
                "DEVENV_RESULT_FILE",
                self.directory.path().join("result.json"),
            )
            .env("GITHUB_STEP_SUMMARY", self.directory.path().join("summary"));
        cli
    }
    fn success(&self, command: &str, commit: &str) -> Value {
        let output = self.invoke(command, commit);
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        self.read("result.json")
    }
    fn merge(&self) -> String {
        let mut pr = self.read("open.json")[0].clone();
        let mut closed = self.read("closed.json").as_array().unwrap().clone();
        let number = pr["number"].as_u64().unwrap();
        let head = pr["head"]["sha"].as_str().unwrap().to_owned();
        self.git(&["checkout", &self.branch]);
        self.git(&["merge", "--squash", &head]);
        let commit = self.commit(pr["title"].as_str().unwrap());
        self.git(&["push", "origin", &self.branch]);
        self.git(&[
            "--git-dir",
            self.remote.to_str().unwrap(),
            "update-ref",
            &format!("refs/pull/{number}/head"),
            &head,
        ]);
        pr["merged_at"] = json!(format!("2026-09-27T12:{:02}:00Z", closed.len()));
        pr["merge_commit_sha"] = json!(commit);
        closed.push(pr.clone());
        self.reply("closed.json", json!(closed));
        self.reply(&format!("commit-{commit}.json"), json!([pr]));
        self.reply("open.json", json!([]));
        commit
    }
    fn artifacts(&self, commit: &str) {
        let root = self.directory.path().join("artifacts");
        fs::create_dir_all(root.join("release-manifest")).unwrap();
        fs::create_dir_all(root.join("binary")).unwrap();
        fs::write(root.join("binary/consumer"), "hello\n").unwrap();
        fs::write(
            root.join("binary/consumer.sha256"),
            "5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03  consumer\n",
        )
        .unwrap();
        let manifest = json!({"schema":1,"version":"1.2.4","tag":"v1.2.4","commit_sha":commit,
            "assets":[{"artifact":"binary","files":["consumer","consumer.sha256"]}],"reference_artifacts":[]});
        fs::write(
            root.join("release-manifest/release-manifest.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        self.reply("artifacts.json", json!({"artifacts":[{"name":"release-manifest","expired":false},{"name":"binary","expired":false}]}));
        self.reply("run.json", json!({"workflow_id":88,"head_sha":commit,"head_branch":self.branch,"head_repository":{"full_name":"owner/consumer"},"event":"push","status":"in_progress"}));
    }
}

#[test]
fn automatic_refresh_keeps_one_pending_version_and_requires_fresh_approval() {
    let fixture = Fixture::new("main", true);
    let first = fixture.change("fix: prepare original release");
    fixture.success("prepare", &first);
    let pending = fixture.merge();
    fixture.git(&["checkout", "main"]);
    fs::write(
        fixture.root.join("cli/src/lib.rs"),
        "pub fn corrected() {}\n",
    )
    .unwrap();
    let corrected = fixture.change("fix: correct application source");
    fixture.reply(
        "workflow-runs.json",
        json!({"workflow_runs":[
            {"head_sha":first, "event":"push", "html_url":"https://example.invalid/runs/unrelated"},
            {"head_sha":pending, "event":"push", "html_url":"https://example.invalid/runs/77"}
        ]}),
    );
    let wait_output = fixture
        .invocation("candidate", &corrected, false)
        .args(["--pending-release-policy", "wait"])
        .output()
        .unwrap();
    assert!(
        wait_output.status.success(),
        "{}",
        String::from_utf8_lossy(&wait_output.stderr)
    );
    let waiting = fixture.read("result.json");
    assert_eq!(waiting["decision"], "pending-release");
    assert_eq!(waiting["pending-commit-sha"], pending);
    assert_eq!(waiting["pending-version"], "1.2.4");
    assert_eq!(
        waiting["pending-run-url"],
        "https://example.invalid/runs/77"
    );
    assert_eq!(waiting["prepare-ready"], "false");
    let summary = fs::read_to_string(fixture.directory.path().join("summary")).unwrap();
    assert!(summary.contains("recover-pending: true"));
    assert!(summary.contains("https://example.invalid/runs/77"));

    let refresh = |operation: &str, commit: &str| fixture.success(operation, commit);
    let candidate = refresh("candidate", &corrected);
    assert_eq!(candidate["decision"], "refresh-unpublished");
    assert_eq!(candidate["prepare-ready"], "true");
    assert_eq!(candidate["release-ready"], "false");
    assert_eq!(refresh("prepare", &corrected)["version"], "1.2.4");
    let prepared = fixture.read("open.json")[0].clone();
    let writes = fs::read(fixture.directory.path().join("writes")).unwrap();
    refresh("prepare", &corrected);
    assert_eq!(
        fs::read(fixture.directory.path().join("writes")).unwrap(),
        writes
    );
    assert_eq!(fixture.read("open.json")[0]["head"], prepared["head"]);

    let later = fixture.change("fix: include another correction");
    assert_eq!(refresh("prepare", &corrected)["prepare-ready"], "false");
    assert_eq!(refresh("prepare", &later)["version"], "1.2.4");
    assert_eq!(fixture.read("open.json").as_array().unwrap().len(), 1);
    assert_eq!(fixture.read("releases.json"), json!([]));
    let approved = fixture.merge();
    assert_eq!(
        fixture.success("candidate", &approved)["decision"],
        "release"
    );
    assert_eq!(
        fixture.success("candidate", &pending)["decision"],
        "superseded"
    );
    let writes = fs::read(fixture.directory.path().join("writes")).unwrap();
    assert!(!fixture.invoke("publish", &pending).status.success());
    assert_eq!(
        fs::read(fixture.directory.path().join("writes")).unwrap(),
        writes
    );
    fixture.artifacts(&approved);
    fixture.success("publish", &approved);
    assert_eq!(fixture.git(&["rev-parse", "v1.2.4"]), approved);
    let next = fixture.change("fix: resume releases");
    assert_eq!(refresh("candidate", &next)["decision"], "prepare");
    assert_eq!(refresh("prepare", &next)["version"], "1.2.5");
}

#[test]
fn automatic_refresh_supports_workflow_only_corrections_without_a_version_bump() {
    let fixture = Fixture::new("main", false);
    fs::write(
        fixture.root.join(".convco"),
        r#"---
types:
  - type: fix
    increment: Patch
    section: Fixes
    hidden: false
  - type: chore
    increment: None
    section: Other
    hidden: true
"#,
    )
    .unwrap();
    let first = fixture.change("fix: prepare original release");
    fixture.success("prepare", &first);
    let pending = fixture.merge();
    fixture.git(&["checkout", "main"]);
    fs::write(fixture.root.join("release-config"), "corrected packaging\n").unwrap();
    let corrected = fixture.change("chore(ci): repair release packaging");
    let output = fixture
        .invocation("prepare", &corrected, false)
        .args(["--pending-release-policy", "refresh-unpublished"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fixture.read("result.json")["version"], "1.2.4");
    let head = fixture.read("open.json")[0]["head"]["sha"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        fixture.git(&["diff", "--name-only", &corrected, &head]),
        "CHANGELOG.md"
    );
    assert_eq!(fixture.git(&["rev-parse", &format!("{head}^")]), corrected);
    assert_eq!(
        fixture.git(&["show", &format!("{head}:release-config")]),
        "corrected packaging"
    );
    let writes = fs::read(fixture.directory.path().join("writes")).unwrap();
    let output = fixture
        .invocation("prepare", &corrected, false)
        .args(["--pending-release-policy", "refresh-unpublished"])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(fixture.read("open.json")[0]["head"]["sha"], head);
    assert_eq!(
        fs::read(fixture.directory.path().join("writes")).unwrap(),
        writes
    );
    let approved = fixture.merge();
    assert_eq!(
        fixture.success("candidate", &approved)["release-ready"],
        "true"
    );
    assert_eq!(
        fixture.success("candidate", &pending)["decision"],
        "superseded"
    );
}

#[test]
fn automatic_refresh_waits_for_tags_and_unrelated_drafts_including_private_drafts() {
    for condition in ["tag", "draft", "private-draft"] {
        let fixture = Fixture::new("main", false);
        let first = fixture.change("fix: prepare release");
        fixture.success("prepare", &first);
        let pending = fixture.merge();
        let corrected = fixture.change("fix: correct source");
        if condition == "tag" {
            fixture.git(&["tag", "v1.2.4", &pending]);
            fixture.git(&["push", "origin", "v1.2.4"]);
        } else {
            fixture.reply(
                if condition == "private-draft" {
                    "private-releases.json"
                } else {
                    "releases.json"
                },
                json!([{"tag_name":"v1.2.4", "draft":true, "target_commitish":"a".repeat(40)}]),
            );
        }
        let writes = fs::read(fixture.directory.path().join("writes")).unwrap();
        let output = fixture.invoke("prepare", &corrected);
        assert!(
            output.status.success(),
            "{condition}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(fixture.read("result.json")["decision"], "pending-release");
        assert_eq!(fixture.read("result.json")["prepare-ready"], "false");
        assert_eq!(
            fs::read(fixture.directory.path().join("writes")).unwrap(),
            writes
        );
        assert_eq!(fixture.read("open.json"), json!([]));
    }
}

#[test]
fn pending_recovery_selects_original_source_and_recovers_interrupted_publication() {
    let (fixture, approved) = Fixture::ready();
    fs::write(fixture.directory.path().join("fail-upload"), "").unwrap();
    assert!(!fixture.invoke("publish", &approved).status.success());
    fs::remove_file(fixture.directory.path().join("fail-upload")).unwrap();
    let trigger = fixture.change("fix: repair workflow orchestration");
    let output = fixture
        .invocation("candidate", &trigger, true)
        .env("RELEASE_RECOVER_PENDING", "true")
        .env("GITHUB_EVENT_NAME", "workflow_dispatch")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let candidate = fixture.read("result.json");
    assert_eq!(candidate["commit-sha"], approved);
    assert_eq!(candidate["recovery"], "true");
    assert_eq!(candidate["pending-commit-sha"], approved);
    assert_eq!(candidate["release-ready"], "true");
    let mut run = fixture.read("run.json");
    run["head_sha"] = json!(&trigger);
    run["event"] = json!("workflow_dispatch");
    fixture.reply("run.json", run);
    let output = fixture
        .invocation("publish", &approved, false)
        .arg("--recovery")
        .env("GITHUB_SHA", &trigger)
        .env("GITHUB_EVENT_NAME", "workflow_dispatch")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fixture.git(&["rev-parse", "v1.2.4"]), approved);
    let output = fixture
        .invocation("candidate", &trigger, false)
        .arg("--recover-pending")
        .env("GITHUB_EVENT_NAME", "workflow_dispatch")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        fixture.read("result.json")["decision"],
        "no-pending-release"
    );
    assert_eq!(fixture.read("result.json")["prepare-ready"], "false");
}

#[test]
fn pending_recovery_and_unknown_policies_reject_invalid_requests_without_writes() {
    let (fixture, _) = Fixture::ready();
    let trigger = fixture.change("fix: newer workflow");
    let writes = fs::read(fixture.directory.path().join("writes")).unwrap();
    for args in [
        vec!["--recover-pending"],
        vec!["--pending-release-policy", "ignore"],
        vec!["--recover-pending", "--recovery"],
    ] {
        let output = fixture
            .invocation("candidate", &trigger, false)
            .args(args)
            .output()
            .unwrap();
        assert!(!output.status.success());
        assert_eq!(
            fs::read(fixture.directory.path().join("writes")).unwrap(),
            writes
        );
        assert_eq!(fixture.git(&["rev-parse", "HEAD"]), trigger);
    }
}

#[test]
fn manual_replacement_prepares_pending_version_from_corrected_source() {
    let fixture = Fixture::new("trunk", true);
    let first = fixture.change("fix: prepare the original release");
    fixture.success("prepare", &first);
    let pending = fixture.merge();
    fixture.git(&["checkout", "trunk"]);
    fs::write(
        fixture.root.join("cli/src/lib.rs"),
        "pub fn corrected() {}\n",
    )
    .unwrap();
    let manifest = fs::read_to_string(fixture.root.join("Cargo.toml")).unwrap();
    fs::write(
        fixture.root.join("Cargo.toml"),
        manifest.replace("1.2.4", "1.2.5"),
    )
    .unwrap();
    run(&fixture.root, "cargo", &["generate-lockfile", "--offline"]);
    let corrected = fixture.change("fix: correct the unpublished application");
    let wait_output = fixture
        .invocation("candidate", &corrected, false)
        .args(["--pending-release-policy", "wait"])
        .output()
        .unwrap();
    assert!(wait_output.status.success());
    assert_eq!(fixture.read("result.json")["prepare-ready"], "false");

    for operation in ["candidate", "prepare"] {
        let output = fixture
            .invocation(operation, &corrected, false)
            .args(["--replace-unpublished", &pending])
            .env("GITHUB_EVENT_NAME", "workflow_dispatch")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(fixture.read("result.json")["version"], "1.2.4");
    }
    let replacement = fixture.read("open.json")[0].clone();
    let head = replacement["head"]["sha"].as_str().unwrap();
    assert_eq!(fixture.git(&["rev-parse", &format!("{head}^")]), corrected);
    assert_eq!(
        fixture.git(&["show", &format!("{head}:cli/src/lib.rs")]),
        "pub fn corrected() {}"
    );
    assert!(replacement["body"].as_str().unwrap().contains(&pending));
    assert_eq!(fixture.git(&["tag", "--list", "v1.2.4"]), "");
    assert_eq!(fixture.read("releases.json"), json!([]));
    assert_eq!(fixture.read("closed.json")[0]["merge_commit_sha"], pending);
}

#[test]
fn untagged_replacement_requires_fresh_approval_and_rejects_old_source() {
    let fixture = Fixture::new("trunk", false);
    fixture.git(&["tag", "-d", "v1.2.3"]);
    fixture.git(&["push", "origin", ":refs/tags/v1.2.3"]);
    let first = fixture.change("fix: prepare the original untagged release");
    assert_eq!(fixture.success("prepare", &first)["version"], "1.2.3");
    let pending = fixture.merge();
    fixture.git(&["checkout", "trunk"]);
    fs::write(fixture.root.join("src/lib.rs"), "pub fn corrected() {}\n").unwrap();
    let manifest = fs::read_to_string(fixture.root.join("Cargo.toml")).unwrap();
    fs::write(
        fixture.root.join("Cargo.toml"),
        manifest.replace("1.2.3", "1.2.4"),
    )
    .unwrap();
    run(&fixture.root, "cargo", &["generate-lockfile", "--offline"]);
    let corrected = fixture.change("fix: repair application source before publication");
    let output = fixture
        .invocation("prepare", &corrected, false)
        .args(["--replace-unpublished", &pending])
        .env("GITHUB_EVENT_NAME", "workflow_dispatch")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        fixture.success("candidate", &corrected)["release-ready"],
        "false"
    );
    let approved = fixture.merge();
    assert_eq!(
        fixture.success("candidate", &approved)["release-ready"],
        "true"
    );
    assert_eq!(
        fixture.success("candidate", &pending)["release-ready"],
        "false"
    );
    let writes = fs::read(fixture.directory.path().join("writes")).unwrap();
    let rejected = fixture.invoke("publish", &pending);
    assert!(!rejected.status.success());
    assert!(String::from_utf8_lossy(&rejected.stderr).contains("latest approved managed release"));
    assert_eq!(
        fs::read(fixture.directory.path().join("writes")).unwrap(),
        writes
    );
    fixture.artifacts(&approved);
    let artifact = fixture
        .directory
        .path()
        .join("artifacts/release-manifest/release-manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&artifact).unwrap()).unwrap();
    manifest["version"] = json!("1.2.3");
    manifest["tag"] = json!("v1.2.3");
    fs::write(artifact, serde_json::to_vec(&manifest).unwrap()).unwrap();
    assert_eq!(fixture.success("publish", &approved)["tag"], "v1.2.3");
    assert_eq!(fixture.git(&["rev-parse", "v1.2.3"]), approved);
    assert_eq!(fixture.read("closed.json").as_array().unwrap().len(), 2);
    let next = fixture.change("fix: resume ordinary releases");
    assert_eq!(fixture.success("candidate", &next)["prepare-ready"], "true");
    assert_eq!(fixture.success("prepare", &next)["version"], "1.2.4");
    assert!(
        !fixture.read("open.json")[0]["body"]
            .as_str()
            .unwrap()
            .contains(":replacement:v1:")
    );
}

#[test]
fn bundled_action_forwards_manual_candidate_replacement() {
    let fixture = Fixture::new("trunk", false);
    let first = fixture.change("fix: prepare the original release");
    fixture.success("prepare", &first);
    let pending = fixture.merge();
    let corrected = fixture.change("fix: correct the application");
    let output = fixture
        .invocation("candidate", &corrected, true)
        .env("RELEASE_REPLACE_UNPUBLISHED", pending)
        .env("GITHUB_EVENT_NAME", "workflow_dispatch")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fixture.read("result.json")["prepare-ready"], "true");
    assert_eq!(fixture.read("result.json")["release-ready"], "false");
}

#[test]
fn replacement_rejects_automatic_stale_tagged_or_draft_sources_without_writes() {
    for condition in ["automatic", "stale", "tagged", "draft"] {
        let fixture = Fixture::new("trunk", false);
        let first = fixture.change("fix: prepare pending release");
        fixture.success("prepare", &first);
        let pending = fixture.merge();
        let corrected = fixture.change("fix: correct application source");
        if condition == "tagged" {
            fixture.git(&["tag", "v1.2.4", &pending]);
            fixture.git(&["push", "origin", "v1.2.4"]);
        }
        if condition == "draft" {
            fixture.reply("releases.json", json!([{"tag_name":"v1.2.4", "draft":true, "prerelease":false, "target_commitish":"a".repeat(40)}]));
        }
        let writes = fs::read(fixture.directory.path().join("writes")).unwrap();
        let output = fixture
            .invocation("prepare", &corrected, false)
            .args([
                "--replace-unpublished",
                if condition == "stale" {
                    &first
                } else {
                    &pending
                },
            ])
            .env(
                "GITHUB_EVENT_NAME",
                if condition == "automatic" {
                    "push"
                } else {
                    "workflow_dispatch"
                },
            )
            .output()
            .unwrap();
        assert!(!output.status.success(), "accepted {condition}");
        let error = String::from_utf8_lossy(&output.stderr);
        let expected = match condition {
            "automatic" => "manual default-branch dispatch",
            "stale" => "exact pending managed release",
            "tagged" => "tagged releases cannot be replaced",
            _ => "existing releases or drafts",
        };
        assert!(error.contains(expected), "{condition}: {error}");
        assert_eq!(
            fs::read(fixture.directory.path().join("writes")).unwrap(),
            writes
        );
        assert_eq!(fixture.read("open.json"), json!([]));
    }
}

#[test]
fn replacement_checks_drafts_with_the_preparation_write_credentials() {
    let fixture = Fixture::new("trunk", false);
    let first = fixture.change("fix: prepare pending release");
    fixture.success("prepare", &first);
    let pending = fixture.merge();
    let corrected = fixture.change("fix: correct unpublished application");
    fixture.reply(
        "private-releases.json",
        json!([{
            "tag_name":"v1.2.4", "draft":true, "prerelease":false,
            "target_commitish":"a".repeat(40),
        }]),
    );
    let writes = fs::read(fixture.directory.path().join("writes")).unwrap();
    let output = fixture
        .invocation("prepare", &corrected, false)
        .args(["--replace-unpublished", &pending])
        .env("GITHUB_EVENT_NAME", "workflow_dispatch")
        .output()
        .unwrap();
    assert!(
        !output.status.success(),
        "read-only release listing hid an existing draft"
    );
    assert!(String::from_utf8_lossy(&output.stderr).contains("existing releases or drafts"));
    assert_eq!(
        fs::read(fixture.directory.path().join("writes")).unwrap(),
        writes
    );
    assert_eq!(fixture.read("open.json"), json!([]));
}

#[test]
fn ordinary_merges_refresh_one_pr_and_publish_only_after_the_human_merge() {
    let fixture = Fixture::new("main", false);
    let first = fixture.change("fix: correct the consumer");
    assert_eq!(
        fixture.success("candidate", &first)["prepare-ready"],
        "true"
    );
    assert_eq!(fixture.success("prepare", &first)["version"], "1.2.4");
    assert_eq!(
        fixture.read("payload.json"),
        json!({
            "head": "release/next",
            "base": "main",
            "title": "chore(release): v1.2.4",
            "body": fixture.read("open.json")[0]["body"],
        })
    );
    let created_writes = fs::read(fixture.directory.path().join("writes")).unwrap();
    assert_eq!(fixture.success("prepare", &first)["version"], "1.2.4");
    assert_eq!(
        fs::read(fixture.directory.path().join("writes")).unwrap(),
        created_writes
    );
    let later = fixture.change("fix: handle another case");
    assert_eq!(fixture.success("prepare", &later)["version"], "1.2.4");
    assert_eq!(
        fixture.read("payload.json"),
        json!({
            "title": "chore(release): v1.2.4",
            "body": fixture.read("open.json")[0]["body"],
        })
    );
    assert_eq!(fixture.read("open.json").as_array().unwrap().len(), 1);
    let head = fixture.read("open.json")[0]["head"]["sha"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(fixture.git(&["rev-parse", &format!("{head}^")]), later);
    let merged = fixture.merge();
    let candidate = fixture.success("candidate", &merged);
    assert_eq!(candidate["prepare-ready"], "false");
    assert_eq!(candidate["release-ready"], "true");
    fixture.artifacts(&merged);
    assert_eq!(fixture.success("publish", &merged)["tag"], "v1.2.4");
    assert_eq!(fixture.git(&["rev-parse", "v1.2.4"]), merged);
    assert_eq!(fixture.read("releases.json")[0]["draft"], false);
    assert_eq!(fixture.read("assets.json").as_array().unwrap().len(), 2);
    assert_eq!(
        fixture.success("candidate", &merged)["release-ready"],
        "false"
    );
    let before = fs::read(fixture.directory.path().join("writes")).unwrap();
    fixture.success("publish", &merged);
    assert_eq!(
        fs::read(fixture.directory.path().join("writes")).unwrap(),
        before
    );
}

#[test]
fn workspace_bump_updates_internal_requirements_and_lockfile() {
    let fixture = Fixture::new("master", true);
    let commit = fixture.change("feat: add a new API");
    assert_eq!(fixture.success("prepare", &commit)["version"], "1.3.0");
    let manifest = fs::read_to_string(fixture.root.join("Cargo.toml")).unwrap();
    assert!(manifest.contains("version = \"1.3.0\" }"));
    let lock = fs::read_to_string(fixture.root.join("Cargo.lock")).unwrap();
    assert_eq!(lock.matches("version = \"1.3.0\"").count(), 2);
    let merged = fixture.merge();
    assert_eq!(
        fixture.success("candidate", &merged)["release-ready"],
        "true"
    );
}

#[test]
fn chores_do_not_open_a_release_pr() {
    let fixture = Fixture::new("trunk", false);
    let commit = fixture.change("chore(deps): update tools");
    assert!(
        fixture.success("prepare", &commit)["reason"]
            .as_str()
            .unwrap()
            .contains("No version bump")
    );
    assert!(fixture.read("open.json").as_array().unwrap().is_empty());
}

#[test]
fn interrupted_publication_keeps_a_draft_and_blocks_another_release() {
    let fixture = Fixture::new("main", false);
    let commit = fixture.change("fix: correct the consumer");
    fixture.success("prepare", &commit);
    let merged = fixture.merge();
    fixture.artifacts(&merged);
    fs::write(fixture.directory.path().join("fail-upload"), "").unwrap();
    assert!(!fixture.invoke("publish", &merged).status.success());
    assert_eq!(fixture.read("releases.json")[0]["draft"], true);
    assert_eq!(fixture.read("assets.json")[0]["state"], "starter");
    let later = fixture.change("feat: start the next release");
    let waiting = fixture
        .invocation("candidate", &later, false)
        .args(["--pending-release-policy", "wait"])
        .output()
        .unwrap();
    assert!(waiting.status.success());
    assert_eq!(fixture.read("result.json")["prepare-ready"], "false");
    fs::remove_file(fixture.directory.path().join("fail-upload")).unwrap();
    fixture.success("publish", &merged);
    assert_eq!(
        fixture.success("candidate", &later)["prepare-ready"],
        "true"
    );
}

impl Fixture {
    fn ready() -> (Self, String) {
        let fixture = Self::new("main", false);
        let commit = fixture.change("fix: correct the consumer");
        fixture.success("prepare", &commit);
        let merged = fixture.merge();
        fixture.artifacts(&merged);
        (fixture, merged)
    }

    fn manifest(&self) -> Value {
        self.read("artifacts/release-manifest/release-manifest.json")
    }

    fn reject_publication(&self, commit: &str, expected: &str) {
        let before = fs::read(self.directory.path().join("writes")).unwrap();
        let result = self.invoke("publish", commit);
        assert!(
            !result.status.success(),
            "unexpected success for {expected}"
        );
        assert!(
            String::from_utf8_lossy(&result.stderr).contains(expected),
            "expected {expected}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        assert_eq!(
            fs::read(self.directory.path().join("writes")).unwrap(),
            before,
            "invalid publication caused a mutation"
        );
    }
}

#[test]
fn incomplete_or_untrusted_artifacts_cannot_create_a_draft() {
    for scenario in [
        "missing",
        "expired",
        "fork",
        "commit",
        "pr",
        "manifest",
        "duplicate",
        "traversal",
        "symlink",
        "checksum",
        "unknown",
    ] {
        let (fixture, commit) = Fixture::ready();
        let mut manifest = fixture.manifest();
        let expected = match scenario {
            "missing" => {
                fixture.reply(
                    "artifacts.json",
                    json!({"artifacts":[{"name":"release-manifest","expired":false}]}),
                );
                "missing or expired"
            }
            "expired" => {
                let mut artifacts = fixture.read("artifacts.json");
                artifacts["artifacts"][1]["expired"] = json!(true);
                fixture.reply("artifacts.json", artifacts);
                "missing or expired"
            }
            "fork" | "commit" | "pr" => {
                let mut run = fixture.read("run.json");
                match scenario {
                    "fork" => run["head_repository"]["full_name"] = json!("fork/consumer"),
                    "commit" => run["head_sha"] = json!("a".repeat(40)),
                    _ => run["event"] = json!("pull_request"),
                }
                fixture.reply("run.json", run);
                "artifacts must come from"
            }
            "manifest" => {
                manifest["version"] = json!("99.0.0");
                "manifest identity differs"
            }
            "duplicate" => {
                manifest["assets"][0]["files"] = json!(["consumer", "consumer"]);
                "duplicate release asset"
            }
            "traversal" => {
                manifest["assets"][0]["files"] = json!(["../consumer"]);
                "without traversal"
            }
            "symlink" => {
                let file = fixture.directory.path().join("artifacts/binary/consumer");
                fs::remove_file(&file).unwrap();
                std::os::unix::fs::symlink(fixture.root.join("Cargo.toml"), file).unwrap();
                "symlinks are not allowed"
            }
            "checksum" => {
                fs::write(
                    fixture.directory.path().join("artifacts/binary/consumer"),
                    "corrupt\n",
                )
                .unwrap();
                "checksum mismatch"
            }
            _ => {
                manifest["run"] = json!("unexpected shell hook");
                "unknown field"
            }
        };
        fixture.reply("artifacts/release-manifest/release-manifest.json", manifest);
        fixture.reject_publication(&commit, expected);
    }
}

#[test]
fn explicit_empty_assets_and_image_references_publish_without_build_assumptions() {
    let (fixture, commit) = Fixture::ready();
    let mut manifest = fixture.manifest();
    manifest["assets"] = json!([]);
    manifest["reference_artifacts"] = json!([{"artifact":"images","file":"references.json"}]);
    fixture.reply("artifacts/release-manifest/release-manifest.json", manifest);
    fs::create_dir_all(fixture.directory.path().join("artifacts/images")).unwrap();
    fixture.reply("artifacts/images/references.json", json!({"schema":1,"version":"1.2.4","commit_sha":commit,
        "references":[{"name":"Container Image", "url":"https://example.invalid/packages/app", "reference":"registry.example.invalid/app:v1.2.4", "digest":format!("sha256:{}", "b".repeat(64))}]}));
    let mut artifacts = fixture.read("artifacts.json");
    artifacts["artifacts"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"images","expired":false}));
    fixture.reply("artifacts.json", artifacts);
    fixture.success("publish", &commit);
    assert!(fixture.read("assets.json").as_array().unwrap().is_empty());
    let release = fixture.read("releases.json");
    assert!(
        release[0]["body"]
            .as_str()
            .unwrap()
            .contains("registry.example.invalid/app:v1.2.4")
    );
    assert!(
        release[0]["body"]
            .as_str()
            .unwrap()
            .contains("correct the consumer")
    );
}

#[test]
fn existing_version_tags_and_drafts_cannot_redirect_publication() {
    let (fixture, commit) = Fixture::ready();
    fixture.git(&["tag", "v1.2.4", "v1.2.3"]);
    fixture.git(&["push", "origin", "refs/tags/v1.2.4"]);
    fixture.reject_publication(&commit, "immutable version tag");
    let (fixture, commit) = Fixture::ready();
    fixture.reply("releases.json", json!([{"id":9,"tag_name":"v1.2.4", "draft":true, "prerelease":false, "target_commitish":"a".repeat(40)}]));
    fixture.reject_publication(&commit, "existing draft targets another commit");
}

#[test]
fn first_release_uses_root_cargo_version_and_api_failure_is_not_absence() {
    let fixture = Fixture::new("main", false);
    fixture.git(&["tag", "--delete", "v1.2.3"]);
    fixture.git(&["push", "origin", ":refs/tags/v1.2.3"]);
    let commit = fixture.change("chore: initialize releases");
    assert_eq!(fixture.success("prepare", &commit)["version"], "1.2.3");
    let merged = fixture.merge();
    assert_eq!(
        fixture.success("candidate", &merged)["release-ready"],
        "true"
    );
    fs::write(fixture.directory.path().join("fail-api"), "").unwrap();
    fixture.reject_publication(
        &merged,
        "GitHub GET repos/owner/consumer failed: gh failed: fixture transport failure",
    );
}

#[test]
fn consumer_releases_support_convco_with_and_without_scheme_selection() {
    for modern in [false, true] {
        let fixture = Fixture::new("main", true);
        let real = run(&fixture.root, "bash", &["-c", "command -v convco"]);
        let bash = run(&fixture.root, "bash", &["-c", "command -v bash"]);
        let mock = fixture.directory.path().join("bin/convco");
        fs::write(
            &mock,
            format!(
                r#"#!{bash}
set -euo pipefail
test -z "${{CONVCO_VERSION_SCHEME:-}}"
if [[ ${{2:-}} == --help ]]; then
  if [[ {modern} == true ]]; then echo '--version-scheme <SCHEME>'; else echo 'SemVer only'; fi
  exit 0
fi
found=false
args=()
while [[ $# -gt 0 ]]; do
  if [[ $1 == --version-scheme ]]; then
    test "$2" = semver
    found=true
    shift 2
  else
    args+=("$1")
    shift
  fi
done
test "$found" = {modern}
printf '%s\n' "${{args[0]}}" >> "$RELEASE_FIXTURE/convco-calls"
exec '{real}' "${{args[@]}}"
"#
            ),
        )
        .unwrap();
        fs::set_permissions(&mock, fs::Permissions::from_mode(0o755)).unwrap();
        let commit = fixture.change("fix: verify declared Convco compatibility");
        let output = fixture
            .invocation("prepare", &commit, false)
            .env("CONVCO_VERSION_SCHEME", "calver")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(fixture.read("result.json")["version"], "1.2.4");
        let calls = fs::read_to_string(fixture.directory.path().join("convco-calls")).unwrap();
        assert!(calls.lines().any(|operation| operation == "version"));
        assert!(calls.lines().any(|operation| operation == "changelog"));
        let merged = fixture.merge();
        assert_eq!(
            fixture.success("candidate", &merged)["release-ready"],
            "true"
        );
    }
}

#[test]
fn failed_convco_capability_probe_does_not_prepare_a_release() {
    let fixture = Fixture::new("main", false);
    let bash = run(&fixture.root, "bash", &["-c", "command -v bash"]);
    let mock = fixture.directory.path().join("bin/convco");
    fs::write(
        &mock,
        format!("#!{bash}\necho 'Convco help failed' >&2\nexit 7\n"),
    )
    .unwrap();
    fs::set_permissions(mock, fs::Permissions::from_mode(0o755)).unwrap();
    let commit = fixture.change("fix: verify failed Convco discovery");
    let output = fixture.invoke("prepare", &commit);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Convco help failed"));
    assert!(
        fs::read_to_string(fixture.directory.path().join("writes"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn stale_release_pr_is_rejected_for_publication_and_self_heals_by_default() {
    let fixture = Fixture::new("main", false);
    let commit = fixture.change("fix: correct the consumer");
    fixture.success("prepare", &commit);
    fixture.change("docs: advance the base before release merge");
    let merged = fixture.merge();
    let wait_output = fixture
        .invocation("candidate", &merged, false)
        .args(["--pending-release-policy", "wait"])
        .output()
        .unwrap();
    assert!(!wait_output.status.success());
    assert!(String::from_utf8_lossy(&wait_output.stderr).contains("stale release PR"));
    fixture.reject_publication(&merged, "stale release PR");
    let refreshed = fixture.success("candidate", &merged);
    assert_eq!(refreshed["decision"], "refresh-unpublished");
    assert_eq!(refreshed["prepare-ready"], "true");
    assert_eq!(refreshed["release-ready"], "false");
    assert_eq!(fixture.success("prepare", &merged)["version"], "1.2.4");
    let approved = fixture.merge();
    assert_eq!(
        fixture.success("candidate", &approved)["release-ready"],
        "true"
    );
}

#[test]
fn version_updates_preserve_unrelated_workspace_metadata() {
    let fixture = Fixture::new("main", true);
    let path = fixture.root.join("Cargo.toml");
    let manifest = fs::read_to_string(&path).unwrap();
    fs::write(path, format!("{manifest}\n[workspace.metadata.example.dependencies]\ncore = {{ path = \"core\", version = \"1.2.3\" }}\n")).unwrap();
    let commit = fixture.change("feat: add workspace metadata");
    fixture.success("prepare", &commit);
    let edited: toml_edit::DocumentMut = fs::read_to_string(fixture.root.join("Cargo.toml"))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(
        edited["workspace"]["metadata"]["example"]["dependencies"]["core"]["version"].as_str(),
        Some("1.2.3")
    );
}

#[test]
fn bundled_action_bootstrap_runs_from_a_separate_consumer_checkout() {
    let fixture = Fixture::new("main", false);
    fs::create_dir_all(fixture.root.join(".cargo")).unwrap();
    fs::write(
        fixture.root.join(".cargo/config.toml"),
        "[build]\ntarget = \"consumer-only-target\"\n",
    )
    .unwrap();
    let commit = fixture.change("fix: bootstrap example");
    let result = fixture
        .invocation("candidate", &commit, true)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(fixture.read("result.json")["prepare-ready"], "true");
    assert!(!fixture.root.join("target").exists());
    assert!(
        fs::read(fixture.directory.path().join("writes"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn bundled_action_bootstrap_supports_clean_devenv_profiles() {
    let fixture = Fixture::new("main", false);
    let profile = fixture.directory.path().join("profile");
    fs::create_dir_all(profile.join("bin")).unwrap();
    for tool in ["cargo", "rustc", "convco", "git", "gh", "sha256sum"] {
        let path = if tool == "gh" {
            fixture
                .directory
                .path()
                .join("bin/gh")
                .to_string_lossy()
                .into_owned()
        } else {
            run(
                &fixture.root,
                "bash",
                &["-c", &format!("command -v {tool}")],
            )
        };
        std::os::unix::fs::symlink(path, profile.join("bin").join(tool)).unwrap();
    }
    for tool in ["cargo", "rustc", "convco"] {
        let shadow = fixture.directory.path().join("bin").join(tool);
        fs::write(&shadow, "#!/bin/sh\nexit 99\n").unwrap();
        fs::set_permissions(shadow, fs::Permissions::from_mode(0o755)).unwrap();
    }
    let commit = fixture.change("fix: clean environment");
    let result = fixture
        .invocation("candidate", &commit, true)
        .env_remove("RELEASE_PATH_BOUNDARY")
        .env("DEVENV_PROFILE", &profile)
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert_eq!(fixture.read("result.json")["prepare-ready"], "true");
    fs::remove_file(profile.join("bin/convco")).unwrap();
    let missing = fixture
        .invocation("candidate", &commit, true)
        .env_remove("RELEASE_PATH_BOUNDARY")
        .env("DEVENV_PROFILE", &profile)
        .output()
        .unwrap();
    assert!(!missing.status.success());
    assert!(String::from_utf8_lossy(&missing.stdout).contains("Add convco"));
}

#[test]
fn independent_member_versions_and_unmanaged_prs_fail_clearly() {
    let fixture = Fixture::new("main", true);
    let manifest = fixture.root.join("cli/Cargo.toml");
    fs::write(
        &manifest,
        fs::read_to_string(&manifest)
            .unwrap()
            .replace("version.workspace = true", "version = \"1.2.3\""),
    )
    .unwrap();
    let commit = fixture.change("fix: example");
    let result = fixture.invoke("prepare", &commit);
    assert!(!result.status.success());
    assert!(String::from_utf8_lossy(&result.stderr).contains("must inherit version.workspace"));

    let (fixture, commit) = Fixture::ready();
    let mut prs = fixture.read(&format!("commit-{commit}.json"));
    prs[0]["body"] = json!("Not a managed PR");
    fixture.reply(&format!("commit-{commit}.json"), prs);
    fixture.reject_publication(&commit, "not created by this shared release process");
}

#[test]
fn published_release_assets_are_immutable() {
    let (fixture, commit) = Fixture::ready();
    fixture.success("publish", &commit);
    let mut assets = fixture.read("assets.json");
    assets[0]["digest"] = json!(format!("sha256:{}", "0".repeat(64)));
    fixture.reply("assets.json", assets);
    fixture.reject_publication(&commit, "published releases are never modified");
}

#[test]
fn manual_recovery_uses_the_approved_source_with_a_newer_workflow() {
    let fixture = Fixture::new("trunk", false);
    let first = fixture.change("fix: prepare the next release");
    fixture.success("prepare", &first);
    let approved = fixture.merge();
    let trigger = fixture.change("fix: repair the release workflow");
    let invoke = |operation: &str| {
        fixture
            .invocation(operation, &approved, false)
            .arg("--recovery")
            .env("GITHUB_EVENT_NAME", "workflow_dispatch")
            .env("GITHUB_SHA", &trigger)
            .output()
            .unwrap()
    };
    let output = invoke("candidate");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fixture.read("result.json")["commit-sha"], approved);
    assert_eq!(fixture.read("result.json")["release-ready"], "true");
    assert_eq!(fixture.read("result.json")["recovery"], "true");
    fixture.artifacts(&approved);
    let mut run = fixture.read("run.json");
    run["head_sha"] = json!(trigger);
    run["event"] = json!("workflow_dispatch");
    fixture.reply("run.json", run);
    let output = invoke("publish");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fixture.git(&["rev-parse", "v1.2.4"]), approved);
    assert_eq!(fixture.read("releases.json")[0]["draft"], false);
}

#[test]
fn recovery_rejects_unapproved_sources_and_automatic_events_without_writes() {
    let fixture = Fixture::new("main", false);
    let ordinary = fixture.change("fix: ordinary source");
    let trigger = fixture.change("fix: new workflow");
    for event in ["push", "workflow_dispatch"] {
        let output = fixture
            .invocation("candidate", &ordinary, false)
            .arg("--recovery")
            .env("GITHUB_EVENT_NAME", event)
            .env("GITHUB_SHA", &trigger)
            .output()
            .unwrap();
        assert!(!output.status.success());
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            error.contains(if event == "push" {
                "manual"
            } else {
                "merged managed release PR"
            }),
            "{error}"
        );
    }
    assert!(
        fs::read_to_string(fixture.directory.path().join("writes"))
            .unwrap()
            .is_empty()
    );
}

#[test]
fn recovery_artifacts_cannot_change_the_run_or_approved_source() {
    for mutation in ["trigger", "event", "run", "manifest"] {
        let fixture = Fixture::new("trunk", false);
        let first = fixture.change("fix: prepare release");
        fixture.success("prepare", &first);
        let approved = fixture.merge();
        let trigger = fixture.change("fix: repair workflow");
        fixture.artifacts(&approved);
        let mut run = fixture.read("run.json");
        run["head_sha"] = json!(&trigger);
        run["event"] = json!("workflow_dispatch");
        if mutation == "trigger" {
            run["head_sha"] = json!(&approved);
        }
        if mutation == "event" {
            run["event"] = json!("push");
        }
        fixture.reply("run.json", run);
        if mutation == "manifest" {
            let path = fixture
                .directory
                .path()
                .join("artifacts/release-manifest/release-manifest.json");
            let mut manifest: Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            manifest["commit_sha"] = json!(&trigger);
            fs::write(path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        }
        let mut command = fixture.invocation("publish", &approved, false);
        command
            .arg("--recovery")
            .env("GITHUB_SHA", &trigger)
            .env("GITHUB_EVENT_NAME", "workflow_dispatch");
        if mutation == "run" {
            command.env("GITHUB_RUN_ID", "88");
        }
        let before = fs::read(fixture.directory.path().join("writes")).unwrap();
        let output = command.output().unwrap();
        assert!(!output.status.success(), "accepted {mutation}");
        assert_eq!(
            before,
            fs::read(fixture.directory.path().join("writes")).unwrap()
        );
        assert!(fixture.git(&["tag", "--list", "v1.2.4"]).is_empty());
    }
}

#[test]
fn bundled_action_forwards_manual_recovery_to_the_release_tool() {
    let fixture = Fixture::new("trunk", false);
    let first = fixture.change("fix: prepare release");
    fixture.success("prepare", &first);
    let approved = fixture.merge();
    let trigger = fixture.change("fix: newer workflow");
    let output = fixture
        .invocation("candidate", &approved, true)
        .env("RELEASE_RECOVERY", "true")
        .env("GITHUB_EVENT_NAME", "workflow_dispatch")
        .env("GITHUB_SHA", trigger)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(fixture.read("result.json")["release-ready"], "true");
    assert_eq!(fixture.read("result.json")["commit-sha"], approved);
}

#[test]
fn default_policy_recalculates_version_with_convco_after_failed_release() {
    let fixture = Fixture::new("main", true);
    let first = fixture.change("fix: prepare original patch release");
    fixture.success("prepare", &first);
    let pending = fixture.merge();
    let feature = fixture.change("feat: add a new command after failed build");
    let candidate = fixture.success("candidate", &feature);
    assert_eq!(candidate["decision"], "refresh-unpublished");
    assert_eq!(candidate["prepare-ready"], "true");
    assert_eq!(candidate["release-ready"], "false");
    assert_eq!(candidate["version"], "1.3.0");
    assert_eq!(candidate["tag"], "v1.3.0");
    let prepared = fixture.success("prepare", &feature);
    assert_eq!(prepared["version"], "1.3.0");
    assert_eq!(prepared["tag"], "v1.3.0");
    assert!(
        fixture.read("open.json")[0]["body"]
            .as_str()
            .unwrap()
            .contains(&pending)
    );
    let approved = fixture.merge();
    let ready = fixture.success("candidate", &approved);
    assert_eq!(ready["decision"], "release");
    assert_eq!(ready["release-ready"], "true");
    assert_eq!(ready["version"], "1.3.0");
    fixture.artifacts(&approved);
    let manifest_path = fixture
        .directory
        .path()
        .join("artifacts/release-manifest/release-manifest.json");
    let mut manifest: Value = serde_json::from_slice(&fs::read(&manifest_path).unwrap()).unwrap();
    manifest["version"] = json!("1.3.0");
    manifest["tag"] = json!("v1.3.0");
    fs::write(manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    assert_eq!(fixture.success("publish", &approved)["tag"], "v1.3.0");
    assert_eq!(fixture.git(&["rev-parse", "v1.3.0"]), approved);
    assert_eq!(
        fixture.success("candidate", &pending)["decision"],
        "superseded"
    );
}

#[test]
fn in_flight_pending_release_run_still_waits_under_default_policy() {
    let fixture = Fixture::new("main", false);
    let first = fixture.change("fix: prepare original release");
    fixture.success("prepare", &first);
    let pending = fixture.merge();
    let later = fixture.change("fix: follow-up fix while build runs");
    fixture.reply(
        "workflow-runs.json",
        json!({"workflow_runs": [
            {"head_sha": pending, "event": "push", "status": "in_progress", "html_url": "https://example.invalid/runs/77"}
        ]}),
    );
    let waiting = fixture.success("candidate", &later);
    assert_eq!(waiting["decision"], "pending-release");
    assert_eq!(waiting["prepare-ready"], "false");
    assert_eq!(waiting["release-ready"], "false");
    fixture.reply(
        "workflow-runs.json",
        json!({"workflow_runs": [
            {"head_sha": pending, "event": "push", "status": "completed", "conclusion": "failure", "html_url": "https://example.invalid/runs/77"}
        ]}),
    );
    let refreshed = fixture.success("candidate", &later);
    assert_eq!(refreshed["decision"], "refresh-unpublished");
    assert_eq!(refreshed["prepare-ready"], "true");
}

#[test]
fn orphaned_untagged_draft_is_replaced_and_cleaned_up_on_publish() {
    for private in [false, true] {
        let fixture = Fixture::new("main", false);
        let first = fixture.change("fix: prepare original release");
        fixture.success("prepare", &first);
        let pending = fixture.merge();
        fixture.reply(
            if private {
                "private-releases.json"
            } else {
                "releases.json"
            },
            json!([{"id": 9, "tag_name": "v1.2.4", "draft": true, "prerelease": false, "target_commitish": pending}]),
        );
        fixture.reply(
            "assets.json",
            json!([{"id": 55, "name": "consumer", "digest": null, "state": "starter"}]),
        );
        let corrected = fixture.change("fix: repair build after interrupted upload");
        let candidate = fixture.success("candidate", &corrected);
        assert_eq!(candidate["decision"], "refresh-unpublished");
        assert_eq!(candidate["prepare-ready"], "true");
        assert_eq!(fixture.success("prepare", &corrected)["version"], "1.2.4");
        let approved = fixture.merge();
        assert_eq!(
            fixture.success("candidate", &approved)["release-ready"],
            "true"
        );
        fixture.artifacts(&approved);
        assert_eq!(fixture.success("publish", &approved)["tag"], "v1.2.4");
        assert_eq!(fixture.git(&["rev-parse", "v1.2.4"]), approved);
        assert_eq!(fixture.read("releases.json")[0]["draft"], false);
        let writes = fs::read_to_string(fixture.directory.path().join("writes")).unwrap();
        assert!(writes.contains("DELETE releases/9\n"), "{writes}");
    }
}

#[test]
fn zero_diff_fix_after_failed_release_publishes_directly_and_resumes_releases() {
    let fixture = Fixture::new("main", false);
    fs::write(
        fixture.root.join(".versionrc"),
        r#"---
linkCompare: false
types:
  - type: fix
    increment: Patch
    section: Fixes
    hidden: false
  - type: ci
    increment: None
    section: Other
    hidden: true
  - type: chore
    increment: None
    section: Other
    hidden: true
"#,
    )
    .unwrap();
    let first = fixture.change("fix: prepare original release");
    fixture.success("prepare", &first);
    let pending = fixture.merge();
    fixture.git(&["checkout", "main"]);
    fs::write(fixture.root.join("release-ci"), "fixed workflow\n").unwrap();
    let fixed = fixture.change("ci: repair release workflow");
    let candidate = fixture.success("candidate", &fixed);
    assert_eq!(candidate["decision"], "release");
    assert_eq!(candidate["release-ready"], "true");
    assert_eq!(candidate["prepare-ready"], "false");
    assert_eq!(candidate["version"], "1.2.4");
    assert_eq!(candidate["commit-sha"], fixed);
    assert!(fixture.read("open.json").as_array().unwrap().is_empty());
    fixture.artifacts(&fixed);
    assert_eq!(fixture.success("publish", &fixed)["tag"], "v1.2.4");
    assert_eq!(fixture.git(&["rev-parse", "v1.2.4"]), fixed);
    let writes = fs::read(fixture.directory.path().join("writes")).unwrap();
    assert_eq!(fixture.success("publish", &fixed)["tag"], "v1.2.4");
    assert_eq!(
        fs::read(fixture.directory.path().join("writes")).unwrap(),
        writes
    );
    assert_eq!(
        fixture.success("candidate", &pending)["decision"],
        "superseded"
    );
    let next = fixture.change("fix: resume ordinary releases");
    let next_candidate = fixture.success("candidate", &next);
    assert_eq!(next_candidate["decision"], "prepare");
    assert_eq!(next_candidate["prepare-ready"], "true");
    assert_eq!(next_candidate["version"], "1.2.5");
    assert_eq!(fixture.success("prepare", &next)["version"], "1.2.5");
}

#[test]
fn chores_skip_at_candidate_stage_without_running_prepare() {
    let fixture = Fixture::new("trunk", false);
    let commit = fixture.change("chore(deps): update tools");
    let candidate = fixture.success("candidate", &commit);
    assert_eq!(candidate["decision"], "skipped");
    assert_eq!(candidate["prepare-ready"], "false");
    assert_eq!(candidate["release-ready"], "false");
    assert!(
        candidate["reason"]
            .as_str()
            .unwrap()
            .contains("No version bump")
    );
}

#[test]
fn sha256_repository_prepares_and_publishes_a_release() {
    let fixture = Fixture::with_object_format("trunk", false, "sha256");
    let commit = fixture.change("fix: support sha256 repositories");
    assert_eq!(commit.len(), 64);
    let candidate = fixture.success("candidate", &commit);
    assert_eq!(candidate["decision"], "prepare");
    assert_eq!(candidate["prepare-ready"], "true");
    assert_eq!(candidate["version"], "1.2.4");
    assert_eq!(fixture.success("prepare", &commit)["version"], "1.2.4");
    let approved = fixture.merge();
    assert_eq!(approved.len(), 64);
    assert_eq!(
        fixture.success("candidate", &approved)["release-ready"],
        "true"
    );
    fixture.artifacts(&approved);
    assert_eq!(fixture.success("publish", &approved)["tag"], "v1.2.4");
    assert_eq!(fixture.git(&["rev-parse", "v1.2.4"]), approved);
}
