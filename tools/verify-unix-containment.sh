#!/usr/bin/env bash
# STEP-0738 Unix containment verification driver (M37 / M28 gate 3 residual).
#
# Runs the cfg(unix) process-containment paths on a real Linux host:
#
#   1. `sico-process-provider` containment corpus (root workspace)
#   2. `runner/sico-runner` `process_corpus`
#   3. the `unix-containment-driver` residual harness (setsid escape /
#      capture-finish / stdin-join boundedness against the real typed surface)
#
# The script has two halves. Run from the Windows host (or any host with the
# Docker CLI and a reachable Docker daemon) it constructs and prints the exact
# `docker run` command (worktree bind-mounted read-only, build artifacts in a
# container-local target dir) and executes it. Inside the container (the
# `SICO_UNIX_VERIFY_IN_CONTAINER=1` half) it records the toolchain, runs the
# three stages and echoes every exit code.
#
# Usage:
#   tools/verify-unix-containment.sh [--image <rust-image>] [--no-run]
#
#   --image   override the Rust toolchain image (default
#             docker.1panel.live/library/rust:1.100 — the registry mirror this
#             host reaches; Docker Hub is blocked on the evidence network)
#   --no-run  print the exact container command without executing it
#
# Never edits product code: it only builds and runs. The worktree is mounted
# read-only so the container cannot mutate the checkout.

set -uo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
IMAGE="${SICO_RUST_IMAGE:-docker.1panel.live/library/rust:1.100}"
RUN_IT=1
while [ $# -gt 0 ]; do
  case "$1" in
    --image) IMAGE="$2"; shift 2 ;;
    --no-run) RUN_IT=0; shift ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done

# ---------------------------------------------------------------------------
# In-container half: the actual verification pipeline.
# ---------------------------------------------------------------------------
if [ "${SICO_UNIX_VERIFY_IN_CONTAINER:-0}" = "1" ]; then
  REPO="/workspace"
  echo "=== in-container: repo=$REPO ==="
  echo "rustc: $(rustc --version 2>&1)"
  echo "cargo: $(cargo --version 2>&1)"
  if [ -f "$REPO/rust-toolchain.toml" ]; then
    echo "=== rust-toolchain.toml ==="
    cat "$REPO/rust-toolchain.toml"
  else
    echo "(no rust-toolchain.toml)"
  fi
  echo "=== uname ==="
  uname -a

  # Stage 1: sico-process-provider containment corpus (root workspace).
  echo
  echo "=== STAGE 1: sico-process-provider provider_corpus (root workspace) ==="
  export CARGO_TARGET_DIR=/tmp/t-root
  (cd "$REPO" && cargo test -p sico-process-provider --test provider_corpus 2>&1 | tail -40)
  echo "STAGE1_PROVIDER_CORPUS_EXIT=${PIPESTATUS[0]}"

  # Stage 2: runner/sico-runner process_corpus (separate workspace).
  echo
  echo "=== STAGE 2: runner/sico-runner process_corpus ==="
  export CARGO_TARGET_DIR=/tmp/t-runner
  (cd "$REPO/runner/sico-runner" && cargo test --test process_corpus 2>&1 | tail -40)
  echo "STAGE2_PROCESS_CORPUS_EXIT=${PIPESTATUS[0]}"

  # Stage 3: the residual harness (builds sico-runner + the setsid helper).
  echo
  echo "=== STAGE 3: unix-containment-driver build ==="
  export CARGO_TARGET_DIR=/tmp/t-driver
  (cd "$REPO" && cargo build --manifest-path tools/unix-containment-driver/Cargo.toml 2>&1 | tail -30)
  echo "STAGE3_DRIVER_BUILD_EXIT=${PIPESTATUS[0]}"
  echo
  echo "=== STAGE 3b: setup probe (OS-level pgid arrangement) ==="
  /tmp/t-driver/debug/unix-containment-driver --probe
  echo
  # STAGE 3c — the isolated residual phases. This loop is the PRIMARY evidence
  # (evidence §6.2): each phase runs as its own driver process, so the leak
  # baseline is exactly the pre-existing container state and every survivor is
  # attributed to the phase that spawned it. A phase that escapes keeps a live
  # descendant that would otherwise pollute the following phase.
  echo "=== STAGE 3c: isolated residual phases (PRIMARY evidence, one process each) ==="
  PHASES=(tree stdin-in-group stdin-setsid capture-in-group capture-setsid drop-in-group drop-setsid)
  for phase in "${PHASES[@]}"; do
    echo "--- --phase=${phase}"
    /tmp/t-driver/debug/unix-containment-driver --phase="${phase}"
    echo "PHASE_${phase}_EXIT=$?"
  done
  echo "STAGE3C_PHASES_DONE"
  echo
  # STAGE 3d — the whole sequence as a single experiment (corroboration).
  echo "=== STAGE 3d: full sequence run (corroboration) ==="
  /tmp/t-driver/debug/unix-containment-driver
  echo "STAGE3_DRIVER_EXIT=$?"
  echo
  echo "=== in-container pipeline complete ==="
  exit 0
fi

# ---------------------------------------------------------------------------
# Host half: build and run the container.
# ---------------------------------------------------------------------------
# The worktree is mounted read-only; every build target dir is container-local
# (/tmp/t-*), so a Windows bind mount is never written to by cargo.
# The mount source is the repo root as the Docker CLI on Windows expects it
# (Git Bash gives `/d/...`; Docker needs `D:/...`).
MOUNT_SRC="${REPO_ROOT#/}"
case "$MOUNT_SRC" in
  [A-Za-z]/*) MOUNT_DRIVE="$(printf '%s' "${MOUNT_SRC%%/*}" | tr '[:lower:]' '[:upper:]')"; MOUNT_SRC="${MOUNT_DRIVE}:/${MOUNT_SRC#*/}" ;;
esac
DOCKER_CMD=(docker run --rm -e SICO_UNIX_VERIFY_IN_CONTAINER=1 \
  -e CARGO_NET_GIT_FETCH_WITH_CLI=true \
  -v "${MOUNT_SRC}:/workspace:ro" \
  "$IMAGE" bash -c 'cd /workspace && /workspace/tools/verify-unix-containment.sh')

echo "=== image ==="
echo "$IMAGE"
echo "=== image digest ==="
docker image inspect "$IMAGE" --format '{{index .RepoDigests 0}}' 2>/dev/null \
  || docker image inspect "$IMAGE" --format '{{.Id}}' 2>/dev/null \
  || echo "(image not local yet; run 'docker pull $IMAGE' first)"
echo "=== exact container command ==="
printf '  %s\n' "${DOCKER_CMD[*]}"
if [ "$RUN_IT" = "0" ]; then
  echo "(--no-run: not executing)"
  exit 0
fi
echo "=== executing container command ==="
"${DOCKER_CMD[@]}"
echo "CONTAINER_EXIT=$?"
