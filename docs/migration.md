# Migrating from v4 to v5

Use this guide as the single entrypoint for migrating a repository (or directing an AI coding agent to migrate a repository) from `tars-cloud/actions` `v4` to `v5`.
Replace `@v5` with the published `v5` full commit SHA and a matching version comment once `v5` is released.
No release or repository migration happens automatically.

## 1. Review Behavioral Changes in v5

`v5` introduces automatic change detection, pre-setup Cargo CRAP artifact reuse, narrower language caches and faster single-shell execution across reusable workflows.
Existing callers continue to use the same workflow and composite action paths, runner variables and `TARS_CLOUD_S3_*` settings.

- Built-in change detection is now enabled by default (`change-detection: true`) on `codeql.yaml`, `trivy.yaml` and `cargo-crap.yaml`, and opt-in (`change-detection: false`) on `devenv-ci.yaml`:
  - `codeql.yaml` skips languages whose files did not change on `pull_request`, `merge_group` and `push`.
  - `trivy.yaml` skips scans on `pull_request`, `merge_group` and `push` when only documentation or excluded paths changed.
  - `cargo-crap.yaml` reuses validated artifacts before cache restoration, environment setup and coverage compilation when a trusted same-repository PR or `merge_group` run matches the pushed Git tree SHA or when no CRAP-relevant inputs changed, and skips the `record` job when the orphan `crap` branch already matches.
  - `schedule` and `workflow_dispatch` runs always bypass change detection and run full checks.
  - Skipped jobs still complete with a green status and a job summary so GitHub required status checks do not hang.
- Override path matching consistently across `codeql.yaml`, `trivy.yaml`, `cargo-crap.yaml` and `devenv-ci.yaml`:
  - Set `change-detection: false` to restore unconditional execution on every event.
  - Set `include-paths` (newline-separated globs) to force execution when project-specific paths change.
  - Set `exclude-paths` (newline-separated globs) to ignore additional paths during change detection; `include-paths` takes precedence over `exclude-paths`.
- Narrower toolchains and caches:
  - `codeql.yaml` restores only the language's relevant cache (`cargo` for `rust`, `python` for `python`, `bun` for `javascript-typescript` when a Bun lockfile exists, and `none` for all other languages) and skips devenv/flake setup for `language: actions` when no `setup-command` or `build-command` is configured.
  - `cargo-crap.yaml` restores only `tools: cargo` instead of `tools: auto`.
  - `trivy.yaml` validates Trivy, runs the SARIF scan and runs any optional `gate-config-file` scan inside a single `run-devenv` shell entry (`trivy` and `gate-scan` check names are consolidated into `scan` in `report-status`).
  - `devenv-update.yaml` runs `devenv update` or `nix flake update` directly through the prepared bootstrap CLI instead of entering the previous devShell first.

## 2. Update Workflow and Composite References

Update every `uses:` reference from `@v4` (or its pinned `v4` SHA) to `@v5` (or the published `v5` full commit SHA with a `# v5.x.y` comment).

- `.github/workflows/devenv-ci.yaml` ([copy-paste example](../workflows/devenv-ci/example.yaml)).
- `.github/workflows/devenv-update.yaml` ([copy-paste example](../workflows/devenv-update/example.yaml)).
- `.github/workflows/trivy.yaml` ([copy-paste example](../workflows/trivy/example.yaml)).
- `.github/workflows/codeql.yaml` ([copy-paste example](../workflows/codeql/example.yaml)).
- `.github/workflows/cargo-crap.yaml` ([copy-paste example](../workflows/cargo-crap/example.yaml)).
- `.github/workflows/rust-release-candidate.yaml` ([copy-paste example](../workflows/rust-release-candidate/example.yaml)).
- `.github/workflows/rust-release-prepare.yaml` ([copy-paste example](../workflows/rust-release-prepare/example.yaml)).
- `.github/workflows/rust-release-publish.yaml` ([copy-paste example](../workflows/rust-release-publish/example.yaml)).
- Direct `composite/*` references keep their directory names and inputs.

## 3. Update Caller Triggers and Schedules

Compare each file under `.github/workflows/` against its copy-paste template in `workflows/<name>/example.yaml`.

- Add `merge_group: types: [checks_requested]` to CI, SecOps and Cargo CRAP caller workflows if the repository uses GitHub Merge Queue.
- Split combined SecOps schedules so Trivy runs daily for fresh vulnerability database updates while CodeQL runs weekly (see [SecOps example](../workflows/trivy/example.yaml)).
- Pass `include-paths` or `exclude-paths` where your repository keeps non-standard code or generated assets that should force or skip analysis.
- Pass `change-detection: true` to `devenv-ci.yaml` only if you want docs-only commits to skip lint and tests (leave it unset to keep default lint coverage on documentation changes).

## 4. Check Consumer-Specific Breaking Assumptions

Verify these points if your repository inspects step names or relies on unconditional runs.

- If any automation inspects `trivy.yaml` job summary entries, note that `trivy` and `gate-scan` are consolidated into `scan` and a `changes` entry is added.
- If a CodeQL `actions` job previously relied on environment variables exported by a devenv/flake shell without setting `setup-command` or `build-command`, set `setup-command: ":"` or keep `type: runner` explicitly.
- If a repository requires Cargo CRAP, CodeQL or Trivy to always re-run even when no matching files changed, set `change-detection: false` on that caller job.

## 5. Post-Migration Verification Checklist

Run these checks in the target repository before merging the migration PR.

- Search the repository for leftover `@v4` references and confirm none remain on `tars-cloud/actions` calls.
- Validate workflow syntax and hooks locally (for example `prek run --all-files`, `actionlint` and `yamllint`).
- Open the migration PR and confirm CI, SecOps and Cargo CRAP pass, including required status checks on unchanged languages or docs-only updates.
- Merge the migration PR and verify on the default-branch push that:
  - `Cargo CRAP` reuses a matching PR or `merge_group` artifact when the merged Git tree matches, and updates the orphan `crap` branch only when scores change.
  - `CodeQL` and `Trivy` skip unchanged languages or docs-only diffs while running full scans on `schedule` and `workflow_dispatch`.
