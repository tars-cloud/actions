use anyhow::{Context, Result, ensure};
use clap::Subcommand;
use serde_json::Value;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const GITHUB_API_MAX_ATTEMPTS: u32 = 5;
const DEFAULT_GITHUB_API_RETRY_DELAY_MS: u64 = 2_000;

pub(crate) fn is_transient_github_error(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    [
        "http 500",
        "http 502",
        "http 503",
        "http 504",
        "http 429",
        "service unavailable",
        "bad gateway",
        "gateway timeout",
        "internal server error",
        "too many requests",
        "secondary rate limit",
        "connection reset",
        "connection refused",
        "tls handshake timeout",
        "i/o timeout",
        "timed out",
        "temporary failure",
        "unexpected eof",
        "eof",
    ]
    .iter()
    .any(|needle| lower.contains(needle))
}

pub(crate) fn is_missing_ref_error(stderr: &str) -> bool {
    let lower = stderr.to_ascii_lowercase();
    lower.contains("http 404") || lower.contains("reference does not exist")
}

fn github_api_retry_delay_ms() -> u64 {
    std::env::var("TACT_API_RETRY_DELAY_MS")
        .ok()
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(DEFAULT_GITHUB_API_RETRY_DELAY_MS)
}

pub(crate) fn github_api(
    repository: &str,
    method: &str,
    path: &str,
    body: Option<Value>,
) -> Result<Value> {
    let payload = body.as_ref().map(serde_json::to_vec).transpose()?;
    let endpoint = format!("repos/{repository}/{path}");
    let endpoint = endpoint.trim_end_matches('/');
    let base_delay_ms = github_api_retry_delay_ms();

    for attempt in 1..=GITHUB_API_MAX_ATTEMPTS {
        let mut command = Command::new("gh");
        command.args(["api", "--method", method, endpoint]);
        if payload.is_some() {
            command.args(["--input", "-"]);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        if let Some(bytes) = &payload {
            child.stdin.take().context("API stdin")?.write_all(bytes)?;
        }
        let output = child.wait_with_output()?;
        if output.status.success() {
            if output.stdout.is_empty() {
                return Ok(Value::Null);
            }
            return Ok(serde_json::from_slice(&output.stdout)?);
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        if attempt < GITHUB_API_MAX_ATTEMPTS && is_transient_github_error(&stderr) {
            let delay_ms = base_delay_ms.saturating_mul(1u64 << (attempt - 1));
            eprintln!(
                "retrying GitHub {method} {path} after transient failure (attempt {attempt}/{GITHUB_API_MAX_ATTEMPTS}): {}",
                stderr.trim()
            );
            std::thread::sleep(Duration::from_millis(delay_ms));
            continue;
        }
        anyhow::bail!("GitHub {method} {path}: {stderr}");
    }
    unreachable!("retry loop always returns or bails")
}

#[derive(Subcommand)]
pub(crate) enum Task {
    /// Verify the managed CRAP PR lifecycle using only this run's disposable branches.
    CrapLifecycle,
    /// Exercise the authenticated update PR lifecycle on disposable GitHub branches.
    UpdateLifecycle {
        #[arg(value_parser = ["prepare", "verify", "advance", "reconcile", "closed", "cleanup"])]
        phase: String,
    },
    /// Generate remote action references pinned to the exact CI revision.
    PrepareConsumer,
    /// Create unique tool manifests before the cache action runs.
    PrepareCache {
        /// Requested cache-test architecture, independent of the physical runner.
        #[arg(long, default_value = "AMD64", value_parser = ["AMD64", "ARM64"])]
        architecture: String,
        /// Clear only this run's dedicated S3 fixture archives before restoration.
        #[arg(long)]
        reset_s3_fixture: bool,
    },
    /// Write evidence for upstream post-save to archive.
    SeedCache,
    /// Verify evidence restored from the preceding job.
    VerifyCache,
    /// Check the selected backend and every exact-hit output.
    VerifyHits {
        #[arg(long,action=clap::ArgAction::Set)]
        expected: bool,
        #[arg(long, default_value = "github", value_parser = ["github", "s3", "none"])]
        backend: String,
    },
}

fn env(name: &str) -> Result<String> {
    std::env::var(name).with_context(|| format!("required CI variable {name}"))
}

pub(crate) fn run(root: &Path, task: &Task) -> Result<()> {
    match task {
        Task::CrapLifecycle => return crate::ci_crap::run(root),
        Task::UpdateLifecycle { phase } => return crate::ci_updates::run(root, phase),
        Task::PrepareConsumer => prepare_consumer(),
        Task::PrepareCache {
            architecture,
            reset_s3_fixture,
        } => prepare_cache(root, *reset_s3_fixture, architecture),
        Task::SeedCache => cache_proof(root, true),
        Task::VerifyCache => cache_proof(root, false),
        Task::VerifyHits { expected, backend } => verify_hits(*expected, backend),
    }?;
    println!("CI cache fixture check passed.");
    Ok(())
}

fn prepare_consumer() -> Result<()> {
    // Workflow uses references cannot contain expressions; resolve the SHA before loading a local composite.
    let action = consumer_action(&env("GITHUB_REPOSITORY")?, &env("GITHUB_SHA")?)?;
    let directory = PathBuf::from(env("GITHUB_WORKSPACE")?).join(".tars/scratch/consumer-action");
    fs::create_dir_all(&directory)?;
    fs::write(
        directory.join("action.yaml"),
        format!(
            "---\n{}",
            serde_norway::to_string(&action)?.replace("\n  - id:", "\n\n  - id:")
        ),
    )?;
    Ok(())
}

fn prepare_cache(root: &Path, reset_s3_fixture: bool, architecture: &str) -> Result<()> {
    let identity = format!("{}-{}", env("GITHUB_RUN_ID")?, env("GITHUB_RUN_ATTEMPT")?);
    if reset_s3_fixture {
        ensure!(
            identity.chars().all(|c| c.is_ascii_digit() || c == '-'),
            "invalid run identity"
        );
        let cache = PathBuf::from(env("RUNNER_TEMP")?).join(format!("tact-s3-{identity}"));
        if cache.exists() {
            fs::remove_dir_all(cache)?;
        }
    }
    let identity = format!("{identity}-{architecture}");
    let directory = root.join(".tars/scratch/ci-cache");
    fs::create_dir_all(&directory)?;
    for file in ["devenv.nix", "devenv.yaml", "devenv.lock"] {
        fs::copy(root.join(file), directory.join(file))?;
    }
    fs::write(
        directory.join("Cargo.toml"),
        format!("[package]\nname = \"cache-fixture\"\nversion = \"0.0.0\"\n# {identity}\n"),
    )?;
    for file in ["uv.lock", "requirements.txt", "bun.lock"] {
        fs::write(directory.join(file), format!("# {identity}\n"))?;
    }
    fs::write(directory.join("trivy.yaml"), format!("---\n# {identity}\n"))?;
    fs::write(
        directory.join("utc-date"),
        format!("{}\n", current_utc_date()?),
    )?;
    Ok(())
}

fn utc_date_from_unix_secs(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64 + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn current_utc_date() -> Result<String> {
    let seconds = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    Ok(utc_date_from_unix_secs(seconds))
}

fn valid_utc_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(i, byte)| i == 4 || i == 7 || byte.is_ascii_digit())
}

fn trivy_rolled_over_on(dir: &Path, run_id: &str, today: &str) -> bool {
    let Ok(proof) = fs::read_to_string(dir.join("tars-cache-proof")) else {
        return false;
    };
    if proof.trim() != run_id {
        return false;
    }
    let Ok(cold_date) = fs::read_to_string(dir.join("tars-cache-date")) else {
        return false;
    };
    let cold_date = cold_date.trim();
    valid_utc_date(cold_date) && valid_utc_date(today) && cold_date < today
}

fn trivy_rolled_over() -> bool {
    let (Ok(dir), Ok(run_id), Ok(today)) = (
        std::env::var("TRIVY_CACHE_DIR"),
        std::env::var("GITHUB_RUN_ID"),
        current_utc_date(),
    ) else {
        return false;
    };
    trivy_rolled_over_on(Path::new(&dir), &run_id, &today)
}

fn cache_proof(root: &Path, seed: bool) -> Result<()> {
    let cargo = PathBuf::from(env("CARGO_HOME")?);
    let mut paths = vec![
        cargo.join("registry/index"),
        cargo.join("registry/cache"),
        cargo.join("git/db"),
    ];
    for name in [
        "CARGO_TARGET_DIR",
        "UV_CACHE_DIR",
        "PIP_CACHE_DIR",
        "BUN_INSTALL_CACHE_DIR",
        "TRIVY_CACHE_DIR",
    ] {
        paths.push(PathBuf::from(env(name)?));
    }
    let expected = format!("{}\n", env("GITHUB_RUN_ID")?);
    for path in paths {
        if seed {
            fs::create_dir_all(&path)?;
            fs::write(path.join("tars-cache-proof"), &expected)?;
        } else {
            let actual = fs::read_to_string(path.join("tars-cache-proof"))?;
            ensure!(
                actual == expected,
                "cache evidence mismatch at {}",
                path.display()
            );
        }
    }
    if seed {
        // Record the cold UTC date beside the Trivy proof so warm checks can distinguish a
        // UTC midnight key rollover fallback from an unexpected key-stability regression.
        let cold_date = fs::read_to_string(root.join(".tars/scratch/ci-cache/utc-date"))
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| valid_utc_date(value))
            .map_or_else(current_utc_date, Ok)?;
        let trivy = PathBuf::from(env("TRIVY_CACHE_DIR")?);
        fs::write(trivy.join("tars-cache-date"), format!("{cold_date}\n"))?;
    }
    Ok(())
}

fn verify_hits(expected: bool, backend: &str) -> Result<()> {
    ensure!(
        env("BACKEND")? == backend,
        "expected {backend} cache backend"
    );
    if backend == "none" {
        ensure!(!expected, "none cache backend cannot expect cache hits");
        for name in ["CARGO", "CARGO_TARGET", "UV", "PIP", "BUN", "TRIVY"] {
            let hit = env(name)?;
            let status = env(&format!("{name}_STATUS"))?;
            ensure!(
                hit.is_empty(),
                "{name}: expected empty hit when backend=none"
            );
            ensure!(
                status.is_empty(),
                "{name}: expected empty restore status when backend=none"
            );
        }
        return Ok(());
    }
    for name in ["CARGO", "CARGO_TARGET", "UV", "PIP", "BUN", "TRIVY"] {
        let hit = env(name)?;
        let status = env(&format!("{name}_STATUS"))?;
        if expected
            && name == "TRIVY"
            && hit == "false"
            && status == "fallback"
            && trivy_rolled_over()
        {
            continue;
        }
        ensure!(
            hit == expected.to_string(),
            "{name}: expected exact-hit={expected}"
        );
        ensure!(
            if expected {
                status == "hit"
            } else {
                matches!(status.as_str(), "fallback" | "miss-or-unavailable")
            },
            "{name}: unexpected restore status {status}"
        );
    }
    Ok(())
}

fn consumer_action(repository: &str, revision: &str) -> Result<serde_json::Value> {
    use serde_json::json;
    ensure!(
        repository.split('/').count() == 2
            && repository.split('/').all(|part| !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)))
            && crate::checks::is_full_commit_sha(revision),
        "consumer fixture requires owner/repository and a full commit SHA"
    );
    let reference = |action| format!("{repository}/composite/{action}@{revision}");
    let environment = json!({
        "type": "flakes",
        "system": "${{ inputs.system }}",
        "working-directory": "consumer-checkout/tests/fixtures/flakes",
        "flake-shell": ".#named"
    });
    let mut cache = environment.clone();
    cache["tools"] = json!("trivy");
    cache["trivy-cache-path"] = json!(".cache/trivy");
    let mut inputs = json!({
        "system": {"description": "Requested consumer execution system", "default": ""},
        "s3-enabled": {"description": "Enable S3 caching on trusted self-hosted runners", "default": "true"}
    });
    cache["s3-enabled"] = json!("${{ inputs.s3-enabled }}");
    for name in [
        "s3-endpoint",
        "s3-bucket",
        "s3-region",
        "s3-access-key",
        "s3-secret-key",
        "s3-session-token",
    ] {
        inputs[name] = json!({"description": "S3 cache configuration", "default": ""});
        cache[name] = json!(format!("${{{{ inputs.{name} }}}}"));
    }
    let mut execution = environment.clone();
    execution["run"] = json!(
        "test \"$FIXTURE_SHELL\" = named; devenv-flake-test; printf '{\"nested\":true,\"system\":\"%s\"}' \"$FIXTURE_SYSTEM\" > \"$DEVENV_RESULT_FILE\""
    );
    Ok(json!({
        "name": "Remote Consumer Fixture",
        "description": "Exercise action-owned scripts independently of a nested consumer checkout.",
        "inputs": inputs,
        "outputs": {
            "result": {"description": "Nested consumer command result", "value": "${{ steps.run.outputs.result }}"},
            "backend": {"description": "Selected cache backend", "value": "${{ steps.cache.outputs.backend }}"},
            "tools": {"description": "Selected cache tools", "value": "${{ steps.cache.outputs.tools }}"}
        },
        "runs": {"using": "composite", "steps": [
            {"id": "cache", "name": "Restore Consumer Cache", "uses": reference("setup-cache"), "with": cache},
            {"id": "devenv", "name": "Prepare Consumer Shell", "uses": reference("setup-devenv"), "with": environment},
            {"id": "trivy", "name": "Validate Consumer Trivy", "uses": reference("setup-trivy"), "with": environment},
            {"id": "run", "name": "Run Consumer Shell Commands", "uses": reference("run-devenv"), "with": execution}
        ]}
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_date_conversion_handles_epoch_leap_days_and_month_rollovers() {
        for (seconds, expected) in [
            (0, "1970-01-01"),
            (1_709_164_800, "2024-02-29"),
            (1_709_251_200, "2024-03-01"),
            (1_796_083_199, "2026-11-30"),
            (1_796_083_200, "2026-12-01"),
            (1_798_761_599, "2026-12-31"),
            (1_798_761_600, "2027-01-01"),
        ] {
            assert_eq!(utc_date_from_unix_secs(seconds), expected);
        }
    }

    #[test]
    fn trivy_rollover_requires_matching_run_proof_and_earlier_valid_date() -> Result<()> {
        let dir = tempfile::tempdir()?;
        assert!(!trivy_rolled_over_on(dir.path(), "run-1", "2026-12-01"));

        fs::write(dir.path().join("tars-cache-proof"), "run-1\n")?;
        assert!(!trivy_rolled_over_on(dir.path(), "run-1", "2026-12-01"));

        fs::write(dir.path().join("tars-cache-date"), "2026-11-30\n")?;
        assert!(trivy_rolled_over_on(dir.path(), "run-1", "2026-12-01"));
        assert!(!trivy_rolled_over_on(dir.path(), "run-1", "2026-11-30"));
        assert!(!trivy_rolled_over_on(dir.path(), "run-2", "2026-12-01"));

        fs::write(dir.path().join("tars-cache-date"), "invalid\n")?;
        assert!(!trivy_rolled_over_on(dir.path(), "run-1", "2026-12-01"));
        Ok(())
    }

    #[test]
    fn remote_consumer_requires_immutable_references() -> Result<()> {
        for revision in [
            "trunk".to_owned(),
            "${{ github.sha }}".to_owned(),
            "abcd".to_owned(),
            "a".repeat(39),
            "a".repeat(41),
            "a".repeat(63),
            "a".repeat(65),
            "g".repeat(40),
            "g".repeat(64),
        ] {
            assert!(
                consumer_action("example/actions", &revision).is_err(),
                "{revision}"
            );
        }
        for revision in ["a".repeat(40), "b".repeat(64)] {
            assert!(consumer_action("../example/actions", &revision).is_err());
            let action = consumer_action("example/actions", &revision)?;
            for step in action["runs"]["steps"].as_array().unwrap() {
                let reference = step["uses"].as_str().unwrap();
                assert!(reference.starts_with("example/actions/composite/"));
                assert!(reference.ends_with(&format!("@{revision}")));
                assert_eq!(
                    step["with"]["working-directory"],
                    "consumer-checkout/tests/fixtures/flakes"
                );
                assert_eq!(step["with"]["system"], "${{ inputs.system }}");
            }
        }
        Ok(())
    }
}
