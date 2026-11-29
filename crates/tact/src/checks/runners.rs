use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::path::Path;

fn evaluate_policy(source: &str, architecture: &str, variables: Value) -> Result<Value> {
    super::consumer_ci::evaluate_expression(
        source,
        json!({"runs-on":"","reporting-runs-on":"","runner-architecture":architecture,"system":""}),
        json!({"language":"actions","architecture":architecture}),
        variables,
    )
}

fn selector_vars(kind: &str, amd64: Option<&str>, arm64: Option<&str>) -> Value {
    let mut variables = json!({"TARS_CLOUD_RUNNER_TYPE":kind});
    if let Some(value) = amd64 {
        variables["TARS_CLOUD_RUNNER_AMD64"] = json!(value);
    }
    if let Some(value) = arm64 {
        variables["TARS_CLOUD_RUNNER_ARM64"] = json!(value);
    }
    variables
}

fn defaults(source: &str) -> Result<()> {
    let x64 = r#"{"group":"enterprise/tars-cloud","labels":["linux","x64"]}"#;
    let arm64 = r#"{"group":"enterprise/tars-cloud","labels":["linux","arm64"]}"#;
    let x64_value = json!({"group":"enterprise/tars-cloud","labels":["linux","x64"]});
    let arm64_value = json!({"group":"enterprise/tars-cloud","labels":["linux","arm64"]});
    for (architecture, hosted, native) in [
        ("AMD64", "ubuntu-24.04", "x64"),
        ("ARM64", "ubuntu-24.04-arm", "ARM64"),
    ] {
        for kind in ["", "saas"] {
            ensure!(
                evaluate_policy(
                    source,
                    architecture,
                    selector_vars(kind, Some(x64), Some(arm64))
                )? == json!(hosted),
                "SaaS must ignore configured self-hosted selectors: {architecture}/{kind}"
            );
        }
        ensure!(
            evaluate_policy(
                source,
                architecture,
                selector_vars("self-hosted", None, None)
            )? == json!(["self-hosted", "linux", native]),
            "missing self-hosted selectors must request native hardware: {architecture}"
        );
        ensure!(
            evaluate_policy(
                source,
                architecture,
                selector_vars("self-hosted", Some(x64), Some(x64))
            )? == x64_value,
            "explicit ARM64 emulation selectors must be honored"
        );
        ensure!(
            evaluate_policy(
                source,
                architecture,
                selector_vars("self-hosted", Some(x64), Some(arm64))
            )? == if architecture == "ARM64" {
                arm64_value.clone()
            } else {
                x64_value.clone()
            },
            "toggling TARS_CLOUD_RUNNER_ARM64 to native must select native ARM64 without changing AMD64"
        );
        ensure!(
            evaluate_policy(
                source,
                architecture,
                selector_vars("self-hosted", Some(x64), None)
            )? == if architecture == "ARM64" {
                json!(["self-hosted", "linux", "ARM64"])
            } else {
                x64_value.clone()
            },
            "ARM64 must not inherit a configured AMD64 selector"
        );
    }
    Ok(())
}

fn amd64_only_defaults(source: &str) -> Result<()> {
    let x64 = r#"{"group":"enterprise/tars-cloud","labels":["linux","x64"]}"#;
    let arm64 = r#"{"group":"enterprise/tars-cloud","labels":["linux","arm64"]}"#;
    let x64_value = json!({"group":"enterprise/tars-cloud","labels":["linux","x64"]});
    for kind in ["", "saas"] {
        ensure!(
            evaluate_policy(source, "AMD64", selector_vars(kind, Some(x64), Some(arm64)))?
                == json!("ubuntu-24.04"),
            "SaaS AMD64-only jobs must ignore self-hosted selectors: {kind}"
        );
    }
    ensure!(
        evaluate_policy(source, "AMD64", selector_vars("self-hosted", None, None))?
            == json!(["self-hosted", "linux", "x64"]),
        "missing AMD64 selector must request native x64 hardware"
    );
    ensure!(
        evaluate_policy(
            source,
            "AMD64",
            selector_vars("self-hosted", Some(x64), Some(arm64))
        )? == x64_value,
        "AMD64-only jobs must honor TARS_CLOUD_RUNNER_AMD64"
    );
    Ok(())
}

fn check_caller_job(file_name: &str, name: &str, job: &Value) -> Result<()> {
    let Some(matrix) = job["strategy"]["matrix"].as_object() else {
        return Ok(());
    };
    ensure!(
        !matrix.contains_key("runner"),
        "workflow caller must not hardcode a runner matrix: {file_name}/{name}"
    );
    if matrix.contains_key("architecture") {
        ensure!(
            matrix["architecture"] == json!(["AMD64", "ARM64"])
                && job["with"]["runner-architecture"] == "${{ matrix.architecture }}"
                && job["with"].get("runs-on").is_none(),
            "architecture-matrix caller must delegate runner selection via runner-architecture: {file_name}/{name}"
        );
    }
    Ok(())
}

pub(super) fn run(root: &Path) -> Result<()> {
    repository_systems(root)?;
    cache_identities(root)?;
    for entry in std::fs::read_dir(root.join(".github/workflows"))? {
        let entry = entry?;
        let file_name = entry.file_name().to_string_lossy().into_owned();
        let reusable = !file_name.starts_with("repository-") && !file_name.starts_with("test-");
        let workflow = super::workflows::load(root, &format!(".github/workflows/{file_name}"))?;
        for (name, job) in workflow["jobs"].as_object().context("workflow jobs")? {
            if job.get("uses").is_some() {
                check_caller_job(&file_name, name, job)?;
                continue;
            }
            let source = job["runs-on"]
                .as_str()
                .with_context(|| format!("workflow job missing runs-on: {file_name}/{name}"))?;
            if let Some(matrix) = job["strategy"]["matrix"].as_object() {
                ensure!(
                    !matrix.contains_key("runner"),
                    "workflow job must not hardcode a runner matrix: {file_name}/{name}"
                );
            }
            if reusable || source.contains("matrix.architecture") || source.contains("needs.") {
                defaults(source)?;
            } else {
                amd64_only_defaults(source)?;
            }
            if reusable {
                systems(job)?;
            }
            for (kind, architecture, exit) in [
                ("", "AMD64", 0),
                ("saas", "ARM64", 0),
                ("self-hosted", "ARM64", 0),
                ("selfhosted", "AMD64", 1),
                ("SAAS", "AMD64", 1),
                ("saas", "other", 1),
            ] {
                super::workflows::execute(
                    root,
                    &workflow,
                    name,
                    "validate_runner",
                    json!({"env":{"RUNNER_TYPE":kind,"RUNNER_ARCHITECTURE":architecture},"expect":{"exit":exit,"calls":[]}}),
                )?;
            }
        }
    }
    Ok(())
}

fn cache_identities(root: &Path) -> Result<()> {
    let workflow = super::workflows::load(root, ".github/workflows/repository-ci.yaml")?;
    for job in ["cache-cold", "cache-warm"] {
        let step = super::workflows::step(&workflow, job, "prepare_cache")?;
        let source = step["env"]["TARS_CLOUD_CACHE_ARCHITECTURE"]
            .as_str()
            .context("cache fixture architecture")?;
        for architecture in ["AMD64", "ARM64"] {
            let selected = super::consumer_ci::evaluate_expression(
                source,
                json!({}),
                json!({"architecture":architecture}),
                json!({}),
            )?;
            ensure!(
                selected == json!(architecture),
                "cache fixture must use requested architecture"
            );
        }
        ensure!(
            step["run"]
                == r#"tact ci prepare-cache --architecture "$TARS_CLOUD_CACHE_ARCHITECTURE""#,
            "cold and warm callers must forward the fixture architecture"
        );
    }
    Ok(())
}

fn assert_architecture_system(source: &str, label: &str) -> Result<()> {
    for (architecture, system) in [("AMD64", "x86_64-linux"), ("ARM64", "aarch64-linux")] {
        ensure!(
            super::consumer_ci::evaluate_expression(
                source,
                json!({}),
                json!({"architecture":architecture}),
                json!({}),
            )? == json!(system),
            "repository {label} must preserve the requested architecture"
        );
    }
    Ok(())
}

fn repository_systems(root: &Path) -> Result<()> {
    let workflow = super::workflows::load(root, ".github/workflows/repository-ci.yaml")?;
    for (job, id) in [
        ("consumer", "run_remote_consumer"),
        ("direct", "restore_cache"),
        ("direct", "set_up_devenv"),
        ("direct", "reinstall_devenv"),
        ("direct", "set_up_trivy"),
        ("direct", "validate_repository"),
        ("direct", "run_without_result"),
        ("direct", "skip_result"),
        ("direct", "run_integration_checks"),
        ("direct", "run_devenv_tests"),
        ("flakes", "restore_cache"),
        ("flakes", "set_up_devenv"),
        ("flakes", "set_up_trivy"),
        ("flakes", "verify_shell"),
        ("cache-cold", "restore_cache"),
        ("cache-warm", "restore_cache"),
    ] {
        let step = super::workflows::step(&workflow, job, id)?;
        let source = step["with"]["system"].as_str().context("matrix system")?;
        assert_architecture_system(source, &format!("{job}/{id}"))?;
    }
    for (id, env_key) in [
        ("verify_shell", "SELECTED_SYSTEM"),
        ("verify_result", "EXPECTED_SYSTEM"),
    ] {
        let step = super::workflows::step(&workflow, "flakes", id)?;
        let source = step["env"][env_key]
            .as_str()
            .context("flake expected system")?;
        assert_architecture_system(source, &format!("flakes/{id}/{env_key}"))?;
    }
    for (measured, exit) in [("aarch64-linux", 0), ("x86_64-linux", 1)] {
        super::workflows::execute(
            root,
            &workflow,
            "direct",
            "verify_environment_outputs",
            json!({
                "env":{"DEVENV_VERSION":"1.0.0","SELECTED_SYSTEM":measured,"EXPECTED_SYSTEM":"aarch64-linux"},
                "commands":{
                    "devenv":[{"args":["--no-tui","--version"],"stdout":"devenv 1.0.0\n","exit":0}],
                },
                "expect":{"exit":exit,"calls":[
                    {"command":"devenv","args":["--no-tui","--version"]},
                ]},
            }),
        )?;
    }
    Ok(())
}

fn systems(job: &Value) -> Result<()> {
    for step in job["steps"].as_array().context("workflow steps")? {
        let action = step["uses"].as_str().unwrap_or("");
        if ![
            "$/composite/setup-project",
            "$/composite/setup-devenv",
            "$/composite/setup-cache",
            "$/composite/setup-trivy",
            "$/composite/run-devenv",
            "$/composite/release-rust",
            "$/composite/cargo-crap",
        ]
        .contains(&action)
        {
            continue;
        }
        let source = step["with"]["system"].as_str().context("consumer system")?;
        for (requested, expected) in [("", "aarch64-linux"), ("x86_64-linux", "x86_64-linux")] {
            ensure!(
                super::consumer_ci::evaluate_expression(
                    source,
                    json!({"system":requested,"runner-architecture":"ARM64"}),
                    json!({}),
                    json!({}),
                )? == json!(expected),
                "ARM64 execution must select its environment and preserve explicit system overrides: {action}"
            );
        }
    }
    Ok(())
}
