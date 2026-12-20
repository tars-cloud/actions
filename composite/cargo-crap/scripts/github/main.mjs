import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { appendFileSync, copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join, posix, resolve as resolvePath } from "node:path";
import { fileURLToPath } from "node:url";

const input = (name, fallback = "") => process.env[`INPUT_${name.toUpperCase()}`] ?? fallback;
const event = JSON.parse(readFileSync(process.env.GITHUB_EVENT_PATH, "utf8"));
const repo = process.env.GITHUB_REPOSITORY;
const api = process.env.GITHUB_API_URL ?? "https://api.github.com";
const marker = "<!-- tars-cloud/actions:cargo-crap:v1 -->";
const commitTrailer = "Tars-Cloud-CRAP: v2";
const branch = input("baseline-branch") || event.repository.default_branch;
const identity = input("analysis-id", "default");
if (!/^[a-zA-Z0-9_-]{1,64}$/.test(identity))
  throw new Error("analysis-id must use 1-64 letters, digits, underscores or hyphens");
const recordFiles =
  identity === "default"
    ? ["baseline.json", "crap-badge.json"]
    : [`${identity}/baseline.json`, `${identity}/crap-badge.json`];
const allowedRecordPath = /^(?:[a-zA-Z0-9_-]{1,64}\/)?(?:baseline\.json|crap-badge\.json)$/;
const artifactName = `cargo-crap-${identity}`;
const fullSha = /^[a-f0-9]{40}(?:[a-f0-9]{24})?$/;
const sha = (value) => {
  if (!fullSha.test(value ?? "")) throw new Error("Expected a full commit SHA");
  return value;
};
const out = (name, value) => {
  if (String(value).includes("\n") || String(value).includes("\r")) throw new Error("Invalid output");
  appendFileSync(process.env.GITHUB_OUTPUT, `${name}=${value}\n`);
};
function managedBranch() {
  const managed = input("records-branch", "crap");
  if (managed !== "crap" && !/^tact-crap-records-[0-9]+-[0-9]+$/.test(managed))
    throw new Error("Invalid managed recording branch");
  return managed;
}
async function request(path, method = "GET", body, missing = false, media = "application/vnd.github+json") {
  const response = await fetch(`${api}/repos/${repo}/${path}`, {
    method,
    headers: {
      Authorization: `Bearer ${input("token")}`,
      Accept: media,
      "X-GitHub-Api-Version": "2022-11-28",
      "Content-Type": "application/json",
    },
    body: body === undefined ? undefined : JSON.stringify(body),
  });
  if (missing && response.status === 404) return null;
  if (!response.ok) throw new Error(`GitHub API ${method} ${path}: ${response.status}`);
  return response.status === 204 ? null : response.json();
}
async function pages(path, property) {
  const values = [];
  for (let page = 1; ; page++) {
    const response = await request(`${path}${path.includes("?") ? "&" : "?"}per_page=100&page=${page}`);
    const entries = property ? response[property] : response;
    values.push(...entries);
    if (entries.length < 100) return values;
  }
}
const refPath = (name) => `git/ref/heads/${encodeURIComponent(name)}`;
const hasRecordMarker = (message) => Boolean(message?.split("\n").some((line) => line === commitTrailer));
const git = (cwd, args) =>
  execFileSync("git", args, {
    cwd,
    encoding: "utf8",
    env: { ...process.env, GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null" },
    maxBuffer: 16 * 1024 * 1024,
  });
const gitBlob = (cwd, revision, filePath) => {
  try {
    return git(cwd, ["show", `${revision}:${filePath}`]);
  } catch {
    return null;
  }
};
function normalizeCargoLock(contents) {
  const blocks = contents.split(/(?=^\[\[package\]\]\s*$)/m);
  const local = new Set();
  const firstPass = blocks.map((block) => {
    if (!block.startsWith("[[package]]") || /^source\s*=/m.test(block)) return block;
    const name = block.match(/^name\s*=\s*"([^"]+)"/m)?.[1];
    const version = block.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
    if (name && version) local.add(`${name} ${version}`);
    return block.replace(/^version\s*=\s*"[^"]+"/m, 'version = "0.0.0"');
  });
  return firstPass
    .map((block) =>
      block.replace(/"([^"\s]+) ([^"\s]+)"/g, (full, name, version) =>
        local.has(`${name} ${version}`) ? `"${name} 0.0.0"` : full,
      ),
    )
    .join("");
}
function normalizeCargoManifest(contents) {
  return contents
    .replace(/^\s*version\s*=\s*"[^"]+"\s*$/gm, 'version = "0.0.0"')
    .replace(/(path\s*=\s*"[^"]*"[^}\n]*?\bversion\s*=\s*")([=~^]?)[^"]+(")/g, "$1$20.0.0$3")
    .replace(/(\bversion\s*=\s*")([=~^]?)[^"]+("[^}\n]*?\bpath\s*=\s*"[^"]*")/g, "$1$20.0.0$3");
}
function parseGlobs(raw) {
  return String(raw || "")
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);
}
function matchesAnyGlob(filePath, patterns) {
  const base = posix.basename(filePath);
  return patterns.some((pattern) => posix.matchesGlob(filePath, pattern) || posix.matchesGlob(base, pattern));
}
function isAncestor(cwd, ancestor, descendant) {
  try {
    git(cwd, ["merge-base", "--is-ancestor", ancestor, descendant]);
    return true;
  } catch {
    return false;
  }
}
function localTreeSha(cwd, revision) {
  try {
    return sha(git(cwd, ["rev-parse", `${revision}^{tree}`]).trim());
  } catch {
    return null;
  }
}
function isRelevantPath(filePath, relativeDir, crates) {
  const base = posix.basename(filePath);
  const ext = posix.extname(base).slice(1).toLowerCase();
  if (["rs", "nix", "c", "cc", "cpp", "cxx", "h", "hh", "hpp", "s", "proto", "wit"].includes(ext)) return true;
  if (
    [
      "devenv.yaml",
      "devenv.lock",
      "flake.lock",
      "rust-toolchain",
      "rust-toolchain.toml",
      "secretspec.toml",
      ".cargo-crap.toml",
      "build.rs",
    ].includes(base)
  )
    return true;
  const segments = filePath.split("/");
  if (segments.includes(".cargo") || filePath.startsWith(".github/workflows/") || filePath.startsWith("composite/"))
    return true;
  if ([...crates].some((dir) => filePath.startsWith(`${dir}/`))) return true;
  const scoped =
    relativeDir && filePath.startsWith(`${relativeDir}/`) ? filePath.slice(relativeDir.length + 1) : filePath;
  return ["src/", "tests/", "benches/", "examples/", "testdata/", "fixtures/"].some(
    (prefix) => filePath.startsWith(prefix) || scoped.startsWith(prefix),
  );
}
function inputsUnchanged(workspace, rawWorkingDir, from, to, includePaths = [], excludePaths = []) {
  if (from === to) return true;
  if (!isAncestor(workspace, from, to)) return false;
  const relativeDir = posix
    .normalize(rawWorkingDir || ".")
    .replace(/^\.\/?/, "")
    .replace(/\/$/, "");
  const changed = git(workspace, ["diff", "--name-only", "-z", from, to]).split("\0").filter(Boolean);
  if (changed.length === 0) return true;
  const crates = new Set();
  for (const rev of [from, to]) {
    for (const entry of git(workspace, ["ls-tree", "-r", "--name-only", "-z", rev]).split("\0").filter(Boolean)) {
      if (posix.basename(entry) === "Cargo.toml") {
        const dir = posix.dirname(entry);
        if (dir !== "." && dir !== relativeDir) crates.add(dir);
      }
    }
  }
  return !changed.some((filePath) => {
    if (includePaths.length > 0 && matchesAnyGlob(filePath, includePaths)) return true;
    if (excludePaths.length > 0 && matchesAnyGlob(filePath, excludePaths)) return false;
    const base = posix.basename(filePath);
    if (base === "Cargo.toml") {
      const left = gitBlob(workspace, from, filePath);
      const right = gitBlob(workspace, to, filePath);
      return left === null || right === null || normalizeCargoManifest(left) !== normalizeCargoManifest(right);
    }
    if (base === "Cargo.lock") {
      const left = gitBlob(workspace, from, filePath);
      const right = gitBlob(workspace, to, filePath);
      return left === null || right === null || normalizeCargoLock(left) !== normalizeCargoLock(right);
    }
    return isRelevantPath(filePath, relativeDir, crates);
  });
}
function eligibleAncestors(workspace, rawWorkingDir, target, includePaths = [], excludePaths = []) {
  if (!workspace) return [];
  let revisions;
  try {
    revisions = git(workspace, ["rev-list", "--first-parent", "--max-count=21", target])
      .trim()
      .split("\n")
      .filter((entry) => fullSha.test(entry));
  } catch {
    return [];
  }
  const eligible = [];
  for (const candidate of revisions.slice(1)) {
    if (!inputsUnchanged(workspace, rawWorkingDir, candidate, target, includePaths, excludePaths)) break;
    eligible.push(candidate);
  }
  return eligible;
}
async function resolve() {
  if (!branch || branch.startsWith("-") || /[\r\n]/.test(branch)) throw new Error("Invalid baseline branch");
  const managed = managedBranch();
  const commit = sha(process.env.GITHUB_SHA);
  let operation;
  let baselineCommit = "";
  let headCommit = "";
  if (process.env.GITHUB_EVENT_NAME === "pull_request") {
    const pr = event.pull_request;
    if (pr.base.ref !== branch) throw new Error("PR must target the designated baseline branch");
    const merge = await request(`git/commits/${commit}`);
    if (merge.parents.length !== 2 || merge.parents[1].sha !== pr.head.sha)
      throw new Error(
        "Proposed merge must have two parents and match the PR event head; synchronize the branch and rerun",
      );
    operation = "compare";
    // The event's base SHA can predate the base used for GitHub's captured merge commit.
    baselineCommit = sha(merge.parents[0].sha);
    headCommit = sha(pr.head.sha);
  } else if (process.env.GITHUB_EVENT_NAME === "merge_group") {
    const group = event.merge_group;
    if (group.base_ref !== `refs/heads/${branch}`)
      throw new Error("Merge group must target the designated baseline branch");
    if (sha(group.head_sha) !== commit) throw new Error("Merge group head does not match the workflow SHA");
    const base = sha(group.base_sha);
    const comparison = await request(`compare/${base}...${commit}?per_page=1`);
    if (comparison.merge_base_commit?.sha !== base) throw new Error("Merge group base must be an ancestor of its head");
    operation = "compare";
    baselineCommit = base;
  } else if (
    ["push", "workflow_dispatch"].includes(process.env.GITHUB_EVENT_NAME) &&
    process.env.GITHUB_REF === `refs/heads/${branch}`
  ) {
    operation = "measure";
  } else {
    throw new Error(
      "Cargo CRAP supports pull_request or merge_group to the baseline branch, or push/workflow_dispatch on that branch",
    );
  }
  const existingBaseline = await request(
    `contents/${recordFiles[0]}?ref=${encodeURIComponent(managed)}`,
    "GET",
    undefined,
    true,
    "application/vnd.github.object+json",
  );
  out("baseline-branch", branch);
  out("commit", commit);
  out("bootstrapped", existingBaseline?.type === "file" ? "true" : "false");
  out("operation", operation);
  out("baseline-commit", baselineCommit);
  out("head-commit", headCommit);
}
async function findArtifactInRun(runId) {
  const artifacts = await pages(`actions/runs/${runId}/artifacts`, "artifacts");
  const artifact = artifacts.find((a) => a.name === artifactName && !a.expired);
  return artifact ? { artifactId: artifact.id, runId } : null;
}
async function findArtifactForCommit(runs, candidate, excludeRunId = 0) {
  for (const run of runs) {
    if (
      run.id === excludeRunId ||
      run.head_sha !== candidate ||
      run.head_branch !== branch ||
      !["push", "workflow_dispatch"].includes(run.event) ||
      run.repository.full_name !== repo
    )
      continue;
    const hit = await findArtifactInRun(run.id);
    if (hit) return hit;
  }
  return null;
}
async function findTrustedMergeArtifact(workflowId, commit, targetTree, currentRunId) {
  try {
    const pulls = (await request(`commits/${commit}/pulls?per_page=10`, "GET", undefined, true)) ?? [];
    for (const pr of pulls) {
      if (
        !pr.merged_at ||
        pr.merge_commit_sha !== commit ||
        pr.head?.repo?.full_name !== repo ||
        pr.base?.repo?.full_name !== repo
      )
        continue;
      const prRuns = await pages(
        `actions/workflows/${workflowId}/runs?event=pull_request&head_sha=${pr.head.sha}&status=completed`,
        "workflow_runs",
      );
      for (const run of prRuns) {
        if (
          run.id === currentRunId ||
          run.event !== "pull_request" ||
          run.repository?.full_name !== repo ||
          run.head_repository?.full_name !== repo
        )
          continue;
        const hit = await findArtifactInRun(run.id);
        if (hit) return hit;
      }
    }
    if (targetTree) {
      const mgRuns = await request(
        `actions/workflows/${workflowId}/runs?event=merge_group&status=completed&per_page=10`,
        "GET",
        undefined,
        true,
      );
      for (const run of mgRuns?.workflow_runs ?? []) {
        if (
          run.id === currentRunId ||
          run.event !== "merge_group" ||
          run.repository?.full_name !== repo ||
          run.head_repository?.full_name !== repo
        )
          continue;
        const commitInfo = await request(`git/commits/${run.head_sha}`, "GET", undefined, true);
        if (commitInfo?.tree?.sha !== targetTree) continue;
        const hit = await findArtifactInRun(run.id);
        if (hit) return hit;
      }
    }
  } catch {
    return null;
  }
  return null;
}
async function findBaseline() {
  const rawBaseline = input("baseline-commit");
  if (!rawBaseline && process.env.GITHUB_EVENT_NAME !== "push") sha(rawBaseline);
  const workspace = process.env.GITHUB_WORKSPACE ?? "";
  const workingDir = input("working-directory", ".");
  const includePaths = parseGlobs(input("include-paths"));
  const excludePaths = parseGlobs(input("exclude-paths"));
  const currentRunId = Number(process.env.GITHUB_RUN_ID);
  if (rawBaseline) {
    const commit = sha(rawBaseline);
    const current = await request(`actions/runs/${process.env.GITHUB_RUN_ID}`);
    const exactRuns = await pages(
      `actions/workflows/${current.workflow_id}/runs?branch=${encodeURIComponent(branch)}&head_sha=${commit}&status=completed`,
      "workflow_runs",
    );
    const exact = await findArtifactForCommit(exactRuns, commit);
    if (exact) {
      out("artifact-id", exact.artifactId);
      out("run-id", exact.runId);
      return;
    }
    const ancestors = eligibleAncestors(workspace, workingDir, commit, includePaths, excludePaths);
    if (ancestors.length > 0) {
      const recent = await request(
        `actions/workflows/${current.workflow_id}/runs?branch=${encodeURIComponent(branch)}&status=completed&per_page=100`,
      );
      for (const candidate of ancestors) {
        const hit = await findArtifactForCommit(recent.workflow_runs ?? [], candidate, currentRunId);
        if (hit) {
          out("artifact-id", hit.artifactId);
          out("run-id", hit.runId);
          return;
        }
      }
    }
  } else if (workspace) {
    const commit = sha(process.env.GITHUB_SHA);
    const ancestors = eligibleAncestors(workspace, workingDir, commit, includePaths, excludePaths);
    if (ancestors.length > 0) {
      const current = await request(`actions/runs/${process.env.GITHUB_RUN_ID}`);
      const recent = await request(
        `actions/workflows/${current.workflow_id}/runs?branch=${encodeURIComponent(branch)}&status=completed&per_page=100`,
      );
      for (const candidate of ancestors) {
        const hit = await findArtifactForCommit(recent.workflow_runs ?? [], candidate, currentRunId);
        if (hit) {
          out("artifact-id", hit.artifactId);
          out("run-id", hit.runId);
          return;
        }
      }
    } else if (process.env.GITHUB_EVENT_NAME === "push") {
      try {
        const current = await request(`actions/runs/${process.env.GITHUB_RUN_ID}`, "GET", undefined, true);
        if (current?.workflow_id) {
          const hit = await findTrustedMergeArtifact(
            current.workflow_id,
            commit,
            localTreeSha(workspace, commit),
            currentRunId,
          );
          if (hit) {
            out("artifact-id", hit.artifactId);
            out("run-id", hit.runId);
            return;
          }
        }
      } catch {
        // Fall through to fresh measurement when merge-artifact lookup is unavailable.
      }
    }
  }
  out("artifact-id", "");
  out("run-id", "");
}
function report() {
  const directory = input("report-directory");
  const metadata = JSON.parse(readFileSync(join(directory, "metadata.json"), "utf8"));
  if (
    metadata.complete !== true ||
    metadata.run_id !== process.env.GITHUB_RUN_ID ||
    metadata.commit !== process.env.GITHUB_SHA
  )
    throw new Error("Report provenance does not match this run");
  return { directory, metadata };
}
async function comment() {
  const { directory, metadata } = report();
  if (metadata.operation !== "compare" || process.env.GITHUB_EVENT_NAME !== "pull_request")
    throw new Error("Comments require PR analysis");
  const pr = await request(`pulls/${event.number}`);
  if (pr.state !== "open" || pr.head.sha !== metadata.head_commit || pr.base.sha !== metadata.baseline_commit) {
    console.log("Superseded PR analysis; comment skipped.");
    return;
  }
  const ownership = `${marker}\n<!-- analysis:${identity} -->`;
  const summary = readFileSync(join(directory, "summary.md"), "utf8");
  const body = `${ownership}\n\n${summary}\n[Download the reports](${process.env.GITHUB_SERVER_URL}/${repo}/actions/runs/${process.env.GITHUB_RUN_ID}).\n`;
  const comments = await pages(`issues/${event.number}/comments`);
  const existing = comments.find(
    (c) => c.user.login === "github-actions[bot]" && c.user.type === "Bot" && c.body.startsWith(ownership),
  );
  if (existing) await request(`issues/comments/${existing.id}`, "PATCH", { body });
  else await request(`issues/${event.number}/comments`, "POST", { body });
}
const hash = (content) => createHash("sha256").update(content).digest("hex");
const blobHash = (content, algorithm = "sha1") =>
  createHash(algorithm)
    .update(`blob ${Buffer.byteLength(content)}\0`)
    .update(content)
    .digest("hex");
function recordOwner(head) {
  if (!hasRecordMarker(head.commit?.message)) return;
  if (head.committer?.type === "Bot") return head.committer.login;
  // GitHub signs App-created and GITHUB_TOKEN commits as web-flow with a Bot author.
  const verification = head.commit.verification;
  if (
    head.committer?.login === "web-flow" &&
    verification?.verified === true &&
    verification.reason === "valid" &&
    head.author?.type === "Bot"
  )
    return head.author.login;
}
async function record() {
  const { directory, metadata } = report();
  if (
    metadata.operation !== "measure" ||
    !["push", "workflow_dispatch"].includes(process.env.GITHUB_EVENT_NAME) ||
    process.env.GITHUB_REF !== `refs/heads/${branch}`
  )
    throw new Error("Recording requires a trusted baseline branch run");
  const revision = sha(metadata.commit);
  const tip = await request(refPath(branch));
  if (tip.object.sha !== revision) {
    console.log("Baseline branch advanced; stale publication skipped.");
    out("records-branch", "");
    out("records-commit", "");
    return;
  }
  const managed = managedBranch();
  const baseline = readFileSync(join(directory, "baseline.json"));
  const badge = readFileSync(join(directory, "crap-badge.json"));
  if (hash(baseline) !== metadata.baseline_hash || hash(badge) !== metadata.badge_hash)
    throw new Error("Generated record hash mismatch");
  const contents = [baseline.toString(), badge.toString()];
  const old = await request(refPath(managed), "GET", undefined, true);
  let oldTreeSha = null;
  const existingBlobs = new Map();
  if (old) {
    const head = await request(`commits/${sha(old.object.sha)}`);
    if (!recordOwner(head)) throw new Error(`Refusing to overwrite an unowned ${managed} branch`);
    oldTreeSha = head.commit?.tree?.sha ?? head.tree?.sha;
    if (!oldTreeSha) throw new Error("Missing managed branch tree SHA");
    const oldTree = await request(`git/trees/${oldTreeSha}?recursive=1`);
    if (oldTree.truncated) throw new Error(`Managed branch ${managed} tree is unexpectedly truncated`);
    for (const entry of oldTree.tree ?? []) {
      if (entry.type === "tree") continue;
      if (entry.type !== "blob" || entry.mode !== "100644" || !allowedRecordPath.test(entry.path))
        throw new Error(`Managed branch ${managed} contains unexpected entry: ${entry.path}`);
      existingBlobs.set(entry.path, entry.sha);
    }
    const hashAlgorithm = revision.length === 64 ? "sha256" : "sha1";
    if (recordFiles.every((filePath, i) => existingBlobs.get(filePath) === blobHash(contents[i], hashAlgorithm))) {
      console.log(`Recorded scores on ${managed} already match; no commit needed.`);
      out("records-branch", managed);
      out("records-commit", "");
      return;
    }
  }
  const treePayload = {
    tree: recordFiles.map((filePath, i) => ({
      path: filePath,
      mode: "100644",
      type: "blob",
      content: contents[i],
    })),
  };
  if (oldTreeSha) treePayload.base_tree = oldTreeSha;
  const tree = await request("git/trees", "POST", treePayload);
  // Keep updates fast-forward to the observed managed head, so a concurrent update is rejected.
  const parents = old ? [sha(old.object.sha)] : [];
  const commit = await request("git/commits", "POST", {
    message: `chore(crap): record ${identity} baseline and badge for ${revision.slice(0, 12)}\n\nSource-Commit: ${revision}\nAnalysis-ID: ${identity}\n${commitTrailer}`,
    tree: tree.sha,
    parents,
  });
  if ((await request(refPath(branch))).object.sha !== revision) {
    console.log("Baseline branch advanced; publication skipped.");
    out("records-branch", "");
    out("records-commit", "");
    return;
  }
  if (old) await request(`git/refs/heads/${managed}`, "PATCH", { sha: commit.sha, force: false });
  else await request("git/refs", "POST", { ref: `refs/heads/${managed}`, sha: commit.sha });
  out("records-branch", managed);
  out("records-commit", commit.sha);
}
function computeActionRevision() {
  const toolRoot = resolvePath(dirname(fileURLToPath(import.meta.url)), "../../../..");
  const actionRoot = join(toolRoot, "composite/cargo-crap");
  const files = [
    join(toolRoot, "crates/actions-crap/src/main.rs"),
    join(toolRoot, "Cargo.lock"),
    join(actionRoot, "scripts/analyze.sh"),
    join(actionRoot, "scripts/compiler-host.sh"),
    join(actionRoot, "scripts/install-cargo-crap.sh"),
    join(actionRoot, "scripts/dispatch.sh"),
    join(actionRoot, "scripts/environment.sh"),
    join(actionRoot, "scripts/platform.sh"),
    join(actionRoot, "scripts/schemas/report-v1.json"),
    join(actionRoot, "scripts/schemas/delta-v2.json"),
    join(actionRoot, "scripts/schemas/duplicates-v1.json"),
  ];
  const lockPath = files[1];
  const combined = files
    .map((filePath) => {
      if (filePath === lockPath) {
        return hash(normalizeCargoLock(readFileSync(filePath, "utf8")));
      }
      return hash(readFileSync(filePath));
    })
    .join("");
  return hash(combined);
}
function parseConfigNumber(configText, key) {
  const match = String(configText ?? "").match(new RegExp(`^${key}\\s*=\\s*([^\\s#]+)`, "m"));
  if (!match) return Number.NaN;
  return Number(match[1]);
}
function classifyVerdict(counts) {
  const above = (counts.new_above ?? 0) + (counts.existing_debt ?? 0);
  let quality = "pass";
  let severity = "info";
  if (above > 0) {
    quality = "fail";
    severity = "error";
  } else if ((counts.regressed ?? 0) > 0) {
    severity = "warning";
  }
  return { ...counts, quality, severity, above_threshold: above };
}
function buildFastSummary(result, report, details) {
  const levels = {
    info: [
      "🟢",
      "INFO",
      "TIP",
      "All functions are within the threshold and no regressions were detected.\n>\n> CI passes.",
    ],
    warning:
      result.baseline_source === "bootstrap"
        ? [
            "🟠",
            "WARNING",
            "WARNING",
            "No recorded baseline exists on the `crap` branch or no Cargo workspace exists on the baseline branch yet.\n>\n> Initial scores were measured in bootstrap mode; CI passes.\n>\n> Baseline comparison activates automatically after the next baseline branch measurement publishes to the `crap` branch.",
          ]
        : [
            "🟠",
            "WARNING",
            "WARNING",
            "Scores regressed, but all functions remain within the threshold.\n>\n> CI passes.\n>\n> Review the score changes below.",
          ],
    error: [
      "🔴",
      "ERROR",
      "CAUTION",
      "One or more functions exceed the threshold.\n>\n> CI fails.\n>\n> Reduce the scores or use an authorized repository bypass to accept the debt.",
    ],
  };
  const [icon, level, alert, message] = levels[result.severity] ?? levels.info;
  let text = `## ${icon} Cargo CRAP: ${level}\n\n> [!${alert}]\n> ${message}\n\n- **Functions above ${details.threshold}:** ${result.above_threshold}\n- **Regressions:** ${result.regressed}\n- **Improvements:** ${result.improved}\n- **New functions:** ${result.new}\n\n`;
  const offenders = (report.entries ?? [])
    .filter((entry) => Number(entry.crap ?? 0) > details.threshold)
    .sort((a, b) => Number(b.crap ?? 0) - Number(a.crap ?? 0));
  if (offenders.length > 0) {
    text += `### Functions Above ${details.threshold}\n\n`;
    for (const entry of offenders.slice(0, 20)) {
      const fn = String(entry.function ?? "")
        .replace(/[\n\r]/g, " ")
        .replaceAll("`", "'");
      const file = String(entry.file ?? "")
        .replace(/[\n\r]/g, " ")
        .replaceAll("`", "'");
      text += `- 🔴 \`${fn}\` in \`${file}\`: **${entry.crap}**.\n`;
    }
    if (offenders.length > 20) {
      text += "\nSee the report artifact for the remaining functions above the threshold.\n";
    }
    text += "\n";
  }
  const reuseReason = details.treeMatched
    ? `Git tree matches validated commit \`${details.artifactCommit}\`, so its validated report was reused without re-running coverage.`
    : `No Rust, Cargo, toolchain or scoring inputs changed since \`${details.artifactCommit}\`, so its validated report was reused without re-running coverage.`;
  const headline =
    details.operation === "compare" && details.baselineSource === "bootstrap"
      ? `Measured commit \`${details.commit}\` in bootstrap mode; no recorded baseline exists on the \`crap\` branch or no Cargo workspace exists on baseline \`${details.baselineCommit}\`.`
      : details.operation === "compare"
        ? `Compared commit \`${details.commit}\` with baseline \`${details.baselineCommit}\` (${details.baselineSource}).`
        : details.baselineSource === "bootstrap"
          ? `Measured baseline branch commit \`${details.commit}\` in bootstrap mode.`
          : `Measured baseline branch commit \`${details.commit}\`.`;
  const packagesLabel = details.packages.length > 0 ? details.packages.join(", ") : "workspace";
  const featuresLabel = details.features.length > 0 ? details.features.join(", ") : "none";
  text += `<details>\n<summary>Measurement Details</summary>\n\n${headline}\n${reuseReason}\n\nCoverage backend: \`llvm-cov\`.\nPackages: \`${packagesLabel}\`.\nAdditional features: \`${featuresLabel}\`.\nDefault features remain enabled.\nLLVM profile merge failure mode: \`${details.mergeFailureMode}\`.\n\nThe next valid baseline branch measurement becomes the comparison baseline, including debt accepted through merge.\n\n</details>\n`;
  return text;
}
async function checkNeedsRecord(contents, revision) {
  try {
    const managed = managedBranch();
    const old = await request(refPath(managed), "GET", undefined, true);
    if (!old) return true;
    const head = await request(`commits/${sha(old.object.sha)}`);
    if (!recordOwner(head)) return true;
    const oldTreeSha = head.commit?.tree?.sha ?? head.tree?.sha;
    if (!oldTreeSha) return true;
    const oldTree = await request(`git/trees/${oldTreeSha}?recursive=1`);
    if (oldTree.truncated) return true;
    const existingBlobs = new Map();
    for (const entry of oldTree.tree ?? []) {
      if (entry.type === "blob" && entry.mode === "100644" && allowedRecordPath.test(entry.path)) {
        existingBlobs.set(entry.path, entry.sha);
      }
    }
    const hashAlgorithm = revision.length === 64 ? "sha256" : "sha1";
    return !recordFiles.every((filePath, i) => existingBlobs.get(filePath) === blobHash(contents[i], hashAlgorithm));
  } catch {
    return true;
  }
}
async function fastReuse() {
  const miss = (reason) => {
    if (reason) console.log(`Fast-path reuse skipped: ${reason}`);
    out("reused", "false");
    out("complete", "false");
    out("needs-record", "true");
  };
  if (input("change-detection", "true") !== "true" || process.env.GITHUB_EVENT_NAME === "workflow_dispatch") {
    return miss("change detection disabled or manual dispatch.");
  }
  const reportDir = input("report-directory");
  const workspace = process.env.GITHUB_WORKSPACE ?? "";
  if (!reportDir || !workspace) return miss("no downloaded baseline candidate.");
  const metadataPath = join(reportDir, "metadata.json");
  const baselinePath = join(reportDir, "baseline.json");
  const badgePath = join(reportDir, "crap-badge.json");
  const lcovPath = join(reportDir, "current-reports/lcov.info");
  if (![metadataPath, baselinePath, badgePath, lcovPath].every((p) => existsSync(p))) {
    return miss("baseline candidate is missing required report files.");
  }
  const metadata = JSON.parse(readFileSync(metadataPath, "utf8"));
  const baselineBytes = readFileSync(baselinePath);
  const badgeBytes = readFileSync(badgePath);
  const lcovText = readFileSync(lcovPath, "utf8");
  const baselineReport = JSON.parse(baselineBytes.toString("utf8"));
  if (
    metadata.complete !== true ||
    metadata.profile?.contract !== 1 ||
    hash(baselineBytes) !== metadata.baseline_hash ||
    hash(badgeBytes) !== metadata.badge_hash ||
    !Array.isArray(baselineReport.entries) ||
    baselineReport.entries.length === 0 ||
    !(baselineReport.diagnostics?.matched_files > 0) ||
    !lcovText.includes("SF:") ||
    !lcovText.includes("DA:") ||
    !lcovText.includes("end_of_record")
  ) {
    return miss("baseline candidate failed integrity validation.");
  }
  const threshold = Number(input("threshold", "30"));
  const epsilon = Number(input("epsilon", "0.01"));
  const strictBootstrap = input("strict-bootstrap", "false") === "true";
  const packages = JSON.parse(input("packages", "[]"));
  const features = JSON.parse(input("features", "[]"));
  const environmentType = input("environment-type", "devenv");
  const flakeShell = input("flake-shell", ".#default");
  const mergeFailureMode = input("llvm-profile-merge-failure-mode", "any");
  const profile = metadata.profile;
  if (
    profile.action !== computeActionRevision() ||
    profile.environment !== environmentType ||
    profile.shell !== flakeShell ||
    profile.llvm_profile_merge?.failure_mode !== mergeFailureMode ||
    (profile.llvm_profile_merge?.profdata_flags ?? "") !== (process.env.LLVM_PROFDATA_FLAGS ?? "") ||
    JSON.stringify(profile.packages ?? []) !== JSON.stringify(packages) ||
    JSON.stringify(profile.features ?? []) !== JSON.stringify(features) ||
    parseConfigNumber(profile.config, "threshold") !== threshold ||
    parseConfigNumber(profile.config, "epsilon") !== epsilon
  ) {
    return miss("baseline profile or workflow inputs changed.");
  }
  const commit = sha(process.env.GITHUB_SHA);
  const artifactCommit = sha(metadata.commit);
  const operation = input("operation", "measure");
  const baselineCommit = input("baseline-commit");
  const bootstrapped = input("bootstrapped", "false") === "true";
  const workingDir = input("working-directory", ".");
  const includePaths = parseGlobs(input("include-paths"));
  const excludePaths = parseGlobs(input("exclude-paths"));
  const currentTree = localTreeSha(workspace, commit);
  let treeMatched = false;
  if (operation === "measure" && process.env.GITHUB_EVENT_NAME === "push" && currentTree) {
    let artifactTree = localTreeSha(workspace, artifactCommit);
    if (!artifactTree) {
      const remoteCommit = await request(`git/commits/${artifactCommit}`, "GET", undefined, true);
      artifactTree = remoteCommit?.tree?.sha ?? null;
    }
    treeMatched = Boolean(artifactTree && artifactTree === currentTree);
  }
  let inputsMatched = false;
  if (!treeMatched) {
    if (operation === "measure") {
      inputsMatched =
        artifactCommit !== commit &&
        isAncestor(workspace, artifactCommit, commit) &&
        inputsUnchanged(workspace, workingDir, artifactCommit, commit, includePaths, excludePaths);
    } else if (operation === "compare" && baselineCommit) {
      const baseSha = sha(baselineCommit);
      inputsMatched =
        artifactCommit !== commit &&
        isAncestor(workspace, artifactCommit, baseSha) &&
        inputsUnchanged(workspace, workingDir, artifactCommit, baseSha, includePaths, excludePaths) &&
        inputsUnchanged(workspace, workingDir, baseSha, commit, includePaths, excludePaths);
    }
  }
  if (!treeMatched && !inputsMatched) {
    return miss("commit has CRAP-relevant changes and does not match the candidate tree.");
  }
  const outputDir = join(process.env.RUNNER_TEMP || "/tmp", `cargo-crap-fast-${process.pid}`);
  const currentReportsDir = join(outputDir, "current-reports");
  mkdirSync(currentReportsDir, { recursive: true });
  copyFileSync(baselinePath, join(outputDir, "baseline.json"));
  copyFileSync(badgePath, join(outputDir, "crap-badge.json"));
  copyFileSync(baselinePath, join(currentReportsDir, "absolute.json"));
  copyFileSync(badgePath, join(currentReportsDir, "crap-badge.json"));
  copyFileSync(lcovPath, join(currentReportsDir, "lcov.info"));
  const baselineSource =
    operation === "compare" ? (bootstrapped ? "artifact" : "bootstrap") : bootstrapped ? "none" : "bootstrap";
  if (operation === "compare" && baselineSource !== "bootstrap") {
    const delta = {
      version: baselineReport.version,
      entries: baselineReport.entries.map((entry) => ({
        ...entry,
        baseline_crap: entry.crap,
        delta: 0.0,
        status: "unchanged",
      })),
      removed: [],
    };
    if (baselineReport.diagnostics !== undefined) delta.diagnostics = baselineReport.diagnostics;
    if (baselineReport.try_weight !== undefined) delta.try_weight = baselineReport.try_weight;
    writeFileSync(join(currentReportsDir, "delta.json"), `${JSON.stringify(delta, null, 2)}\n`);
  }
  const debt = baselineReport.entries.filter((entry) => Number(entry.crap ?? 0) > threshold).length;
  const result = classifyVerdict({
    regressed: 0,
    improved: 0,
    new: 0,
    new_above: 0,
    existing_debt: debt,
    removed: 0,
  });
  if (baselineSource === "bootstrap" && (!strictBootstrap || result.quality === "pass")) {
    result.quality = "pass";
    result.severity = "warning";
  }
  result.complete = true;
  result.commit = commit;
  result.baseline_commit = baselineCommit;
  result.baseline_source = baselineSource;
  result.strict_bootstrap = strictBootstrap;
  const nextMetadata = {
    complete: true,
    operation,
    commit,
    baseline_commit: baselineCommit,
    baseline_source: baselineSource,
    profile,
    baseline_hash: hash(baselineBytes),
    badge_hash: hash(badgeBytes),
    run_id: process.env.GITHUB_RUN_ID ?? "",
    head_commit: input("head-commit"),
  };
  writeFileSync(join(outputDir, "metadata.json"), `${JSON.stringify(nextMetadata, null, 2)}\n`);
  writeFileSync(join(outputDir, "result.json"), `${JSON.stringify(result, null, 2)}\n`);
  const summary = buildFastSummary(result, baselineReport, {
    threshold,
    operation,
    commit,
    baselineCommit,
    baselineSource,
    artifactCommit,
    treeMatched,
    packages,
    features,
    mergeFailureMode,
  });
  writeFileSync(join(outputDir, "summary.md"), summary);
  if (process.env.GITHUB_STEP_SUMMARY) appendFileSync(process.env.GITHUB_STEP_SUMMARY, summary);
  const needsRecord =
    operation === "measure" && input("publish-records", "true") === "true"
      ? await checkNeedsRecord([baselineBytes.toString("utf8"), badgeBytes.toString("utf8")], commit)
      : false;
  out("reused", "true");
  out("complete", "true");
  out("quality", result.quality);
  out("severity", result.severity);
  out("report-directory", outputDir);
  out("result", JSON.stringify(result));
  out("needs-record", needsRecord ? "true" : "false");
}
try {
  const phase = input("phase");
  const operations = { resolve, "find-baseline": findBaseline, "fast-reuse": fastReuse, comment, record };
  if (!operations[phase]) throw new Error("Unknown Cargo CRAP GitHub phase");
  await operations[phase]();
} catch (error) {
  console.error(`::error::${error.message}`);
  process.exitCode = 1;
}
