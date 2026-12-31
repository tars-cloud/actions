use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Result, ensure};
use serde_json::{Value, json};

use super::{CacheScenario, keys};

pub(super) struct Fixture {
    directory: tempfile::TempDir,
    script: PathBuf,
}

impl Fixture {
    pub fn new(root: &Path) -> Result<Self> {
        let scratch = root.join(".tars/scratch/cache");
        fs::create_dir_all(&scratch)?;
        let fixture = Self {
            directory: tempfile::tempdir_in(scratch)?,
            script: root.join("composite/setup-cache/scripts/cache-plan/main.cjs"),
        };
        for path in [
            "devenv.nix",
            "devenv.yaml",
            "devenv.lock",
            "flake.nix",
            "flake.lock",
        ] {
            fixture.write(path, "{}")?;
        }
        Ok(fixture)
    }
    pub fn root(&self) -> &Path {
        self.directory.path()
    }
    pub fn write(&self, path: &str, content: &str) -> Result<()> {
        let path = self.root().join(path);
        fs::create_dir_all(path.parent().unwrap_or(self.root()))?;
        Ok(fs::write(path, content)?)
    }
    pub fn plan(&self, config: Value, changes: Value, env: Value) -> Result<Value> {
        let mut context = json!({"runner":"github-hosted", "os":"Linux", "arch":"X64", "repository":"example/project", "defaultBranch":"trunk", "ref":"refs/heads/topic", "workspace":self.root()});
        merge(&mut context, changes);
        let mut environment = json!({"HOME":self.root().join("home")});
        merge(&mut environment, env);
        let input = json!({"config":config,"context":context,"env":environment});
        // Call the production API; assertions and fixtures remain in Rust.
        let driver = "const a=JSON.parse(process.argv[1]); const p=require(process.argv[2]).cachePlan(a.config,a.context,a.env,new Date('2026-09-22T12:00:00Z')); process.stdout.write(JSON.stringify(p));";
        let result = Command::new("node")
            .args(["-e", driver, &input.to_string()])
            .arg(&self.script)
            .output()?;
        ensure!(
            result.status.success(),
            "cache plan failed: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        Ok(serde_json::from_slice(&result.stdout)?)
    }
    pub fn default_plan(&self) -> Result<Value> {
        self.plan(json!({}), json!({}), json!({}))
    }
}

fn merge(target: &mut Value, source: Value) {
    if let (Some(target), Some(source)) = (target.as_object_mut(), source.as_object()) {
        target.extend(source.clone());
    }
}

pub(super) fn s3() -> Value {
    json!({"s3-endpoint":"https://cache.example.invalid","s3-bucket":"fixture","s3-region":"us-east-1","s3-access-key":"fixture-key","s3-secret-key":"fixture-secret"})
}
pub(super) fn same(actual: &Value, expected: &Value, label: &str) -> Result<()> {
    ensure!(
        actual == expected,
        "{label}: expected {expected}, actual {actual}"
    );
    Ok(())
}
pub(super) fn different(a: &Value, b: &Value, label: &str) -> Result<()> {
    ensure!(a != b, "{label}: expected different values, both were {a}");
    Ok(())
}

pub(super) fn run(root: &Path, scenario: &CacheScenario) -> Result<()> {
    let f = Fixture::new(root)?;
    match scenario {
        CacheScenario::Backend => backend(&f)?,
        CacheScenario::Fork => fork(&f)?,
        CacheScenario::Platform => platform(&f)?,
        CacheScenario::Discovery => discovery(&f, root)?,
        CacheScenario::Selection => selection(&f)?,
        CacheScenario::Paths => paths(&f, root)?,
        _ => keys::run(&f, scenario)?,
    }
    Ok(())
}

fn backend(f: &Fixture) -> Result<()> {
    same(
        &f.default_plan()?["backend"],
        &json!("github"),
        "hosted default",
    )?;
    let error = f
        .plan(
            json!({"tools":"cargo"}),
            json!({"runner":"self-hosted"}),
            json!({}),
        )
        .expect_err("unconfigured self-hosted caching must fail instead of using GitHub")
        .to_string();
    ensure!(
        error.contains("s3-endpoint, s3-bucket, s3-region, s3-access-key, s3-secret-key"),
        "missing S3 diagnostic: {error}"
    );
    same(
        &f.plan(s3(), json!({"runner":"self-hosted"}), json!({}))?["backend"],
        &json!("s3"),
        "explicit S3",
    )?;
    same(
        &f.plan(
            json!({"s3-bucket":"unused"}),
            json!({"runner":"github-hosted"}),
            json!({}),
        )?["backend"],
        &json!("github"),
        "hosted ignores S3",
    )?;
    let error = f
        .plan(
            json!({"tools":"cargo", "s3-bucket":"fixture"}),
            json!({"runner":"self-hosted"}),
            json!({}),
        )
        .expect_err("partial S3 must fail")
        .to_string();
    ensure!(
        error.contains("s3-endpoint, s3-region, s3-access-key, s3-secret-key"),
        "incomplete S3 diagnostic: {error}"
    );
    let error = f
        .plan(
            json!({"tools":"cargo", "s3-session-token":"secret-value"}),
            json!({"runner":"self-hosted"}),
            json!({}),
        )
        .expect_err("partial S3 must fail")
        .to_string();
    ensure!(!error.contains("secret-value"), "credentials leaked");
    let disabled = f.plan(
        json!({"tools":"none"}),
        json!({"runner":"self-hosted"}),
        json!({}),
    )?;
    same(
        &disabled["backend"],
        &json!("s3"),
        "disabled self-hosted backend",
    )?;
    same(
        &disabled["caches"],
        &json!({}),
        "disabled caching needs no credentials",
    )?;
    for config in [
        json!({"tools":"cargo", "s3-enabled":"false"}),
        json!({"tools":"cargo", "s3-enabled":"false", "s3-bucket":"partial"}),
        json!({"tools":"cargo", "s3-enabled":"false", "s3-endpoint":"https://cache.example.invalid", "s3-bucket":"fixture", "s3-region":"us-east-1", "s3-access-key":"fixture-key", "s3-secret-key":"fixture-secret"}),
    ] {
        let skipped = f.plan(config, json!({"runner":"self-hosted"}), json!({}))?;
        same(
            &skipped["backend"],
            &json!("none"),
            "s3-enabled=false selects none backend on trusted self-hosted",
        )?;
        same(
            &skipped["tools"],
            &json!(["cargo"]),
            "s3-enabled=false retains selected tools",
        )?;
        same(
            &skipped["caches"],
            &json!({}),
            "s3-enabled=false skips archive restore and save",
        )?;
        ensure!(
            skipped["exports"]["CARGO_HOME"].is_string(),
            "s3-enabled=false still exports local cache paths"
        );
    }
    same(
        &f.plan(
            json!({"tools":"cargo", "s3-enabled":"false"}),
            json!({"runner":"github-hosted"}),
            json!({}),
        )?["backend"],
        &json!("github"),
        "hosted ignores s3-enabled=false",
    )?;
    let hosted_with_s3_disabled = f.plan(
        json!({"tools":"cargo", "s3-enabled":"false"}),
        json!({"runner":"github-hosted"}),
        json!({}),
    )?;
    ensure!(
        hosted_with_s3_disabled["caches"]["cargo"].is_object(),
        "hosted keeps caching when s3-enabled=false"
    );
    let mut empty_enabled = s3();
    merge(
        &mut empty_enabled,
        json!({"tools":"cargo", "s3-enabled":""}),
    );
    same(
        &f.plan(empty_enabled, json!({"runner":"self-hosted"}), json!({}))?["backend"],
        &json!("s3"),
        "empty s3-enabled defaults to true",
    )?;
    for invalid in ["FALSE", "yes", "0"] {
        let error = f
            .plan(
                json!({"tools":"cargo", "s3-enabled":invalid}),
                json!({"runner":"self-hosted"}),
                json!({}),
            )
            .expect_err("invalid s3-enabled must fail")
            .to_string();
        ensure!(
            error.contains("s3-enabled must be true or false."),
            "invalid s3-enabled diagnostic: {error}"
        );
    }
    Ok(())
}

fn fork(f: &Fixture) -> Result<()> {
    for runner in ["github-hosted", "self-hosted"] {
        let p = f.plan(
            json!({"s3-bucket":"unused"}),
            json!({"runner":runner,"headRepository":"fork/project","pr":7}),
            json!({}),
        )?;
        same(&p["backend"], &json!("github"), "fork backend")?;
        same(&p["fork"], &json!(true), "fork detection")?;
        same(&p["trusted"], &json!(false), "fork trust")?;
    }
    untrusted_self_hosted(f)?;
    trusted_self_hosted_pr(f)
}

fn untrusted_self_hosted(f: &Fixture) -> Result<()> {
    let cases = [
        (
            "deleted fork PR",
            json!({"runner":"self-hosted","pr":7,"headRepository":null,"eventName":"pull_request","actor":"contributor","prAuthor":"contributor"}),
            true,
        ),
        (
            "dependabot PR",
            json!({"runner":"self-hosted","pr":66,"headRepository":"example/project","eventName":"pull_request","actor":"dependabot[bot]","prAuthor":"dependabot[bot]"}),
            false,
        ),
        (
            "dependabot actor on PR",
            json!({"runner":"self-hosted","pr":66,"headRepository":"example/project","eventName":"pull_request","actor":"dependabot[bot]","prAuthor":"developer"}),
            false,
        ),
        (
            "dependabot PR rerun by developer",
            json!({"runner":"self-hosted","pr":66,"headRepository":"example/project","eventName":"pull_request","actor":"developer","prAuthor":"dependabot[bot]"}),
            false,
        ),
        (
            "mixed-case dependabot actor",
            json!({"runner":"self-hosted","pr":66,"headRepository":"example/project","eventName":"pull_request","actor":"Dependabot[bot]","prAuthor":"developer"}),
            false,
        ),
        (
            "dependabot push",
            json!({"runner":"self-hosted","eventName":"push","actor":"dependabot[bot]"}),
            false,
        ),
        (
            "pull_request_target",
            json!({"runner":"self-hosted","pr":12,"headRepository":"example/project","eventName":"pull_request_target","actor":"developer","prAuthor":"developer"}),
            false,
        ),
    ];
    for (label, context, expected_fork) in cases {
        assert_untrusted_configs(f, label, &context, expected_fork)?;
    }
    Ok(())
}

fn assert_untrusted_configs(
    f: &Fixture,
    label: &str,
    context: &Value,
    expected_fork: bool,
) -> Result<()> {
    let mut full = s3();
    merge(&mut full, json!({"tools":"cargo"}));
    for config in [
        json!({"tools":"cargo"}),
        json!({"tools":"cargo","s3-enabled":"false"}),
        json!({"tools":"cargo","s3-bucket":"unused"}),
        full,
    ] {
        let p = f.plan(config, context.clone(), json!({}))?;
        same(&p["backend"], &json!("github"), &format!("{label} backend"))?;
        same(
            &p["fork"],
            &json!(expected_fork),
            &format!("{label} fork flag"),
        )?;
        same(&p["trusted"], &json!(false), &format!("{label} trust"))?;
        same(&p["tools"], &json!(["cargo"]), &format!("{label} tools"))?;
    }
    Ok(())
}

fn trusted_self_hosted_pr(f: &Fixture) -> Result<()> {
    let context = json!({
        "runner":"self-hosted",
        "pr":12,
        "headRepository":"example/project",
        "eventName":"pull_request",
        "actor":"developer",
        "prAuthor":"developer"
    });
    ensure!(
        f.plan(json!({"tools":"cargo"}), context.clone(), json!({}))
            .is_err(),
        "trusted same-repo PR on self-hosted must still require S3"
    );
    let p = f.plan(s3(), context, json!({}))?;
    same(&p["backend"], &json!("s3"), "trusted PR backend")?;
    same(&p["fork"], &json!(false), "trusted PR fork flag")?;
    same(&p["trusted"], &json!(true), "trusted PR trust")?;
    Ok(())
}

fn platform(f: &Fixture) -> Result<()> {
    for changes in [
        json!({"os":"Windows"}),
        json!({"os":"macOS"}),
        json!({"arch":"ARM"}),
        json!({"runner":"unknown"}),
    ] {
        ensure!(
            f.plan(json!({}), changes, json!({})).is_err(),
            "unsupported platform accepted"
        );
    }
    same(
        &f.plan(json!({}), json!({"arch":"ARM64"}), json!({}))?["backend"],
        &json!("github"),
        "ARM64",
    )?;
    Ok(())
}

fn discovery(f: &Fixture, root: &Path) -> Result<()> {
    for path in [
        "rust/Cargo.toml",
        "python/uv.lock",
        "python/pyproject.toml",
        "legacy/requirements.txt",
        "frontend/bun.lockb",
        "security/trivy.yaml",
        "scratch/ignored/bun.lock",
        "node_modules/fake/Cargo.toml",
    ] {
        f.write(path, "fixture")?;
    }
    std::os::unix::fs::symlink("/tmp", f.root().join("outside"))?;
    let p = f.default_plan()?;
    same(
        &p["tools"],
        &json!(["cargo", "bun", "trivy", "uv", "pip"]),
        "mixed discovery",
    )?;
    let cargo = p["caches"]["cargo"]["path"].as_str().unwrap_or_default();
    ensure!(
        !cargo.contains("/target") && !cargo.contains("/registry/src"),
        "compiled files in download cache"
    );
    same(
        &f.plan(
            json!({"exclude":"rust\nfrontend\npython\nlegacy\nsecurity"}),
            json!({}),
            json!({}),
        )?["tools"],
        &json!([]),
        "explicit exclusions",
    )?;
    let other = Fixture::new(root)?;
    for path in [
        ".github/workflows/trivy.yaml",
        "nested/.github/workflows/trivy.yaml",
    ] {
        other.write(path, "{}")?;
    }
    same(
        &other.default_plan()?["tools"],
        &json!([]),
        "workflow exclusions",
    )?;
    Ok(())
}

fn selection(f: &Fixture) -> Result<()> {
    f.write("package.json", "{}")?;
    f.write("pyproject.toml", "[project]")?;
    let p = f.default_plan()?;
    same(&p["tools"], &json!([]), "ambiguous metadata")?;
    ensure!(
        p["reasons"].as_array().is_some_and(|r| r.len() == 2),
        "missing ambiguity notices"
    );
    same(
        &f.plan(
            json!({"tools":"bun python trivy","python-manager":"uv"}),
            json!({}),
            json!({}),
        )?["tools"],
        &json!(["bun", "trivy", "uv"]),
        "explicit tools",
    )?;
    f.write("package.json", r#"{"packageManager":"bun@1.3.0"}"#)?;
    same(
        &f.default_plan()?["tools"],
        &json!(["bun"]),
        "Bun packageManager",
    )?;
    for cfg in [
        json!({"tools":"none"}),
        json!({"tools":"none","trivy-cache-path":"/"}),
    ] {
        same(
            &f.plan(cfg, json!({}), json!({}))?["tools"],
            &json!([]),
            "none",
        )?;
    }
    for cfg in [json!({"tools":"node"}), json!({"python-manager":"poetry"})] {
        ensure!(
            f.plan(cfg, json!({}), json!({})).is_err(),
            "invalid selection accepted"
        );
    }
    Ok(())
}

fn paths(f: &Fixture, root: &Path) -> Result<()> {
    let p=f.plan(json!({"tools":"cargo python bun trivy","python-manager":"uv","cargo-target":"true","cargo-cache-path":"custom/cargo","uv-cache-path":"custom/uv"}),json!({}),json!({"CARGO_HOME":"/unused","UV_CACHE_DIR":"/unused","BUN_INSTALL_CACHE_DIR":"/bun-cache","XDG_CACHE_HOME":"/xdg","CARGO_TARGET_DIR":"out"}))?;
    let cargo = ["registry/index", "registry/cache", "git/db"]
        .map(|s| format!("custom/cargo/{s}"))
        .join("\n");
    same(&p["caches"]["cargo"]["path"], &json!(cargo), "Cargo paths")?;
    for (tool, path) in [
        ("uv", PathBuf::from("custom/uv")),
        ("bun", PathBuf::from("/bun-cache")),
        ("trivy", PathBuf::from("/xdg/trivy")),
        ("cargo-target", PathBuf::from("out")),
    ] {
        same(&p["caches"][tool]["path"], &json!(path), tool)?;
    }
    same(
        &p["exports"]["CARGO_HOME"],
        &json!(f.root().join("custom/cargo")),
        "Cargo export",
    )?;
    let other = Fixture::new(root)?;
    let config = json!({"tools":"cargo trivy", "cargo-target":"true"});
    let one = f.plan(config.clone(), json!({}), json!({}))?;
    let two = other.plan(config, json!({}), json!({}))?;
    same(
        &one["caches"],
        &two["caches"],
        "portable workspace and home archive identity",
    )?;
    different(
        &one["exports"],
        &two["exports"],
        "exports retain each runner's absolute paths",
    )?;
    let temp_plan = |fixture: &Fixture| -> Result<Value> {
        let workspace = fixture.root().join("work/repo/repo");
        let temporary = fixture.root().join("work/_temp");
        fs::create_dir_all(&workspace)?;
        for name in ["devenv.nix", "devenv.yaml", "devenv.lock"] {
            fs::write(workspace.join(name), "{}")?;
        }
        fixture.plan(
            json!({"tools":"trivy", "trivy-cache-path":temporary.join("cache/trivy")}),
            json!({"workspace":workspace}),
            json!({"RUNNER_TEMP":temporary}),
        )
    };
    let first = temp_plan(f)?;
    let second = temp_plan(&other)?;
    same(
        &first["caches"],
        &second["caches"],
        "portable runner temp archive identity",
    )?;
    same(
        &first["caches"]["trivy"]["path"],
        &json!("../../_temp/cache/trivy"),
        "temp path relative to checkout",
    )?;
    for path in ["/\nINJECT=yes", "/"] {
        ensure!(
            f.plan(
                json!({"tools":"trivy","trivy-cache-path":path}),
                json!({}),
                json!({})
            )
            .is_err(),
            "invalid cache directory accepted"
        );
    }
    Ok(())
}
