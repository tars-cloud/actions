use crate::ci::{github_api as api, is_missing_ref_error};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

const PROBE_WORKFLOW_PATH: &str = ".github/workflows/test-devenv-update-probe.yaml";
const DEFAULT_PROBE_POLL_MS: u64 = 5_000;
const DEFAULT_PROBE_MISSING_TIMEOUT_MS: u64 = 120_000;
const DEFAULT_PROBE_PENDING_TIMEOUT_MS: u64 = 900_000;

fn env(name: &str) -> Result<String> {
    std::env::var(name).with_context(|| format!("missing {name}"))
}

fn millis_env(name: &str, default_ms: u64) -> Duration {
    let millis = std::env::var(name)
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(default_ms);
    Duration::from_millis(millis)
}

fn write_output(key: &str, value: &str) -> Result<()> {
    writeln!(
        OpenOptions::new()
            .append(true)
            .open(env("GITHUB_OUTPUT")?)?,
        "{key}={value}"
    )?;
    Ok(())
}

fn valid_identity(identity: &str) -> bool {
    let Some((run_id, attempt)) = identity.split_once('-') else {
        return false;
    };
    !run_id.is_empty()
        && !attempt.is_empty()
        && run_id.bytes().all(|b| b.is_ascii_digit())
        && attempt.bytes().all(|b| b.is_ascii_digit())
}

fn resolve_fixture_branches() -> Result<(String, String)> {
    let explicit_base = std::env::var("TACT_FIXTURE_BASE")
        .ok()
        .filter(|value| !value.is_empty());
    let explicit_branch = std::env::var("TACT_FIXTURE_BRANCH")
        .ok()
        .filter(|value| !value.is_empty());
    match (explicit_base, explicit_branch) {
        (Some(base), Some(branch)) => {
            let base_id = base
                .strip_prefix("tact-update-base-")
                .filter(|id| valid_identity(id))
                .with_context(|| format!("invalid fixture base branch: {base}"))?;
            let branch_id = branch
                .strip_prefix("tact-update-pr-")
                .filter(|id| valid_identity(id))
                .with_context(|| format!("invalid fixture PR branch: {branch}"))?;
            ensure!(
                base_id == branch_id,
                "fixture branches must share one run identity: {base} vs {branch}"
            );
            Ok((base, branch))
        }
        (None, None) => {
            let identity = format!("{}-{}", env("GITHUB_RUN_ID")?, env("GITHUB_RUN_ATTEMPT")?);
            ensure!(valid_identity(&identity), "invalid run identity");
            Ok((
                format!("tact-update-base-{identity}"),
                format!("tact-update-pr-{identity}"),
            ))
        }
        _ => anyhow::bail!("TACT_FIXTURE_BASE and TACT_FIXTURE_BRANCH must both be set or unset"),
    }
}

#[derive(Debug, PartialEq, Eq)]
enum ProbeState {
    Missing,
    Pending(String),
    Succeeded,
    Failed(String),
}

fn probe_state(runs: &Value) -> Result<ProbeState> {
    let probe_runs: Vec<&Value> = runs["workflow_runs"]
        .as_array()
        .context("workflow runs")?
        .iter()
        .filter(|run| run["path"] == PROBE_WORKFLOW_PATH)
        .collect();
    if probe_runs.iter().any(|run| run["conclusion"] == "success") {
        return Ok(ProbeState::Succeeded);
    }
    if let Some(active) = probe_runs.iter().find(|run| {
        run["conclusion"].as_str().is_none() && run["status"].as_str() != Some("completed")
    }) {
        let status = active["status"].as_str().unwrap_or("unknown");
        let id = active["id"]
            .as_u64()
            .map(|v| v.to_string())
            .unwrap_or_default();
        return Ok(ProbeState::Pending(format!("run {id} status={status}")));
    }
    if let Some(failed) = probe_runs.first() {
        let conclusion = failed["conclusion"].as_str().unwrap_or("unknown");
        let id = failed["id"]
            .as_u64()
            .map(|v| v.to_string())
            .unwrap_or_default();
        return Ok(ProbeState::Failed(format!(
            "run {id} conclusion={conclusion}"
        )));
    }
    Ok(ProbeState::Missing)
}

pub(crate) fn run(root: &Path, phase: &str) -> Result<()> {
    let repository = env("GITHUB_REPOSITORY")?;
    let (base, branch) = resolve_fixture_branches()?;
    let lifecycle = Lifecycle {
        root,
        repository: &repository,
        base,
        branch,
    };
    match phase {
        "prepare" => lifecycle.prepare(&env("GITHUB_SHA")?)?,
        "advance" => lifecycle.advance()?,
        "verify" => lifecycle.verify()?,
        "reconcile" => lifecycle.reconcile()?,
        "closed" => lifecycle.closed()?,
        "cleanup" => lifecycle.cleanup()?,
        _ => anyhow::bail!("unknown update lifecycle phase"),
    }
    println!("PASS update lifecycle: {phase}");
    Ok(())
}

struct Lifecycle<'a> {
    root: &'a Path,
    repository: &'a str,
    base: String,
    branch: String,
}

impl Lifecycle<'_> {
    fn prs(&self) -> Result<Value> {
        let base = &self.base;
        api(
            self.repository,
            "GET",
            &format!(
                "pulls?state=all&base={base}&head={}:{}",
                self.repository.split('/').next().context("owner")?,
                self.branch
            ),
            None,
        )
    }

    fn prepare(&self, source: &str) -> Result<()> {
        let base = &self.base;
        let fixture = self.root.join("tests/fixtures/devenv-update");
        let mut lock: Value =
            serde_json::from_str(&fs::read_to_string(fixture.join("devenv.lock"))?)?;
        lock["nodes"]["nixpkgs"]["locked"]["lastModified"] = json!(1);
        let nix = r#"{ pkgs, ... }: {
  cachix = { enable = false; };
  packages = [ pkgs.bash ];
  env = { UPDATE_REVISION = builtins.toString ((builtins.fromJSON (builtins.readFile ./devenv.lock)).nodes.nixpkgs.locked.lastModified); };
  enterTest = ''
    test "$UPDATE_REVISION" != 1
    printf excluded > generated-file
  '';
}
"#;
        let source_commit = api(
            self.repository,
            "GET",
            &format!("git/commits/{source}"),
            None,
        )?;
        let tree = api(
            self.repository,
            "POST",
            "git/trees",
            Some(json!({"base_tree":source_commit["tree"]["sha"],"tree":[
                {"path":"devenv.nix","mode":"100644","type":"blob","content":nix},
                {"path":"devenv.yaml","mode":"100644","type":"blob","content":fs::read_to_string(fixture.join("devenv.yaml"))?},
                {"path":"devenv.lock","mode":"100644","type":"blob","content":serde_json::to_string_pretty(&lock)?}
            ]})),
        )?;
        let commit = api(
            self.repository,
            "POST",
            "git/commits",
            Some(
                json!({"message":"test: Prepare Isolated Update Fixture","tree":tree["sha"],"parents":[source]}),
            ),
        )?;
        api(
            self.repository,
            "POST",
            "git/refs",
            Some(json!({"ref":format!("refs/heads/{base}"),"sha":commit["sha"]})),
        )?;
        write_output("base", &self.base)?;
        write_output("branch", &self.branch)?;
        Ok(())
    }

    fn advance(&self) -> Result<()> {
        let base = &self.base;
        let reference = api(
            self.repository,
            "GET",
            &format!("git/ref/heads/{base}"),
            None,
        )?;
        let parent = reference["object"]["sha"]
            .as_str()
            .context("fixture base SHA")?;
        let commit = api(
            self.repository,
            "GET",
            &format!("git/commits/{parent}"),
            None,
        )?;
        let mut manifest: Value = serde_norway::from_str(&fs::read_to_string(
            self.root.join("tests/fixtures/devenv-update/devenv.yaml"),
        )?)?;
        manifest["inputs"]["fixture"] = json!({"url":"github:NixOS/flake-compat/5edf11c44bc78a0d334f6334cdaf7d60d732daab","flake":false});
        let tree = api(
            self.repository,
            "POST",
            "git/trees",
            Some(json!({"base_tree":commit["tree"]["sha"],"tree":[
                {"path":"devenv.yaml","mode":"100644","type":"blob","content":format!("---\n{}",serde_norway::to_string(&manifest)?)}
            ]})),
        )?;
        let commit = api(
            self.repository,
            "POST",
            "git/commits",
            Some(
                json!({"message":"test: Add a Dependency to the Update Fixture","tree":tree["sha"],"parents":[parent]}),
            ),
        )?;
        api(
            self.repository,
            "PATCH",
            &format!("git/refs/heads/{base}"),
            Some(json!({"sha":commit["sha"]})),
        )?;
        Ok(())
    }

    fn closed(&self) -> Result<()> {
        let prs = self.prs()?;
        let prs = prs.as_array().context("PR list")?;
        ensure!(
            prs.len() == 1 && prs[0]["state"] == "closed",
            "obsolete PR must close"
        );
        Ok(())
    }

    fn cleanup(&self) -> Result<()> {
        let mut errors = Vec::new();
        match self.prs() {
            Ok(prs) => match prs.as_array() {
                Some(list) => {
                    for pr in list {
                        if pr["state"] == "open"
                            && let Err(err) = api(
                                self.repository,
                                "PATCH",
                                &format!("pulls/{}", pr["number"]),
                                Some(json!({"state":"closed"})),
                            )
                        {
                            errors.push(format!("close PR #{}: {err}", pr["number"]));
                        }
                    }
                }
                None => errors.push("PR list response was not an array".into()),
            },
            Err(err) => errors.push(format!("list test PRs: {err}")),
        }
        for name in [&self.branch, &self.base] {
            let should_delete = match api(
                self.repository,
                "GET",
                &format!("git/matching-refs/heads/{name}"),
                None,
            ) {
                Ok(refs) => match refs.as_array() {
                    Some(list) => list
                        .iter()
                        .any(|r| r["ref"] == format!("refs/heads/{name}")),
                    None => {
                        errors.push(format!("matching refs for {name} was not an array"));
                        true
                    }
                },
                Err(err) => {
                    errors.push(format!("check ref {name}: {err}"));
                    true
                }
            };
            if should_delete
                && let Err(err) = api(
                    self.repository,
                    "DELETE",
                    &format!("git/refs/heads/{name}"),
                    None,
                )
                && !is_missing_ref_error(&err.to_string())
            {
                errors.push(format!("delete ref {name}: {err}"));
            }
        }
        ensure!(
            errors.is_empty(),
            "update lifecycle cleanup failed: {}",
            errors.join("; ")
        );
        Ok(())
    }

    fn managed_pr(&self) -> Result<(u64, String, Value)> {
        let prs = self.prs()?;
        let prs = prs.as_array().context("PR list")?;
        ensure!(
            prs.len() == 1,
            "expected one managed PR, found {}",
            prs.len()
        );
        let pr = &prs[0];
        ensure!(pr["state"] == "open", "expected open PR");
        let number = pr["number"].as_u64().context("PR number")?;
        let files = api(
            self.repository,
            "GET",
            &format!("pulls/{number}/files"),
            None,
        )?;
        let files = files.as_array().context("PR files")?;
        ensure!(
            files.len() == 1 && files[0]["filename"] == "devenv.lock",
            "unexpected PR files: {files:?}"
        );
        let sha = pr["head"]["sha"].as_str().context("PR SHA")?;
        let commit = api(self.repository, "GET", &format!("commits/{sha}"), None)?;
        ensure!(
            commit["commit"]["verification"]["verified"] == true,
            "update commit must be signed"
        );
        Ok((number, sha.to_owned(), commit))
    }

    fn verify(&self) -> Result<()> {
        let (number, sha, _) = self.managed_pr()?;
        let poll_interval = millis_env("TACT_PROBE_POLL_MS", DEFAULT_PROBE_POLL_MS);
        let missing_timeout = millis_env(
            "TACT_PROBE_MISSING_TIMEOUT_MS",
            DEFAULT_PROBE_MISSING_TIMEOUT_MS,
        );
        let pending_timeout = millis_env(
            "TACT_PROBE_PENDING_TIMEOUT_MS",
            DEFAULT_PROBE_PENDING_TIMEOUT_MS,
        );
        let started = Instant::now();
        let mut last_pending: Option<String> = None;
        loop {
            let runs = api(
                self.repository,
                "GET",
                &format!("actions/runs?head_sha={sha}&event=pull_request"),
                None,
            )?;
            match probe_state(&runs)? {
                ProbeState::Succeeded => {
                    write_output("pr-number", &number.to_string())?;
                    return Ok(());
                }
                ProbeState::Failed(detail) => {
                    anyhow::bail!("App PR downstream probe failed ({detail})");
                }
                ProbeState::Pending(detail) => {
                    if started.elapsed() >= pending_timeout {
                        anyhow::bail!(
                            "App PR downstream probe did not complete within {}s ({detail})",
                            pending_timeout.as_secs()
                        );
                    }
                    last_pending = Some(detail);
                }
                ProbeState::Missing => {
                    if started.elapsed() >= missing_timeout {
                        if let Some(detail) = last_pending {
                            anyhow::bail!(
                                "App PR downstream probe disappeared before completion ({detail})"
                            );
                        }
                        anyhow::bail!(
                            "App PR did not trigger a downstream probe workflow run within {}s",
                            missing_timeout.as_secs()
                        );
                    }
                }
            }
            std::thread::sleep(poll_interval);
        }
    }

    fn reconcile(&self) -> Result<()> {
        let base = &self.base;
        let (_, _, commit) = self.managed_pr()?;
        let base_ref = api(
            self.repository,
            "GET",
            &format!("git/ref/heads/{base}"),
            None,
        )?;
        let resolved = api(
            self.repository,
            "POST",
            "git/commits",
            Some(json!({
                "message":"test: Resolve Update on the Fixture Base",
                "tree":commit["commit"]["tree"]["sha"],"parents":[base_ref["object"]["sha"]]
            })),
        )?;
        api(
            self.repository,
            "PATCH",
            &format!("git/refs/heads/{base}"),
            Some(json!({"sha":resolved["sha"]})),
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_probe_states_after_workflow_rename() {
        let runs = json!({"workflow_runs": [{
            "id": 10,
            "name": "Test: Devenv Update PR Probe",
            "path": ".github/workflows/test-devenv-update-probe.yaml",
            "status": "completed",
            "conclusion": "success"
        }]});
        assert_eq!(probe_state(&runs).unwrap(), ProbeState::Succeeded);

        let unrelated = json!({"workflow_runs": [{
            "id": 11,
            "path": ".github/workflows/repository-ci.yaml",
            "status": "completed",
            "conclusion": "success"
        }]});
        assert_eq!(probe_state(&unrelated).unwrap(), ProbeState::Missing);

        let queued = json!({"workflow_runs": [{
            "id": 12,
            "path": ".github/workflows/test-devenv-update-probe.yaml",
            "status": "queued",
            "conclusion": null
        }]});
        assert_eq!(
            probe_state(&queued).unwrap(),
            ProbeState::Pending("run 12 status=queued".into())
        );

        let failed = json!({"workflow_runs": [{
            "id": 13,
            "path": ".github/workflows/test-devenv-update-probe.yaml",
            "conclusion": "failure"
        }]});
        assert_eq!(
            probe_state(&failed).unwrap(),
            ProbeState::Failed("run 13 conclusion=failure".into())
        );
    }
}
