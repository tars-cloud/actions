use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    path::{Component, Path, PathBuf},
    process::Command,
};
use toml_edit::{DocumentMut, value};

fn setting(name: &str, default: &str) -> String {
    env::var(name).unwrap_or_else(|_| default.to_owned())
}

fn run(cwd: &Path, program: &str, args: &[&str]) -> Result<String> {
    let output = Command::new(program)
        .args(args)
        .current_dir(cwd)
        .output()
        .with_context(|| format!("start {program}"))?;
    ensure!(
        output.status.success(),
        "{program} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

fn execute(cwd: &Path, program: &str, args: &[String]) -> Result<()> {
    let status = Command::new(program).args(args).current_dir(cwd).status()?;
    ensure!(
        status.success(),
        "{program} failed ({status}); no baseline was promoted"
    );
    Ok(())
}

fn sha(value: &str) -> Result<()> {
    ensure!(
        matches!(value.len(), 40 | 64) && value.bytes().all(|b| b.is_ascii_hexdigit()),
        "expected a full commit SHA"
    );
    Ok(())
}

fn safe_relative(path: &Path) -> Result<()> {
    ensure!(
        !path.is_absolute()
            && path
                .components()
                .all(|c| matches!(c, Component::Normal(_) | Component::CurDir)),
        "path must stay inside the checkout"
    );
    Ok(())
}

fn validate_tool_version(version: &str) -> Result<()> {
    let parsed = semver::Version::parse(version).context("invalid cargo-crap version")?;
    ensure!(
        (parsed.major > 0 || parsed.minor >= 6) && parsed.pre.is_empty(),
        "Analysis contract v1 supports stable cargo-crap 0.6.0 or newer; found {version}"
    );
    Ok(())
}

fn locked_tool_version(metadata: &Value) -> Result<&str> {
    let members = metadata["workspace_members"]
        .as_array()
        .context("Cargo metadata workspace members")?;
    let packages = metadata["packages"]
        .as_array()
        .context("Cargo metadata packages")?;
    let nodes = metadata["resolve"]["nodes"]
        .as_array()
        .context("Cargo metadata resolved dependencies")?;
    let mut tools = BTreeSet::new();
    for node in nodes.iter().filter(|node| members.contains(&node["id"])) {
        for dependency in node["deps"]
            .as_array()
            .context("resolved workspace dependencies")?
        {
            for package in packages.iter().filter(|package| {
                package["id"] == dependency["pkg"] && package["name"] == "cargo-crap"
            }) {
                ensure!(
                    package["source"] == "registry+https://github.com/rust-lang/crates.io-index",
                    "Cargo-declared cargo-crap must come from crates.io; provide Git/path tools through the selected environment"
                );
                tools.insert(
                    package["version"]
                        .as_str()
                        .context("locked cargo-crap version")?,
                );
            }
        }
    }
    ensure!(
        tools.len() == 1,
        "Declare one cargo-crap version as a workspace member dependency or dev-dependency and update Cargo.lock; workspace.dependencies must be inherited by a member"
    );
    let version = tools
        .into_iter()
        .next()
        .context("locked cargo-crap version")?;
    validate_tool_version(version).context("unsupported cargo-crap resolved by Cargo.lock")?;
    Ok(version)
}

fn effective_config(input: &str, threshold: f64, epsilon: f64) -> Result<String> {
    let mut config = input.parse::<DocumentMut>()?;
    // These options affect the population of scored functions, not just presentation.
    for key in [
        "top",
        "min",
        "duplicates",
        "show_unchanged",
        "show-unchanged",
    ] {
        config.remove(key);
    }
    config["fail-above"] = value(false);
    config["fail-regression"] = value(false);
    config["missing"] = value("pessimistic");
    config["sort"] = value("file");
    config["threshold"] = value(threshold);
    config["epsilon"] = value(epsilon);
    Ok(config.to_string())
}

fn validate(report: &Value, delta: bool) -> Result<()> {
    let schema: Value = serde_json::from_str(if delta {
        include_str!("../../../composite/cargo-crap/scripts/schemas/delta-v2.json")
    } else {
        include_str!("../../../composite/cargo-crap/scripts/schemas/report-v1.json")
    })?;
    let duplicates: Value = serde_json::from_str(include_str!(
        "../../../composite/cargo-crap/scripts/schemas/duplicates-v1.json"
    ))?;
    let registry = jsonschema::Registry::new()
        .add(
            "https://raw.githubusercontent.com/minikin/cargo-crap/main/schemas/duplicates-v1.json",
            duplicates,
        )?
        .prepare()?;
    let validator = jsonschema::options()
        .with_registry(&registry)
        .offline()
        .build(&schema)?;
    ensure!(
        validator.is_valid(report),
        "invalid cargo-crap report: {:?}",
        validator
            .iter_errors(report)
            .map(|e| e.to_string())
            .collect::<Vec<_>>()
    );
    validate_tool_version(
        report["version"]
            .as_str()
            .context("cargo-crap report version")?,
    )?;
    ensure!(
        !report["entries"].as_array().context("entries")?.is_empty(),
        "analysis contains no functions"
    );
    ensure!(
        report["diagnostics"]["matched_files"].as_u64().unwrap_or(0) > 0,
        "no source/LCOV overlap; check coverage scope and source paths"
    );
    Ok(())
}

fn normalize(report: &mut Value, root: &Path, workspace: &Path) -> Result<()> {
    fn path(v: &mut Value, root: &Path, workspace: &Path) -> Result<()> {
        let original = Path::new(v.as_str().context("source path")?);
        let absolute = if original.is_absolute() {
            original.to_path_buf()
        } else {
            safe_relative(original)?;
            workspace.join(original)
        };
        let relative = absolute
            .strip_prefix(root)
            .context("report path outside analysis checkout")?;
        safe_relative(relative)?;
        *v = json!(relative.to_str().context("UTF-8 source path")?);
        Ok(())
    }
    for key in ["entries", "removed"] {
        if let Some(entries) = report.get_mut(key).and_then(Value::as_array_mut) {
            for entry in entries.iter_mut() {
                path(&mut entry["file"], root, workspace)?;
                if let Some(previous) = entry.get_mut("previous_file") {
                    path(previous, root, workspace)?;
                }
            }
            entries.sort_by_key(|e| {
                (
                    e["file"].to_string(),
                    e["function"].to_string(),
                    e["line"].as_u64(),
                )
            });
        }
    }
    for side in ["source_only", "lcov_only"] {
        if let Some(paths) = report["diagnostics"][side]["examples"].as_array_mut() {
            for entry in paths {
                let original = Path::new(entry.as_str().context("diagnostic path")?);
                if original.is_absolute() && !original.starts_with(root) {
                    *entry = json!(format!(
                        "<external>/{}",
                        original
                            .file_name()
                            .context("external source name")?
                            .to_string_lossy()
                    ));
                } else {
                    path(entry, root, workspace)?;
                }
            }
        }
    }
    Ok(())
}

fn verdict(delta: &Value, threshold: f64, epsilon: f64) -> Result<Value> {
    let entries = delta["entries"].as_array().context("delta entries")?;
    let mut regressed = 0;
    let mut improved = 0;
    let mut new = 0;
    let mut new_above = 0;
    let mut debt = 0;
    for entry in entries {
        let score = entry["crap"].as_f64().context("score")?;
        match entry["status"].as_str().context("status")? {
            "new" => {
                new += 1;
                if score > threshold {
                    new_above += 1;
                }
            }
            "regressed" => {
                ensure!(
                    entry["delta"].as_f64().context("regression delta")? > epsilon,
                    "inconsistent regression classification"
                );
                regressed += 1;
            }
            "improved" => improved += 1,
            "moved" | "unchanged" => {}
            other => bail!("unsupported delta status: {other}"),
        }
        if score > threshold && entry["status"] != "new" {
            debt += 1;
        }
    }
    Ok(classify(
        json!({"regressed":regressed, "improved":improved, "new":new, "new_above":new_above, "existing_debt":debt, "removed":delta["removed"].as_array().context("removed")?.len()}),
    ))
}

fn classify(mut result: Value) -> Value {
    let above =
        result["new_above"].as_u64().unwrap_or(0) + result["existing_debt"].as_u64().unwrap_or(0);
    let (quality, severity) = match (above, result["regressed"].as_u64().unwrap_or(0)) {
        (0, 0) => ("pass", "info"),
        (0, _) => ("pass", "warning"),
        _ => ("fail", "error"),
    };
    result["quality"] = json!(quality);
    result["severity"] = json!(severity);
    result["above_threshold"] = json!(above);
    result
}

fn absolute_verdict(report: &Value, threshold: f64) -> Result<Value> {
    let debt = report["entries"]
        .as_array()
        .context("entries")?
        .iter()
        .filter(|entry| entry["crap"].as_f64().unwrap_or(0.0) > threshold)
        .count();
    Ok(classify(
        json!({"regressed":0,"improved":0,"new":0,"new_above":0,"existing_debt":debt,"removed":0}),
    ))
}

fn write_json(path: &Path, value: &Value) -> Result<()> {
    fs::write(path, format!("{}\n", serde_json::to_string_pretty(value)?))?;
    Ok(())
}

fn read_json(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}

fn prepare_absolute_report(path: &Path, directory: &Path, workspace: &Path) -> Result<Value> {
    let mut report = read_json(path)?;
    validate(&report, false)?;
    normalize(&mut report, directory, workspace)?;
    write_json(path, &report)?;
    Ok(report)
}

fn prepare_comparison_baseline(input: &Path, output: &Path, checkout: &Path) -> Result<()> {
    // Stored paths are checkout-relative; Cargo resolves baseline paths against its workspace.
    let mut report = read_json(input)?;
    for entry in report["entries"]
        .as_array_mut()
        .context("baseline entries")?
    {
        let relative = Path::new(entry["file"].as_str().context("baseline source path")?);
        safe_relative(relative)?;
        entry["file"] = json!(checkout.join(relative));
    }
    write_json(output, &report)
}

fn prepare_badge(path: &Path) -> Result<()> {
    let mut badge = read_json(path)?;
    if badge["color"] == "yellow" {
        badge["color"] = json!("orange");
    }
    write_json(path, &badge)
}

fn digest(path: &Path) -> Result<String> {
    Ok(run(
        Path::new("/"),
        "sha256sum",
        &[path.to_str().context("hash path")?],
    )?
    .split_whitespace()
    .next()
    .context("hash")?
    .to_owned())
}

fn digest_bytes(bytes: &[u8]) -> Result<String> {
    use std::io::Write;
    let mut child = Command::new("sha256sum")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .context("start sha256sum")?;
    child
        .stdin
        .take()
        .context("sha256sum stdin")?
        .write_all(bytes)?;
    let output = child.wait_with_output()?;
    ensure!(
        output.status.success(),
        "sha256sum failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?
        .split_whitespace()
        .next()
        .context("hash")?
        .to_owned())
}

fn replace_toml_value(target: &mut toml_edit::Value, text: &str) {
    let mut updated = toml_edit::Value::from(text);
    *updated.decor_mut() = target.decor().clone();
    *target = updated;
}

fn normalize_cargo_lock(contents: &str) -> Option<String> {
    let mut lock = contents.parse::<DocumentMut>().ok()?;
    let Some(packages) = lock
        .get_mut("package")
        .and_then(toml_edit::Item::as_array_of_tables_mut)
    else {
        return Some(lock.to_string());
    };
    let mut local = BTreeSet::new();
    for package in packages.iter_mut() {
        if !package.contains_key("source")
            && let (Some(name), Some(version)) = (
                package.get("name").and_then(toml_edit::Item::as_str),
                package.get("version").and_then(toml_edit::Item::as_str),
            )
        {
            local.insert((name.to_owned(), version.to_owned()));
            if let Some(target) = package
                .get_mut("version")
                .and_then(toml_edit::Item::as_value_mut)
            {
                replace_toml_value(target, "0.0.0");
            }
        }
    }
    for package in packages.iter_mut() {
        let Some(dependencies) = package
            .get_mut("dependencies")
            .and_then(toml_edit::Item::as_array_mut)
        else {
            continue;
        };
        for dependency in dependencies.iter_mut() {
            if let Some((name, version)) = dependency.as_str().and_then(|s| s.split_once(' '))
                && !version.contains(' ')
                && local.contains(&(name.to_owned(), version.to_owned()))
            {
                let replacement = format!("{name} 0.0.0");
                replace_toml_value(dependency, &replacement);
            }
        }
    }
    Some(lock.to_string())
}

fn normalize_manifest_version(item: &mut toml_edit::Item) {
    if let Some(target) = item.as_value_mut()
        && target.is_str()
    {
        replace_toml_value(target, "0.0.0");
    }
}

fn normalize_path_dependencies(item: &mut toml_edit::Item) {
    let Some(table) = item.as_table_like_mut() else {
        return;
    };
    for section in ["dependencies", "dev-dependencies", "build-dependencies"] {
        let Some(dependencies) = table
            .get_mut(section)
            .and_then(toml_edit::Item::as_table_like_mut)
        else {
            continue;
        };
        for (_, dependency) in dependencies.iter_mut() {
            let Some(dependency) = dependency.as_table_like_mut() else {
                continue;
            };
            if dependency.contains_key("path")
                && let Some(version) = dependency
                    .get_mut("version")
                    .and_then(toml_edit::Item::as_value_mut)
                && let Some(requirement) = version.as_str()
            {
                let prefix = ["=", "~", "^"]
                    .into_iter()
                    .find(|op| requirement.starts_with(op))
                    .unwrap_or("");
                let replacement = format!("{prefix}0.0.0");
                replace_toml_value(version, &replacement);
            }
        }
    }
    if let Some(workspace) = table.get_mut("workspace") {
        normalize_path_dependencies(workspace);
    }
    if let Some(targets) = table
        .get_mut("target")
        .and_then(toml_edit::Item::as_table_like_mut)
    {
        for (_, target) in targets.iter_mut() {
            normalize_path_dependencies(target);
        }
    }
}

fn normalize_cargo_manifest(contents: &str) -> Option<String> {
    let mut manifest = contents.parse::<DocumentMut>().ok()?;
    if let Some(version) = manifest
        .get_mut("workspace")
        .and_then(|w| w.get_mut("package"))
        .and_then(|p| p.get_mut("version"))
    {
        normalize_manifest_version(version);
    }
    if let Some(version) = manifest
        .get_mut("package")
        .and_then(|p| p.get_mut("version"))
    {
        normalize_manifest_version(version);
    }
    normalize_path_dependencies(manifest.as_item_mut());
    Some(manifest.to_string())
}

fn config_from(project: &Path, root: &Path) -> Result<String> {
    let mut directory = project;
    loop {
        let path = directory.join(".cargo-crap.toml");
        if path.exists() {
            ensure!(
                path.canonicalize()?.starts_with(root),
                "scoring config escapes checkout"
            );
            return Ok(fs::read_to_string(path)?);
        }
        if directory == root {
            return Ok(String::new());
        }
        directory = directory
            .parent()
            .context("configuration outside repository")?;
    }
}

fn cargo_configs(project: &Path, root: &Path) -> Result<BTreeMap<PathBuf, String>> {
    let mut files = BTreeMap::new();
    let mut directory = project;
    loop {
        for name in [".cargo/config", ".cargo/config.toml"] {
            let file = directory.join(name);
            if file.is_file() {
                ensure!(
                    file.canonicalize()?.starts_with(root),
                    "Cargo config escapes checkout"
                );
                files.insert(
                    file.strip_prefix(root)?.to_path_buf(),
                    fs::read_to_string(file)?,
                );
            }
        }
        if directory == root {
            break;
        }
        directory = directory
            .parent()
            .context("Cargo configuration outside repository")?;
    }
    Ok(files)
}

fn apply_cargo_configs(
    directory: &Path,
    relative: &Path,
    selected: &BTreeMap<PathBuf, String>,
) -> Result<()> {
    let mut project = directory.join(relative);
    loop {
        let cargo = project.join(".cargo");
        if fs::symlink_metadata(&cargo).is_ok() {
            ensure!(
                !fs::symlink_metadata(&cargo)?.file_type().is_symlink(),
                "Cargo config directory must not be a symlink"
            );
            for name in ["config", "config.toml"] {
                let file = cargo.join(name);
                if fs::symlink_metadata(&file).is_ok() {
                    fs::remove_file(file)?;
                }
            }
        }
        if project == directory {
            break;
        }
        project = project
            .parent()
            .context("Cargo config outside checkout")?
            .to_path_buf();
    }
    for (file, content) in selected {
        let path = directory.join(file);
        fs::create_dir_all(path.parent().context("Cargo config parent")?)?;
        fs::write(path, content)?;
    }
    Ok(())
}

fn write_scoring_config(directory: &Path, config: &str) -> Result<()> {
    let file = directory.join(".cargo-crap.toml");
    if fs::symlink_metadata(&file).is_ok() {
        fs::remove_file(&file)?;
    }
    fs::write(file, config)?;
    Ok(())
}

fn validate_merge_policy(mode: &str, flags: &str) -> Result<()> {
    ensure!(
        matches!(mode, "any" | "all"),
        "llvm-profile-merge-failure-mode must be any or all"
    );
    ensure!(
        !flags.split_ascii_whitespace().any(|flag| {
            flag.starts_with('@')
                || (flag.starts_with('-')
                    && flag.trim_start_matches('-').starts_with("failure-mode"))
        }),
        "LLVM_PROFDATA_FLAGS must not set failure-mode or use response files; use llvm-profile-merge-failure-mode"
    );
    Ok(())
}

fn merge_policy() -> Result<String> {
    let mode = setting("CRAP_LLVM_PROFILE_MERGE_FAILURE_MODE", "any");
    validate_merge_policy(&mode, &setting("LLVM_PROFDATA_FLAGS", ""))?;
    Ok(mode)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BootstrapMode {
    Auto,
    True,
    False,
}

fn parse_bootstrap_mode(value: &str) -> Result<BootstrapMode> {
    match value {
        "" | "auto" => Ok(BootstrapMode::Auto),
        "true" => Ok(BootstrapMode::True),
        "false" => Ok(BootstrapMode::False),
        _ => bail!("bootstrapped must be auto, true or false"),
    }
}

struct Analysis<'a> {
    root: &'a Path,
    relative: &'a Path,
    output: &'a Path,
    config: &'a str,
    cargo_configs: BTreeMap<PathBuf, String>,
    merge_failure_mode: &'a str,
    bootstrapped: BootstrapMode,
    threshold: f64,
    epsilon: f64,
    packages: Vec<String>,
    features: Vec<String>,
}

impl Analysis<'_> {
    fn coverage(&self, project: &Path, label: &str, reports: &Path) -> Result<()> {
        let lcov = reports.join("lcov.info");
        let mut scope = if self.packages.is_empty() {
            vec!["--workspace".to_owned()]
        } else {
            self.packages
                .iter()
                .flat_map(|p| ["--package".into(), p.clone()])
                .collect()
        };
        if !self.features.is_empty() {
            scope.extend(["--features".into(), self.features.join(",")]);
        }
        let mut args = vec!["llvm-cov".into(), "--locked".into()];
        args.extend(scope);
        args.extend([
            "--failure-mode".into(),
            self.merge_failure_mode.into(),
            "--lcov".into(),
            "--output-path".into(),
            lcov.display().to_string(),
        ]);
        let status = Command::new("cargo")
            .args(&args)
            .current_dir(project)
            .env(
                "CARGO_TARGET_DIR",
                self.output.join(format!("{label}-target")),
            )
            .env(
                "CARGO_LLVM_COV_TARGET_DIR",
                self.output.join(format!("{label}-target")),
            )
            .env("CARGO_LLVM_COV_SETUP", "no")
            .status()?;
        ensure!(
            status.success(),
            "coverage failed ({status}); no score gate evaluated"
        );
        let trace = fs::read_to_string(&lcov).context("coverage backend did not produce LCOV")?;
        ensure!(
            trace.contains("SF:") && trace.contains("DA:") && trace.contains("end_of_record"),
            "empty or malformed LCOV"
        );
        Ok(())
    }

    fn measure(&self, revision: &str, label: &str, baseline: Option<&Path>) -> Result<Value> {
        sha(revision)?;
        let directory = self.output.join(label);
        execute(
            self.root,
            "git",
            &[
                "clone".into(),
                "--quiet".into(),
                "--no-hardlinks".into(),
                "--no-checkout".into(),
                self.root.display().to_string(),
                directory.display().to_string(),
            ],
        )?;
        execute(
            &directory,
            "git",
            &[
                "checkout".into(),
                "--quiet".into(),
                "--detach".into(),
                revision.into(),
            ],
        )?;
        let project = directory.join(self.relative).canonicalize()?;
        ensure!(
            project.starts_with(&directory),
            "working-directory escapes analysis checkout"
        );
        apply_cargo_configs(&directory, self.relative, &self.cargo_configs)?;
        write_scoring_config(&directory, self.config)?;
        write_scoring_config(&project, self.config)?;
        let reports = self.output.join(format!("{label}-reports"));
        fs::create_dir_all(&reports)?;
        let lcov = reports.join("lcov.info");
        self.coverage(&project, label, &reports)?;
        let metadata: Value = serde_json::from_str(&run(
            &project,
            "cargo",
            &["metadata", "--locked", "--no-deps", "--format-version", "1"],
        )?)?;
        let workspace = PathBuf::from(
            metadata["workspace_root"]
                .as_str()
                .context("Cargo workspace root")?,
        )
        .canonicalize()?;
        ensure!(
            workspace.starts_with(&directory),
            "Cargo workspace escapes analysis checkout"
        );
        let mut scoring = vec![
            "crap".into(),
            "--lcov".into(),
            lcov.display().to_string(),
            "--threshold".into(),
            self.threshold.to_string(),
            "--epsilon".into(),
            self.epsilon.to_string(),
        ];
        if self.packages.is_empty() {
            scoring.push("--workspace".into());
        }
        for package in &self.packages {
            scoring.extend(["--package".into(), package.clone()]);
        }
        let absolute_file = reports.join("absolute.json");
        let render = |format: &str, path: &Path, base: Option<&Path>| -> Result<()> {
            let mut args = scoring.clone();
            args.extend([
                "--format".into(),
                format.into(),
                "--output".into(),
                path.display().to_string(),
            ]);
            if let Some(base) = base {
                args.extend(["--baseline".into(), base.display().to_string()]);
            }
            execute(&project, "cargo", &args)
        };
        render("json", &absolute_file, None)?;
        let absolute = prepare_absolute_report(&absolute_file, &directory, &workspace)?;
        let badge_file = reports.join("crap-badge.json");
        render("shields", &badge_file, None)?;
        prepare_badge(&badge_file)?;
        let result = if let Some(base) = baseline {
            let comparison_file = self
                .output
                .join(format!("{label}-comparison-baseline.json"));
            prepare_comparison_baseline(base, &comparison_file, &directory)?;
            let delta_file = reports.join("delta.json");
            render("json", &delta_file, Some(&comparison_file))?;
            let mut delta = read_json(&delta_file)?;
            validate(&delta, true)?;
            normalize(&mut delta, &directory, &workspace)?;
            write_json(&delta_file, &delta)?;
            verdict(&delta, self.threshold, self.epsilon)?
        } else {
            absolute_verdict(&absolute, self.threshold)?
        };
        Ok(result)
    }
}

fn git_blob_exists(root: &Path, revision: &str, path: &Path) -> Result<bool> {
    safe_relative(path)?;
    let spec = format!("{revision}:{}", path.to_str().context("UTF-8 git path")?);
    let output = Command::new("git")
        .args(["cat-file", "-t", &spec])
        .current_dir(root)
        .output()?;
    Ok(output.status.success() && output.stdout.trim_ascii() == b"blob")
}

fn is_bootstrapped(
    root: &Path,
    revision: &str,
    relative: &Path,
    mode: BootstrapMode,
) -> Result<bool> {
    if !git_blob_exists(root, revision, &relative.join("Cargo.toml"))? {
        return Ok(false);
    }
    match mode {
        BootstrapMode::True => Ok(true),
        BootstrapMode::False => Ok(false),
        BootstrapMode::Auto => Ok(git_blob_exists(
            root,
            "refs/heads/crap",
            Path::new("baseline.json"),
        )? || git_blob_exists(
            root,
            "refs/remotes/origin/crap",
            Path::new("baseline.json"),
        )?),
    }
}

fn git_nul_lines(root: &Path, args: &[&str]) -> Result<Vec<String>> {
    let output = Command::new("git").args(args).current_dir(root).output()?;
    ensure!(
        output.status.success(),
        "git failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|entry| !entry.is_empty())
        .map(|entry| Ok(std::str::from_utf8(entry)?.to_owned()))
        .collect()
}

fn git_blob_text(root: &Path, revision: &str, path: &str) -> Option<String> {
    if !git_blob_exists(root, revision, Path::new(path)).ok()? {
        return None;
    }
    let spec = format!("{revision}:{path}");
    let output = Command::new("git")
        .args(["show", &spec])
        .current_dir(root)
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8(output.stdout).ok())
        .flatten()
}

fn is_ancestor(root: &Path, ancestor: &str, descendant: &str) -> bool {
    Command::new("git")
        .args(["merge-base", "--is-ancestor", ancestor, descendant])
        .current_dir(root)
        .status()
        .is_ok_and(|status| status.success())
}

fn subdir_crates(root: &Path, relative: &Path, revisions: &[&str]) -> Result<BTreeSet<PathBuf>> {
    let mut crates = BTreeSet::new();
    for revision in revisions {
        for entry in git_nul_lines(root, &["ls-tree", "-r", "--name-only", "-z", revision])? {
            let path = Path::new(&entry);
            if path.file_name().and_then(|n| n.to_str()) == Some("Cargo.toml")
                && let Some(parent) = path.parent()
                && !parent.as_os_str().is_empty()
                && parent != relative
            {
                crates.insert(parent.to_path_buf());
            }
        }
    }
    Ok(crates)
}

fn is_relevant_source_or_config(path: &Path, relative: &Path, crates: &BTreeSet<PathBuf>) -> bool {
    if path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "rs" | "nix"
                    | "c"
                    | "cc"
                    | "cpp"
                    | "cxx"
                    | "h"
                    | "hh"
                    | "hpp"
                    | "s"
                    | "proto"
                    | "wit"
            )
        })
    {
        return true;
    }
    if path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            matches!(
                name,
                "devenv.yaml"
                    | "devenv.lock"
                    | "flake.lock"
                    | "rust-toolchain"
                    | "rust-toolchain.toml"
                    | "secretspec.toml"
                    | ".cargo-crap.toml"
                    | "build.rs"
            )
        })
    {
        return true;
    }
    if path.components().any(|c| c.as_os_str() == ".cargo")
        || path.starts_with(".github/workflows")
        || path.starts_with("composite")
        || crates.iter().any(|dir| path.starts_with(dir))
    {
        return true;
    }
    let scoped = path.strip_prefix(relative).unwrap_or(path);
    [
        "src", "tests", "benches", "examples", "testdata", "fixtures",
    ]
    .iter()
    .any(|dir| path.starts_with(dir) || scoped.starts_with(dir))
}

fn path_affects_analysis(
    root: &Path,
    relative: &Path,
    crates: &BTreeSet<PathBuf>,
    from: &str,
    to: &str,
    path_str: &str,
) -> bool {
    let path = Path::new(path_str);
    if path.file_name().and_then(|n| n.to_str()) == Some("Cargo.toml") {
        return !git_blob_text(root, from, path_str)
            .and_then(|text| normalize_cargo_manifest(&text))
            .zip(git_blob_text(root, to, path_str).and_then(|text| normalize_cargo_manifest(&text)))
            .is_some_and(|(left, right)| left == right);
    }
    if path.file_name().and_then(|n| n.to_str()) == Some("Cargo.lock") {
        return !git_blob_text(root, from, path_str)
            .and_then(|text| normalize_cargo_lock(&text))
            .zip(git_blob_text(root, to, path_str).and_then(|text| normalize_cargo_lock(&text)))
            .is_some_and(|(left, right)| left == right);
    }
    is_relevant_source_or_config(path, relative, crates)
}

fn inputs_unchanged(root: &Path, relative: &Path, from: &str, to: &str) -> Result<bool> {
    if from == to {
        return Ok(true);
    }
    if !is_ancestor(root, from, to) {
        return Ok(false);
    }
    let changed = git_nul_lines(root, &["diff", "--name-only", "-z", from, to])?;
    if changed.is_empty() {
        return Ok(true);
    }
    let crates = subdir_crates(root, relative, &[from, to])?;
    Ok(!changed
        .iter()
        .any(|path| path_affects_analysis(root, relative, &crates, from, to, path)))
}

fn unchanged_delta(report: &Value) -> Result<Value> {
    let entries: Vec<Value> = report["entries"]
        .as_array()
        .context("baseline entries")?
        .iter()
        .map(|entry| {
            let mut item = entry.clone();
            item["baseline_crap"] = entry["crap"].clone();
            item["delta"] = json!(0.0);
            item["status"] = json!("unchanged");
            item
        })
        .collect();
    let mut delta = json!({
        "version": report["version"],
        "entries": entries,
        "removed": [],
    });
    if let Some(diagnostics) = report.get("diagnostics") {
        delta["diagnostics"] = diagnostics.clone();
    }
    if let Some(try_weight) = report.get("try_weight") {
        delta["try_weight"] = try_weight.clone();
    }
    validate(&delta, true)?;
    Ok(delta)
}

fn comparison_baseline<'a>(
    operation: &str,
    baseline_source: &str,
    baseline: &'a Path,
) -> Option<&'a Path> {
    (operation == "compare" && baseline_source != "bootstrap").then_some(baseline)
}

fn finalize_verdict(
    mut result: Value,
    revision: &str,
    baseline_sha: &str,
    baseline_source: &str,
    strict_bootstrap: bool,
) -> Value {
    if baseline_source == "bootstrap" && (!strict_bootstrap || result["quality"] == "pass") {
        result["quality"] = json!("pass");
        result["severity"] = json!("warning");
    }
    result["complete"] = json!(true);
    result["commit"] = json!(revision);
    result["baseline_commit"] = json!(baseline_sha);
    result["baseline_source"] = json!(baseline_source);
    result["strict_bootstrap"] = json!(strict_bootstrap);
    result
}

fn analyze() -> Result<()> {
    let project = env::current_dir()?.canonicalize()?;
    let root =
        PathBuf::from(run(&project, "git", &["rev-parse", "--show-toplevel"])?).canonicalize()?;
    let relative = project.strip_prefix(&root)?;
    let revision = setting("CRAP_COMMIT", "");
    sha(&revision)?;
    ensure!(
        run(&root, "git", &["rev-parse", "HEAD"])? == revision,
        "checkout does not match commit-sha"
    );
    let baseline_sha = setting("CRAP_BASELINE_COMMIT", "");
    let operation = setting("CRAP_OPERATION", "measure");
    ensure!(
        matches!(operation.as_str(), "measure" | "compare"),
        "operation must be measure or compare"
    );
    let threshold: f64 = setting("CRAP_THRESHOLD", "30").parse()?;
    let epsilon: f64 = setting("CRAP_EPSILON", "0.01").parse()?;
    let strict_bootstrap: bool = setting("CRAP_STRICT_BOOTSTRAP", "false")
        .parse()
        .context("strict-bootstrap must be true or false")?;
    ensure!(
        threshold.is_finite() && threshold >= 1.0 && epsilon.is_finite() && epsilon >= 0.0,
        "invalid threshold or epsilon"
    );
    let bootstrapped = parse_bootstrap_mode(&setting("CRAP_BOOTSTRAPPED", "auto"))?;
    let merge_failure_mode = merge_policy()?;
    let list = |name| -> Result<Vec<String>> {
        let entries: Vec<String> = serde_json::from_str(&setting(name, "[]"))?;
        ensure!(
            entries
                .iter()
                .all(|e| !e.is_empty() && !e.starts_with('-') && !e.contains(['\n', '\r'])),
            "invalid scope list"
        );
        Ok(entries)
    };
    let packages = list("CRAP_PACKAGES")?;
    let features = list("CRAP_FEATURES")?;
    let config = effective_config(&config_from(&project, &root)?, threshold, epsilon)?;
    let cargo_configurations = cargo_configs(&project, &root)?;
    let output = PathBuf::from(setting("RUNNER_TEMP", "/tmp"))
        .join(format!("cargo-crap-{}", std::process::id()));
    fs::create_dir(&output)?;
    let declarations = declarations(&project, &root, &cargo_configurations)?;
    let flags = compiler_flags();
    let llvm_policy = json!({"failure_mode":merge_failure_mode,"profdata_flags":setting("LLVM_PROFDATA_FLAGS", "")});
    let profile = json!({"contract":1, "action": setting("CRAP_ACTION_REVISION", ""), "compiler":run(&project,"rustc", &["-vV"] )?, "coverage_tool": "llvm-cov", "coverage_version":run(&project,"cargo", &["llvm-cov","--version"] )?, "llvm_profile_merge":llvm_policy, "cargo_crap":run(&project,"cargo", &["crap","--version"] )?, "config":config, "packages":packages,"features":features,"environment":setting("ENVIRONMENT_TYPE","devenv"), "shell":setting("FLAKE_SHELL",".#default"), "declarations":declarations,"flags": flags});
    let analysis = Analysis {
        root: &root,
        relative,
        output: &output,
        config: &config,
        cargo_configs: cargo_configurations,
        merge_failure_mode: &merge_failure_mode,
        bootstrapped,
        threshold,
        epsilon,
        packages,
        features,
    };
    let (baseline_source, result, reused_from) =
        analysis.evaluate(&operation, &revision, &baseline_sha, &profile)?;
    fs::copy(
        output.join("current-reports/absolute.json"),
        output.join("baseline.json"),
    )?;
    fs::copy(
        output.join("current-reports/crap-badge.json"),
        output.join("crap-badge.json"),
    )?;
    let metadata = json!({"complete":true,"operation":operation,"commit":revision,"baseline_commit":baseline_sha,"baseline_source":baseline_source,"profile":profile,"baseline_hash":digest(&output.join("baseline.json"))?,"badge_hash":digest(&output.join("crap-badge.json"))?,"run_id":setting("GITHUB_RUN_ID",""),"head_commit":setting("CRAP_HEAD_COMMIT","")});
    write_json(&output.join("metadata.json"), &metadata)?;
    let result = finalize_verdict(
        result,
        &revision,
        &baseline_sha,
        baseline_source,
        strict_bootstrap,
    );
    write_json(&output.join("result.json"), &result)?;
    let summary = summary(
        &analysis,
        &result,
        &revision,
        &baseline_sha,
        baseline_source,
        &operation,
        reused_from.as_deref(),
    )?;
    publish(&output, &result, &summary)
}

fn declaration_digest(name: &str, file: &Path) -> Result<String> {
    if name == "Cargo.lock"
        && let Ok(contents) = fs::read_to_string(file)
        && let Some(normalized) = normalize_cargo_lock(&contents)
    {
        return digest_bytes(normalized.as_bytes());
    }
    digest(file)
}

fn declarations(
    project: &Path,
    root: &Path,
    cargo_configurations: &BTreeMap<PathBuf, String>,
) -> Result<serde_json::Map<String, Value>> {
    let mut declarations = serde_json::Map::new();
    for name in [
        "devenv.nix",
        "devenv.yaml",
        "devenv.lock",
        "flake.nix",
        "flake.lock",
        "rust-toolchain.toml",
        "rust-toolchain",
        ".cargo/config.toml",
        "Cargo.lock",
    ] {
        let file = project.join(name);
        if file.is_file() {
            declarations.insert(name.into(), json!(declaration_digest(name, &file)?));
        }
    }
    for file in cargo_configurations.keys() {
        declarations.insert(file.display().to_string(), json!(digest(&root.join(file))?));
    }
    Ok(declarations)
}

fn compiler_flags() -> BTreeMap<String, String> {
    env::vars()
        .filter(|(key, _)| {
            [
                "RUSTFLAGS",
                "RUSTDOCFLAGS",
                "CARGO_ENCODED_RUSTFLAGS",
                "CARGO_ENCODED_RUSTDOCFLAGS",
                "CARGO_BUILD_TARGET",
                "RUSTC",
                "RUSTC_WRAPPER",
                "RUSTC_WORKSPACE_WRAPPER",
                "LLVM_COV",
                "LLVM_PROFDATA",
            ]
            .contains(&key.as_str())
                || key.starts_with("CARGO_PROFILE_")
                || (key.starts_with("CARGO_TARGET_")
                    && (key.ends_with("_RUSTFLAGS")
                        || key.ends_with("_LINKER")
                        || key.ends_with("_RUNNER")))
        })
        .collect()
}

struct CachedArtifact {
    directory: PathBuf,
    commit: String,
    metadata: Value,
    report: Value,
}

fn load_cached_artifact(
    cached: &Path,
    profile: &Value,
    log_errors: bool,
) -> Option<CachedArtifact> {
    (|| -> Result<Option<CachedArtifact>> {
        let metadata = read_json(&cached.join("metadata.json"))?;
        let report = read_json(&cached.join("baseline.json"))?;
        validate(&report, false)?;
        if metadata["profile"] != *profile {
            if log_errors {
                let differences: Vec<_> = profile
                    .as_object()
                    .context("profile")?
                    .keys()
                    .filter(|key| metadata["profile"][*key] != profile[*key])
                    .collect();
                eprintln!(
                    "Baseline profile changed: {differences:?}; measuring captured baseline source."
                );
            }
            return Ok(None);
        }
        let commit = metadata["commit"]
            .as_str()
            .context("artifact commit")?
            .to_owned();
        sha(&commit)?;
        if metadata["complete"] != true
            || metadata["baseline_hash"] != digest(&cached.join("baseline.json"))?
        {
            return Ok(None);
        }
        Ok(Some(CachedArtifact {
            directory: cached.to_path_buf(),
            commit,
            metadata,
            report,
        }))
    })()
    .unwrap_or_else(|error| {
        if log_errors {
            eprintln!(
                "Baseline artifact unavailable or invalid: {error}; measuring captured baseline source."
            );
        }
        None
    })
}

fn has_reusable_outputs(artifact: &CachedArtifact) -> Result<bool> {
    let badge = artifact.directory.join("crap-badge.json");
    let lcov = artifact.directory.join("current-reports/lcov.info");
    if !badge.is_file()
        || read_json(&badge).is_err()
        || artifact.metadata["badge_hash"] != digest(&badge)?
    {
        return Ok(false);
    }
    Ok(fs::read_to_string(lcov).is_ok_and(|trace| {
        trace.contains("SF:") && trace.contains("DA:") && trace.contains("end_of_record")
    }))
}

fn measure_baseline_source(
    root: &Path,
    revision: &str,
    relative: &Path,
    mode: BootstrapMode,
) -> Result<&'static str> {
    if is_bootstrapped(root, revision, relative, mode)? {
        Ok("none")
    } else {
        eprintln!(
            "No recorded baseline on the crap branch for {revision}; measuring in bootstrap mode."
        );
        Ok("bootstrap")
    }
}

impl Analysis<'_> {
    fn evaluate(
        &self,
        operation: &str,
        revision: &str,
        baseline_sha: &str,
        profile: &Value,
    ) -> Result<(&'static str, Value, Option<String>)> {
        let cached_directory = setting("CRAP_BASELINE_DIRECTORY", "");
        let log_baseline = operation == "compare"
            && is_bootstrapped(self.root, baseline_sha, self.relative, self.bootstrapped)
                .unwrap_or(false);
        let cached = (!cached_directory.is_empty() || log_baseline)
            .then(|| load_cached_artifact(Path::new(&cached_directory), profile, log_baseline))
            .flatten();
        let baseline_source = self.baseline(operation, revision, baseline_sha, cached.as_ref())?;
        if let Some((result, reused)) = self.try_reuse_current(
            operation,
            revision,
            baseline_sha,
            baseline_source,
            cached.as_ref(),
        )? {
            return Ok((baseline_source, result, Some(reused)));
        }
        let baseline = self.output.join("baseline.json");
        let result = self.measure(
            revision,
            "current",
            comparison_baseline(operation, baseline_source, baseline.as_path()),
        )?;
        Ok((baseline_source, result, None))
    }

    fn baseline(
        &self,
        operation: &str,
        revision: &str,
        baseline_sha: &str,
        cached: Option<&CachedArtifact>,
    ) -> Result<&'static str> {
        let output = self.output;
        let baseline = output.join("baseline.json");
        if operation == "measure" {
            return measure_baseline_source(self.root, revision, self.relative, self.bootstrapped);
        }
        sha(baseline_sha)?;
        if !is_bootstrapped(self.root, baseline_sha, self.relative, self.bootstrapped)? {
            eprintln!(
                "Baseline revision {baseline_sha} has no recorded baseline on the crap branch or Cargo.toml; measuring current source in bootstrap mode."
            );
            return Ok("bootstrap");
        }
        if let Some(artifact) = cached
            && inputs_unchanged(self.root, self.relative, &artifact.commit, baseline_sha)?
        {
            fs::copy(artifact.directory.join("baseline.json"), &baseline)?;
            Ok("artifact")
        } else {
            self.measure(baseline_sha, "base", None)?;
            fs::copy(output.join("base-reports/absolute.json"), &baseline)?;
            Ok("fresh")
        }
    }

    fn reuse_eligible(
        &self,
        operation: &str,
        revision: &str,
        baseline_sha: &str,
        baseline_source: &str,
        artifact_commit: &str,
    ) -> Result<bool> {
        if artifact_commit == revision {
            return Ok(false);
        }
        if operation == "compare" {
            Ok(matches!(baseline_source, "bootstrap" | "artifact")
                && inputs_unchanged(self.root, self.relative, artifact_commit, baseline_sha)?
                && inputs_unchanged(self.root, self.relative, baseline_sha, revision)?)
        } else {
            inputs_unchanged(self.root, self.relative, artifact_commit, revision)
        }
    }

    fn try_reuse_current(
        &self,
        operation: &str,
        revision: &str,
        baseline_sha: &str,
        baseline_source: &str,
        cached: Option<&CachedArtifact>,
    ) -> Result<Option<(Value, String)>> {
        let Some(artifact) = cached else {
            return Ok(None);
        };
        if !self.reuse_eligible(
            operation,
            revision,
            baseline_sha,
            baseline_source,
            &artifact.commit,
        )? || !has_reusable_outputs(artifact)?
        {
            return Ok(None);
        }
        let reports = self.output.join("current-reports");
        fs::create_dir_all(&reports)?;
        fs::copy(
            artifact.directory.join("baseline.json"),
            reports.join("absolute.json"),
        )?;
        fs::copy(
            artifact.directory.join("crap-badge.json"),
            reports.join("crap-badge.json"),
        )?;
        fs::copy(
            artifact.directory.join("current-reports/lcov.info"),
            reports.join("lcov.info"),
        )?;
        let result = if comparison_baseline(operation, baseline_source, Path::new("")).is_some() {
            let delta = unchanged_delta(&artifact.report)?;
            write_json(&reports.join("delta.json"), &delta)?;
            verdict(&delta, self.threshold, self.epsilon)?
        } else {
            absolute_verdict(&artifact.report, self.threshold)?
        };
        Ok(Some((result, artifact.commit.clone())))
    }
}

fn summary(
    analysis: &Analysis<'_>,
    result: &Value,
    revision: &str,
    baseline_sha: &str,
    baseline_source: &str,
    operation: &str,
    reused_from: Option<&str>,
) -> Result<String> {
    let mut summary = status_heading(result, analysis.threshold)?;
    let report = read_json(&analysis.output.join("current-reports/absolute.json"))?;
    summary.push_str(&threshold_details(&report, analysis.threshold)?);
    if comparison_baseline(operation, baseline_source, Path::new("")).is_some() {
        let delta = read_json(&analysis.output.join("current-reports/delta.json"))?;
        summary.push_str(&change_details(&delta)?);
    }
    summary.push_str(&measurement_details(
        analysis,
        revision,
        baseline_sha,
        baseline_source,
        operation,
        reused_from,
    ));
    Ok(summary)
}

fn status_heading(result: &Value, threshold: f64) -> Result<String> {
    let (icon, level, alert, message) = match result["severity"].as_str().context("severity")? {
        "info" => (
            "🟢",
            "INFO",
            "TIP",
            r#"All functions are within the threshold and no regressions were detected.
>
> CI passes."#,
        ),
        "warning" if result["baseline_source"] == "bootstrap" => (
            "🟠",
            "WARNING",
            "WARNING",
            r#"No recorded baseline exists on the `crap` branch or no Cargo workspace exists on the baseline branch yet.
>
> Initial scores were measured in bootstrap mode; CI passes.
>
> Baseline comparison activates automatically after the next baseline branch measurement publishes to the `crap` branch."#,
        ),
        "warning" => (
            "🟠",
            "WARNING",
            "WARNING",
            r#"Scores regressed, but all functions remain within the threshold.
>
> CI passes.
>
> Review the score changes below."#,
        ),
        "error" => (
            "🔴",
            "ERROR",
            "CAUTION",
            r#"One or more functions exceed the threshold.
>
> CI fails.
>
> Reduce the scores or use an authorized repository bypass to accept the debt."#,
        ),
        other => bail!("unsupported severity: {other}"),
    };
    Ok(format!(
        r#"## {icon} Cargo CRAP: {level}

> [!{alert}]
> {message}

- **Functions above {threshold}:** {}
- **Regressions:** {}
- **Improvements:** {}
- **New functions:** {}

"#,
        result["above_threshold"], result["regressed"], result["improved"], result["new"]
    ))
}

fn display(text: &str) -> String {
    text.replace(['\n', '\r'], " ")
        .replace('`', "'")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn threshold_details(report: &Value, threshold: f64) -> Result<String> {
    let mut offenders: Vec<_> = report["entries"]
        .as_array()
        .context("entries")?
        .iter()
        .filter(|entry| entry["crap"].as_f64().unwrap_or(0.0) > threshold)
        .collect();
    offenders.sort_by(|left, right| {
        right["crap"]
            .as_f64()
            .unwrap_or(0.0)
            .total_cmp(&left["crap"].as_f64().unwrap_or(0.0))
    });
    if offenders.is_empty() {
        return Ok(String::new());
    }
    let mut text = format!("### Functions Above {threshold}\n\n");
    for entry in offenders.iter().take(20) {
        text.push_str(&format!(
            "- 🔴 `{}` in `{}`: **{}**.\n",
            display(entry["function"].as_str().context("function")?),
            display(entry["file"].as_str().context("file")?),
            entry["crap"]
        ));
    }
    if offenders.len() > 20 {
        text.push_str(
            "\nSee the report artifact for the remaining functions above the threshold.\n",
        );
    }
    text.push('\n');
    Ok(text)
}

fn change_details(delta: &Value) -> Result<String> {
    let changes: Vec<_> = delta["entries"]
        .as_array()
        .context("delta entries")?
        .iter()
        .filter(|entry| {
            ["regressed", "improved", "new"].contains(&entry["status"].as_str().unwrap_or(""))
        })
        .collect();
    if changes.is_empty() {
        return Ok(String::new());
    }
    let mut text = String::from("### Score Changes\n\n");
    for entry in changes.iter().take(20) {
        let label = match entry["status"].as_str().context("status")? {
            "regressed" => "📈 Regression",
            "improved" => "📉 Improvement",
            "new" => "🆕 New",
            other => bail!("unsupported change: {other}"),
        };
        let baseline = if entry["baseline_crap"].is_null() {
            "new".into()
        } else {
            entry["baseline_crap"].to_string()
        };
        text.push_str(&format!(
            "- {label}: `{}` in `{}`: {baseline} → {}.\n",
            display(entry["function"].as_str().context("function")?),
            display(entry["file"].as_str().context("file")?),
            entry["crap"]
        ));
    }
    if changes.len() > 20 {
        text.push_str("\nSee the delta artifact for the remaining changed functions.\n");
    }
    text.push('\n');
    Ok(text)
}

fn reused_note(reused_from: Option<&str>) -> String {
    reused_from.map_or_else(String::new, |artifact_sha| {
        format!(
            "No Rust, Cargo, toolchain or scoring inputs changed since `{artifact_sha}`, so its validated report was reused.\n"
        )
    })
}

fn measurement_details(
    analysis: &Analysis<'_>,
    revision: &str,
    baseline_sha: &str,
    baseline_source: &str,
    operation: &str,
    reused_from: Option<&str>,
) -> String {
    let mut text = String::from("<details>\n<summary>Measurement Details</summary>\n\n");
    if operation == "compare" && baseline_source == "bootstrap" {
        text.push_str(&format!(
            "Measured commit `{revision}` in bootstrap mode; no recorded baseline exists on the `crap` branch or no Cargo workspace exists on baseline `{baseline_sha}`.\n"
        ));
    } else if operation == "compare" {
        text.push_str(&format!(
            "Compared commit `{revision}` with baseline `{baseline_sha}` ({baseline_source}).\n"
        ));
    } else if baseline_source == "bootstrap" {
        text.push_str(&format!(
            "Measured baseline branch commit `{revision}` in bootstrap mode.\n"
        ));
    } else {
        text.push_str(&format!("Measured baseline branch commit `{revision}`.\n"));
    }
    text.push_str(&reused_note(reused_from));
    let packages = if analysis.packages.is_empty() {
        "workspace".into()
    } else {
        analysis.packages.join(", ")
    };
    let features = if analysis.features.is_empty() {
        "none".into()
    } else {
        analysis.features.join(", ")
    };
    text.push_str(&format!(
        r#"
Coverage backend: `llvm-cov`.
Packages: `{}`.
Additional features: `{}`.
Default features remain enabled.
LLVM profile merge failure mode: `{}`.
"#,
        display(&packages),
        display(&features),
        analysis.merge_failure_mode
    ));
    if baseline_source == "fresh" {
        text.push_str("\nNo compatible exact-commit artifact was available; the captured baseline was measured under this run's profile.\n");
    } else if baseline_source == "bootstrap" {
        text.push_str("\nNo recorded baseline was found on the `crap` branch or no Cargo workspace was found on the baseline branch; baseline comparison is unavailable until the `crap` branch is populated.\n");
    }
    text.push_str("\nThe next valid baseline branch measurement becomes the comparison baseline, including debt accepted through merge.\n\n</details>\n");
    text
}

fn publish(output: &Path, result: &Value, summary: &str) -> Result<()> {
    fs::write(output.join("summary.md"), summary)?;
    if let Ok(path) = env::var("GITHUB_STEP_SUMMARY") {
        use std::io::Write;
        fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(path)?
            .write_all(summary.as_bytes())?;
    }
    if let Ok(path) = env::var("GITHUB_OUTPUT") {
        use std::io::Write;
        writeln!(
            fs::OpenOptions::new().append(true).open(path)?,
            "complete=true\nquality={}\nseverity={}\nreport-directory={}\nresult={}",
            result["quality"].as_str().context("quality")?,
            result["severity"].as_str().context("severity")?,
            output.display(),
            serde_json::to_string(&result)?
        )?;
    }
    Ok(())
}

fn main() -> Result<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "validate-tool") {
        ensure!(
            args.len() == 2,
            "validate-tool requires one CLI version string"
        );
        return validate_tool_version(
            args[1]
                .strip_prefix("cargo-crap ")
                .context("invalid cargo-crap CLI version")?,
        );
    }
    if args.first().is_some_and(|a| a == "validate-merge-policy") {
        ensure!(args.len() == 1, "validate-merge-policy takes no arguments");
        merge_policy()?;
        return Ok(());
    }
    if args.first().is_some_and(|a| a == "resolve-tool") {
        ensure!(
            args.len() == 2,
            "resolve-tool requires one Cargo metadata path"
        );
        let metadata = read_json(Path::new(&args[1]))?;
        println!("{}", locked_tool_version(&metadata)?);
        return Ok(());
    }
    if args.first().is_some_and(|a| a == "validate-smoke") {
        ensure!(args.len() == 2, "validate-smoke requires one report path");
        return validate(&read_json(Path::new(&args[1]))?, false);
    }
    if args.first().is_some_and(|a| a == "normalize-lock") {
        ensure!(args.len() == 2, "normalize-lock requires one lockfile path");
        println!("{}", declaration_digest("Cargo.lock", Path::new(&args[1]))?);
        return Ok(());
    }
    ensure!(args.is_empty(), "unexpected analysis arguments");
    analyze()
}

#[cfg(test)]
mod tests {
    use super::*;
    fn tool_metadata() -> Value {
        json!({
            "workspace_members": ["consumer"],
            "packages": [{
                "id": "locked-tool", "name": "cargo-crap", "version": "0.6.1",
                "source": "registry+https://github.com/rust-lang/crates.io-index"
            }],
            "resolve": {"nodes": [{"id": "consumer", "deps": [{"name": "renamed_tool", "pkg": "locked-tool"}]}]}
        })
    }

    #[test]
    fn resolves_locked_direct_tool_including_renamed_dependencies() {
        assert_eq!(locked_tool_version(&tool_metadata()).unwrap(), "0.6.1");
    }

    #[test]
    fn resolves_supported_release_lines() {
        for version in [
            "0.6.0", "0.6.2", "0.7.0", "0.7.12", "0.8.0", "0.9.0", "0.9.12", "0.10.0", "1.0.0",
            "2.0.0",
        ] {
            let mut metadata = tool_metadata();
            metadata["packages"][0]["version"] = json!(version);
            assert_eq!(locked_tool_version(&metadata).unwrap(), version);
        }
    }

    #[test]
    fn rejects_transitive_tools_and_unused_workspace_declarations() {
        let mut metadata = tool_metadata();
        metadata["resolve"]["nodes"][0]["id"] = json!("transitive-package");
        assert!(locked_tool_version(&metadata).is_err());
        metadata["resolve"]["nodes"] = json!([]);
        assert!(locked_tool_version(&metadata).is_err());
    }

    #[test]
    fn rejects_unsupported_or_ambiguous_versions_and_other_sources() {
        let mut metadata = tool_metadata();
        for version in [
            "0.5.9",
            "0.6.0-rc.1",
            "0.9.0-rc.1",
            "0.10.0-rc.1",
            "1.0.0-rc.1",
            "invalid",
        ] {
            metadata["packages"][0]["version"] = json!(version);
            assert!(locked_tool_version(&metadata).is_err(), "{version}");
        }
        metadata = tool_metadata();
        metadata["packages"][0]["source"] = json!("git+https://example.invalid/tool#deadbeef");
        assert!(locked_tool_version(&metadata).is_err());
        metadata["packages"][0]["source"] = Value::Null;
        assert!(locked_tool_version(&metadata).is_err());
        metadata = tool_metadata();
        let mut second = metadata["packages"][0].clone();
        second["id"] = json!("second-tool");
        second["version"] = json!("0.5.0");
        metadata["packages"].as_array_mut().unwrap().push(second);
        metadata["resolve"]["nodes"][0]["deps"]
            .as_array_mut()
            .unwrap()
            .push(json!({"pkg": "second-tool"}));
        assert!(locked_tool_version(&metadata).is_err());
    }

    #[test]
    fn ci_policy_preserves_scoring_but_removes_gate_and_display_controls() {
        let config = effective_config("try-weight = 0.5\ntop = 1\nmin = 20\nfail-above = true\nfail-regression = true\nmissing = 'skip'\nexclude = ['src/generated/**']\n[duplicates]\nenabled = true\n",30.0,0.01).unwrap().parse::<DocumentMut>().unwrap();
        assert_eq!(config["try-weight"].as_float(), Some(0.5));
        assert!(config.get("exclude").is_some());
        assert!(config.get("top").is_none());
        assert!(config.get("min").is_none());
        assert!(config.get("duplicates").is_none());
        assert_eq!(config["fail-above"].as_bool(), Some(false));
        assert_eq!(config["fail-regression"].as_bool(), Some(false));
        assert_eq!(config["missing"].as_str(), Some("pessimistic"));
    }
    #[test]
    fn threshold_errors_take_priority_over_regressions_and_improvements() {
        let delta = json!({"entries":[{"status":"regressed","crap":3.0,"delta":0.02},{"status":"improved","crap":1.0},{"status":"new","crap":30.0},{"status":"new","crap":30.01},{"status":"unchanged","crap":100.0}],"removed":[]});
        let result = verdict(&delta, 30.0, 0.01).unwrap();
        assert_eq!(result["quality"], "fail");
        assert_eq!(result["severity"], "error");
        assert_eq!(result["above_threshold"], 2);
        assert_eq!(result["regressed"], 1);
        assert_eq!(result["new_above"], 1);
        assert_eq!(result["existing_debt"], 1);
    }
    #[test]
    fn existing_debt_and_moves_above_threshold_fail() {
        assert_eq!(verdict(&json!({"entries":[{"status":"unchanged","crap":100.0},{"status":"moved","crap":50.0}],"removed":[]}),30.0,0.01).unwrap()["quality"],"fail");
    }

    #[test]
    fn regressions_below_threshold_warn_and_exact_threshold_passes() {
        for (entries, severity) in [
            (
                json!([{"status":"regressed","crap":22.3,"delta":0.3}]),
                "warning",
            ),
            (
                json!([{"status":"new","crap":30.0},{"status":"unchanged","crap":30.0}]),
                "info",
            ),
            (
                json!([{"status":"improved","crap":20.0},{"status":"moved","crap":2.0}]),
                "info",
            ),
        ] {
            let result = verdict(&json!({"entries":entries,"removed":[]}), 30.0, 0.01).unwrap();
            assert_eq!(result["quality"], "pass");
            assert_eq!(result["severity"], severity);
            assert_eq!(result["above_threshold"], 0);
        }
        let result = verdict(
            &json!({"entries":[{"status":"improved","crap":31.0}],"removed":[]}),
            30.0,
            0.01,
        )
        .unwrap();
        assert_eq!(result["severity"], "error");
    }
    #[test]
    fn normalization_is_stable_and_rejects_escape() {
        let mut report = json!({"entries":[{"file":"/checkout/src/z.rs","function":"z","line":1},{"file":"/checkout/src/a.rs","function":"a","line":2}]});
        normalize(&mut report, Path::new("/checkout"), Path::new("/checkout")).unwrap();
        assert_eq!(report["entries"][0]["file"], "src/a.rs");
        assert!(report.get("removed").is_none());
        assert!(
            normalize(
                &mut json!({"entries":[{"file":"/etc/passwd"}]}),
                Path::new("/checkout"),
                Path::new("/checkout")
            )
            .is_err()
        );
        assert!(safe_relative(Path::new("../outside")).is_err());
    }

    #[test]
    fn smoke_requires_nonempty_matching_supported_report() {
        let valid = json!({"version":"0.6.1","entries":[{"file":"src/lib.rs","function":"choose","line":1,"cyclomatic":2.0,"coverage":100.0,"crap":2.0}],"diagnostics":{"analyzed_files":1,"lcov_files":1,"matched_files":1,"source_only":{"count":0,"examples":[]},"lcov_only":{"count":0,"examples":[]}}});
        validate(&valid, false).unwrap();
        for version in [
            "0.6.0", "0.6.2", "0.7.0", "0.7.12", "0.8.0", "0.9.0", "0.9.12", "0.10.0", "1.0.0",
        ] {
            let mut supported = valid.clone();
            supported["version"] = json!(version);
            validate(&supported, false).unwrap();
        }
        let mut no_overlap = valid.clone();
        no_overlap["diagnostics"]["matched_files"] = json!(0);
        assert!(validate(&no_overlap, false).is_err());
        for version in ["0.5.9", "0.10.0-rc.1"] {
            let mut unsupported = valid.clone();
            unsupported["version"] = json!(version);
            assert!(validate(&unsupported, false).is_err(), "{version}");
        }
    }

    #[test]
    fn modern_duplicate_definitions_validate_offline_and_reject_invalid_groups() {
        let mut report = json!({"version":"0.9.0","entries":[{"file":"src/lib.rs","function":"choose","line":1,"cyclomatic":2.0,"coverage":100.0,"crap":2.0}],"diagnostics":{"analyzed_files":1,"lcov_files":1,"matched_files":1,"source_only":{"count":0,"examples":[]},"lcov_only":{"count":0,"examples":[]}},"duplicate_groups":[{"members":[{"file":"src/lib.rs","function":"choose","start_line":1,"end_line":4},{"file":"src/lib.rs","function":"other","start_line":5,"end_line":8}],"score":0.9}],"untriaged_groups":1});
        validate(&report, false).unwrap();
        let mut missing_groups = report.clone();
        missing_groups
            .as_object_mut()
            .unwrap()
            .remove("duplicate_groups");
        assert!(validate(&missing_groups, false).is_err());
        let mut invalid = report.clone();
        invalid["duplicate_groups"][0]["score"] = json!(1.1);
        assert!(validate(&invalid, false).is_err());
        report["removed"] = json!([]);
        report["entries"][0]["baseline_crap"] = json!(2.0);
        report["entries"][0]["delta"] = json!(0.0);
        report["entries"][0]["status"] = json!("unchanged");
        report["duplicate_groups"][0]["status"] = json!("grown");
        assert!(validate(&report, true).is_err());
        report["duplicate_groups"][0]["grown_from"] = json!(2);
        validate(&report, true).unwrap();
    }

    #[test]
    fn structural_signals_and_reasons_validate_in_v0_10_reports() {
        let signals = json!({
            "nesting": 2,
            "lines": 18,
            "bumps": 1,
            "bool_ops": 1,
            "stubs": 0,
            "panics": 0
        });
        let mut report = json!({
            "version": "0.10.0",
            "entries": [{
                "file": "src/lib.rs",
                "function": "choose",
                "line": 1,
                "cyclomatic": 2.0,
                "coverage": 100.0,
                "crap": 2.0,
                "signals": signals
            }],
            "diagnostics": {
                "analyzed_files": 1,
                "lcov_files": 1,
                "matched_files": 1,
                "source_only": {"count": 0, "examples": []},
                "lcov_only": {"count": 0, "examples": []}
            }
        });
        validate(&report, false).unwrap();
        report["removed"] = json!([]);
        report["entries"][0]["baseline_crap"] = json!(2.0);
        report["entries"][0]["delta"] = json!(0.0);
        report["entries"][0]["status"] = json!("unchanged");
        report["entries"][0]["baseline_signals"] = json!({
            "nesting": 1,
            "lines": 15,
            "bumps": 0,
            "bool_ops": 1,
            "stubs": 0,
            "panics": 0
        });
        report["entries"][0]["reasons"] = json!([{
            "signal": "nesting",
            "value": 2,
            "baseline": 1,
            "gating": true,
            "action": "flatten-nesting",
            "spans": [{"start": 4, "end": 12}]
        }]);
        validate(&report, true).unwrap();
    }

    #[test]
    fn selected_cargo_config_replaces_historical_settings_and_absence() {
        let fixture = tempfile::tempdir().unwrap();
        let project = fixture.path();
        fs::create_dir(project.join(".cargo")).unwrap();
        fs::write(
            project.join(".cargo/config.toml"),
            "[build]\ntarget = 'old'\n",
        )
        .unwrap();
        let selected = BTreeMap::from([(
            PathBuf::from(".cargo/config.toml"),
            "[build]\nrustflags = ['--cfg', 'selected']\n".into(),
        )]);
        apply_cargo_configs(project, Path::new(""), &selected).unwrap();
        assert_eq!(
            fs::read_to_string(project.join(".cargo/config.toml")).unwrap(),
            selected[Path::new(".cargo/config.toml")]
        );
        apply_cargo_configs(project, Path::new(""), &BTreeMap::new()).unwrap();
        assert!(!project.join(".cargo/config.toml").exists());
    }

    #[test]
    fn configuration_search_selects_nearest_scoring_and_all_cargo_ancestors() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().canonicalize().unwrap();
        let project = root.join("nested/crate");
        fs::create_dir_all(project.join(".cargo")).unwrap();
        fs::create_dir_all(root.join(".cargo")).unwrap();
        assert_eq!(config_from(&project, &root).unwrap(), "");
        assert!(cargo_configs(&project, &root).unwrap().is_empty());
        fs::write(root.join(".cargo-crap.toml"), "try-weight = 0.5\n").unwrap();
        fs::write(project.join(".cargo-crap.toml"), "try-weight = 1.0\n").unwrap();
        fs::write(root.join(".cargo/config"), "root config").unwrap();
        fs::write(project.join(".cargo/config.toml"), "project config").unwrap();
        assert_eq!(config_from(&project, &root).unwrap(), "try-weight = 1.0\n");
        let configs = cargo_configs(&project, &root).unwrap();
        assert_eq!(configs.len(), 2);
        assert_eq!(configs[Path::new(".cargo/config")], "root config");
        assert_eq!(
            configs[Path::new("nested/crate/.cargo/config.toml")],
            "project config"
        );
        let outside = tempfile::NamedTempFile::new().unwrap();
        fs::remove_file(project.join(".cargo-crap.toml")).unwrap();
        std::os::unix::fs::symlink(outside.path(), project.join(".cargo-crap.toml")).unwrap();
        assert!(config_from(&project, &root).is_err());
        fs::remove_file(project.join(".cargo/config.toml")).unwrap();
        std::os::unix::fs::symlink(outside.path(), project.join(".cargo/config.toml")).unwrap();
        assert!(cargo_configs(&project, &root).is_err());
    }

    #[test]
    fn bootstrap_detection_and_verdict_override_preserve_counts_and_warn() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        run(root, "git", &["init", "-b", "trunk"]).unwrap();
        run(root, "git", &["config", "user.name", "Test"]).unwrap();
        run(
            root,
            "git",
            &["config", "user.email", "test@example.invalid"],
        )
        .unwrap();
        fs::write(root.join("README.md"), "initial\n").unwrap();
        run(root, "git", &["add", "README.md"]).unwrap();
        run(root, "git", &["commit", "-m", "initial"]).unwrap();
        let unbootstrapped = run(root, "git", &["rev-parse", "HEAD"]).unwrap();
        assert!(
            !is_bootstrapped(root, &unbootstrapped, Path::new(""), BootstrapMode::Auto).unwrap()
        );
        assert!(
            !is_bootstrapped(root, &unbootstrapped, Path::new(""), BootstrapMode::True).unwrap()
        );

        fs::write(root.join("Cargo.toml"), "[package]\nname = 'test'\n").unwrap();
        run(root, "git", &["add", "Cargo.toml"]).unwrap();
        run(root, "git", &["commit", "-m", "cargo workspace"]).unwrap();
        let with_cargo = run(root, "git", &["rev-parse", "HEAD"]).unwrap();
        assert!(!is_bootstrapped(root, &with_cargo, Path::new(""), BootstrapMode::Auto).unwrap());
        assert!(is_bootstrapped(root, &with_cargo, Path::new(""), BootstrapMode::True).unwrap());
        assert!(!is_bootstrapped(root, &with_cargo, Path::new(""), BootstrapMode::False).unwrap());
        assert!(
            !is_bootstrapped(root, &with_cargo, Path::new("nested"), BootstrapMode::True).unwrap()
        );

        run(root, "git", &["checkout", "--orphan", "crap"]).unwrap();
        run(root, "git", &["rm", "-rf", "."]).unwrap();
        fs::write(root.join("baseline.json"), "{}\n").unwrap();
        run(root, "git", &["add", "baseline.json"]).unwrap();
        run(root, "git", &["commit", "-m", "record baseline"]).unwrap();
        run(root, "git", &["checkout", "trunk"]).unwrap();
        assert!(is_bootstrapped(root, &with_cargo, Path::new(""), BootstrapMode::Auto).unwrap());
        assert!(
            !is_bootstrapped(root, &unbootstrapped, Path::new(""), BootstrapMode::Auto).unwrap()
        );
        assert!(!is_bootstrapped(root, &with_cargo, Path::new(""), BootstrapMode::False).unwrap());
        assert!(
            !is_bootstrapped(root, &with_cargo, Path::new("nested"), BootstrapMode::Auto).unwrap()
        );

        assert_eq!(parse_bootstrap_mode("").unwrap(), BootstrapMode::Auto);
        assert_eq!(parse_bootstrap_mode("auto").unwrap(), BootstrapMode::Auto);
        assert_eq!(parse_bootstrap_mode("true").unwrap(), BootstrapMode::True);
        assert_eq!(parse_bootstrap_mode("false").unwrap(), BootstrapMode::False);
        assert!(parse_bootstrap_mode("yes").is_err());

        let base_path = Path::new("/tmp/baseline.json");
        assert!(comparison_baseline("compare", "bootstrap", base_path).is_none());
        assert!(comparison_baseline("measure", "none", base_path).is_none());
        assert_eq!(
            comparison_baseline("compare", "artifact", base_path),
            Some(base_path)
        );

        let failed = json!({"quality":"fail","severity":"error","above_threshold":2,"regressed":0,"improved":0,"new":0,"existing_debt":2});
        let result = finalize_verdict(failed.clone(), "commit-sha", "base-sha", "bootstrap", false);
        assert_eq!(result["quality"], "pass");
        assert_eq!(result["severity"], "warning");
        assert_eq!(result["above_threshold"], 2);
        assert_eq!(result["baseline_source"], "bootstrap");

        let heading = status_heading(&result, 30.0).unwrap();
        assert!(heading.contains("Cargo CRAP: WARNING"));
        assert!(heading.contains("bootstrap mode; CI passes"));

        let strict = finalize_verdict(failed.clone(), "commit-sha", "base-sha", "bootstrap", true);
        assert_eq!(strict["quality"], "fail");
        assert_eq!(strict["severity"], "error");
        assert_eq!(strict["above_threshold"], 2);
        assert_eq!(strict["baseline_source"], "bootstrap");
        let heading = status_heading(&strict, 30.0).unwrap();
        assert!(heading.contains("CI fails"));
        assert!(!heading.contains("CI passes"));

        let passing = json!({"quality":"pass","severity":"info","above_threshold":0});
        let strict = finalize_verdict(passing, "commit-sha", "base-sha", "bootstrap", true);
        assert_eq!(strict["quality"], "pass");
        assert_eq!(strict["severity"], "warning");

        let normal = finalize_verdict(failed, "commit-sha", "base-sha", "fresh", false);
        assert_eq!(normal["quality"], "fail");
        assert_eq!(normal["severity"], "error");
    }

    #[test]
    fn manifest_and_lockfile_normalization_ignore_local_version_bumps_only() {
        let lock_v1 = r#"version = 4

[[package]]
name = "root"
version = "0.1.0"
dependencies = [
 "member 0.1.0",
 "serde 1.0.210",
]

[[package]]
name = "member"
version = "0.1.0"

[[package]]
name = "serde"
version = "1.0.210"
source = "registry+https://github.com/rust-lang/crates.io-index"
checksum = "aaaa"
"#;
        let lock_v2 = lock_v1.replace("0.1.0", "0.2.0");
        assert_eq!(
            normalize_cargo_lock(lock_v1),
            normalize_cargo_lock(&lock_v2)
        );
        assert_ne!(
            normalize_cargo_lock(lock_v1),
            normalize_cargo_lock(&lock_v1.replace("aaaa", "bbbb"))
        );
        assert_eq!(
            normalize_cargo_lock("version = 4\n"),
            Some("version = 4\n".into())
        );
        assert!(normalize_cargo_lock("not = [valid").is_none());

        let manifest_v1 = r#"[workspace.package]
version = "0.1.0"

[workspace.dependencies]
member = { path = "crates/member", version = "=0.1.0" }
serde = "1.0"

[package]
name = "root"
version = "0.1.0"

[dependencies]
helper = { path = "crates/helper", version = "^0.1.0" }
serde = "1.0"

[target.'cfg(unix)'.dev-dependencies]
unix-helper = { path = "crates/unix", version = "~0.1.0" }
"#;
        let manifest_v2 = manifest_v1.replace("0.1.0", "0.2.0");
        assert_eq!(
            normalize_cargo_manifest(manifest_v1),
            normalize_cargo_manifest(&manifest_v2)
        );
        assert_ne!(
            normalize_cargo_manifest(manifest_v1),
            normalize_cargo_manifest(&manifest_v1.replace("serde = \"1.0\"", "serde = \"1.1\""))
        );
        assert!(normalize_cargo_manifest("not = [valid").is_none());
    }

    #[test]
    fn unchanged_input_detection_and_delta_synthesis_enforce_boundaries() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path();
        run(root, "git", &["init", "-b", "trunk"]).unwrap();
        run(root, "git", &["config", "user.name", "Test"]).unwrap();
        run(
            root,
            "git",
            &["config", "user.email", "test@example.invalid"],
        )
        .unwrap();
        fs::create_dir_all(root.join("crates/member/src")).unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/member\"]\n[workspace.package]\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        fs::write(
            root.join("crates/member/Cargo.toml"),
            "[package]\nname = \"member\"\nversion.workspace = true\n",
        )
        .unwrap();
        fs::write(root.join("crates/member/src/lib.rs"), "pub fn f() {}\n").unwrap();
        fs::write(
            root.join("Cargo.lock"),
            "version = 4\n\n[[package]]\nname = \"member\"\nversion = \"0.1.0\"\n",
        )
        .unwrap();
        run(root, "git", &["add", "."]).unwrap();
        run(root, "git", &["commit", "-m", "base"]).unwrap();
        let base = run(root, "git", &["rev-parse", "HEAD"]).unwrap();
        assert!(inputs_unchanged(root, Path::new(""), &base, &base).unwrap());

        run(root, "git", &["commit", "--allow-empty", "-m", "empty"]).unwrap();
        let empty = run(root, "git", &["rev-parse", "HEAD"]).unwrap();
        assert!(inputs_unchanged(root, Path::new(""), &base, &empty).unwrap());
        assert!(!inputs_unchanged(root, Path::new(""), &empty, &base).unwrap());

        fs::create_dir_all(root.join("skills/demo")).unwrap();
        fs::write(root.join("skills/demo/SKILL.md"), "# demo\n").unwrap();
        fs::write(
            root.join("Cargo.toml"),
            "[workspace]\nmembers = [\"crates/member\"]\n[workspace.package]\nversion = \"0.2.0\"\n",
        )
        .unwrap();
        fs::write(
            root.join("Cargo.lock"),
            "version = 4\n\n[[package]]\nname = \"member\"\nversion = \"0.2.0\"\n",
        )
        .unwrap();
        run(root, "git", &["add", "."]).unwrap();
        run(root, "git", &["commit", "-m", "non-rust and release"]).unwrap();
        let non_rust = run(root, "git", &["rev-parse", "HEAD"]).unwrap();
        assert!(inputs_unchanged(root, Path::new(""), &base, &non_rust).unwrap());

        fs::write(root.join("crates/member/fixture.txt"), "embedded\n").unwrap();
        run(root, "git", &["add", "."]).unwrap();
        run(root, "git", &["commit", "-m", "crate asset"]).unwrap();
        let asset = run(root, "git", &["rev-parse", "HEAD"]).unwrap();
        assert!(!inputs_unchanged(root, Path::new(""), &non_rust, &asset).unwrap());

        let report = json!({
            "version": "0.9.0",
            "try_weight": 0.5,
            "entries": [{
                "file": "src/lib.rs",
                "function": "debt",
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
        let delta = unchanged_delta(&report).unwrap();
        assert_eq!(delta["try_weight"], 0.5);
        assert_eq!(delta["entries"][0]["status"], "unchanged");
        let debt_verdict = verdict(&delta, 30.0, 0.01).unwrap();
        assert_eq!(debt_verdict["quality"], "fail");
        assert_eq!(debt_verdict["above_threshold"], 1);
        assert_eq!(reused_note(None), "");
        assert!(reused_note(Some("abc")).contains("`abc`"));
    }

    #[test]
    fn sha_accepts_full_sha1_and_sha256_and_rejects_invalid_values() {
        for valid in [
            "a".repeat(40),
            "0123456789abcdef0123456789ABCDEF01234567".to_owned(),
            "b".repeat(64),
            "0123456789abcdef0123456789abcdef0123456789ABCDEF0123456789abcdef".to_owned(),
        ] {
            assert!(sha(&valid).is_ok(), "{valid}");
        }
        for invalid in [
            String::new(),
            "main".to_owned(),
            "a".repeat(7),
            "a".repeat(39),
            "a".repeat(41),
            "a".repeat(63),
            "a".repeat(65),
            "g".repeat(40),
            "g".repeat(64),
            format!("{}z", "a".repeat(39)),
            format!("{}z", "a".repeat(63)),
        ] {
            assert!(sha(&invalid).is_err(), "{invalid}");
        }
    }
}
