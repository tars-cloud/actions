#!/usr/bin/env bash
set -euo pipefail
source "${BASH_SOURCE[0]%/*}/debug.sh"
debug_start release-rust-tools
if [[ $TARS_DEBUG == true ]]; then export CARGO_TERM_VERBOSE=true; fi

case "${RELEASE_COMMAND:-}" in
candidate | prepare | publish) ;;
*)
	printf '::error::command must be candidate, prepare or publish.\n'
	exit 1
	;;
esac
if [[ ! ${RELEASE_COMMIT:-} =~ ^[a-fA-F0-9]{40}([a-fA-F0-9]{24})?$ ]]; then
	printf '::error::commit-sha must be a full 40- or 64-character commit SHA.\n'
	exit 1
fi
# Clean devenv shells discard the runner PATH; their profile lists declared tools.
if [[ -n ${RELEASE_PATH_BOUNDARY:-} && $PATH == *":$RELEASE_PATH_BOUNDARY:"* ]]; then
	tool_path=${PATH%%":$RELEASE_PATH_BOUNDARY:"*}
else
	tool_path=${DEVENV_PROFILE:+$DEVENV_PROFILE/bin}
	if [[ -n $tool_path ]]; then export PATH="$tool_path:$PATH"; fi
fi
for tool in cargo rustc convco git gh sha256sum; do
	if [[ -z $tool_path ]] || ! PATH="$tool_path" command -v "$tool" >/dev/null; then
		printf '::error::Add %s to the consumer devenv environment and update its lockfile.\n' "$tool"
		exit 1
	fi
done
host=$(rustc -vV)
version=${host%%$'\n'*}
if [[ ! $version =~ ^rustc\ ([0-9]+)\.([0-9]+)\. ||
	(${BASH_REMATCH[1]:-0} -eq 1 && ${BASH_REMATCH[2]:-0} -lt 88) ]]; then
	printf '::error::The release tool requires Rust 1.88 or newer in the consumer environment.\n'
	exit 1
fi
host=${host##*$'\nhost: '}
host=${host%%$'\n'*}
if [[ ! $host =~ ^(x86_64|aarch64)-unknown-linux-(gnu|musl)$ ]]; then
	printf '::error::The release tool requires a native Linux Rust compiler.\n'
	exit 1
fi
consumer=$PWD
tool_root=$(cd "$RELEASE_ACTION_ROOT/../.." && pwd)
tool_target="$RUNNER_TEMP/release-rust-tool"
# Build the bundled revision independently of consumer Cargo configuration and output caches.
(
	cd "$tool_root"
	CARGO_TARGET_DIR="$tool_target" cargo build --locked --package actions-release --target "$host"
)
args=(rust "$RELEASE_COMMAND" --commit "$RELEASE_COMMIT")
if [[ $RELEASE_COMMAND != publish ]]; then
	args+=(--pending-release-policy "${RELEASE_PENDING_POLICY:-refresh-unpublished}")
fi
case "${RELEASE_RECOVER_PENDING:-false}" in
false) ;;
true)
	if [[ $RELEASE_COMMAND != candidate ]]; then
		printf '::error::recover-pending is supported only for candidate inspection.\n'
		exit 1
	fi
	args+=(--recover-pending)
	;;
*)
	printf '::error::recover-pending must be true or false.\n'
	exit 1
	;;
esac
if [[ -n ${RELEASE_REPLACE_UNPUBLISHED:-} ]]; then
	if [[ $RELEASE_COMMAND == publish ]]; then
		printf '::error::Replacement prepares a fresh release PR; publish its approved merge instead.\n'
		exit 1
	fi
	args+=(--replace-unpublished "$RELEASE_REPLACE_UNPUBLISHED")
fi
case "${RELEASE_RECOVERY:-false}" in
false) ;;
true)
	if [[ $RELEASE_COMMAND == prepare ]]; then
		printf '::error::Recovery cannot prepare a new release.\n'
		exit 1
	fi
	args+=(--recovery)
	;;
*)
	printf '::error::recovery must be true or false.\n'
	exit 1
	;;
esac
if [[ $RELEASE_COMMAND == publish ]]; then
	args+=(--artifact-run-id "$RELEASE_ARTIFACT_RUN" --manifest-artifact "$RELEASE_MANIFEST")
fi
cd "$consumer"
"$tool_target/$host/debug/actions-release" "${args[@]}"
