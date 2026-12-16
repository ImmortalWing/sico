#!/usr/bin/env bash
# verify-linux-build.sh — compile both Sico Cargo workspaces for Linux.
#
# The Sico repo has two separate Cargo workspaces (the root workspace and
# `runner/sico-runner`). The Windows CI builds only the Windows arms, so a
# `cfg(unix)`-only compile error (e.g. a missing
# `std::os::unix::process::ExitStatusExt` import, E0599, which broke
# `sico-runner` on Linux) can exist on a merged tree without any gate
# noticing. This script builds both workspaces' product surface on the host it
# runs on, so the check is repeatable outside CI.
#
# This script MUST run inside a Linux environment (a real Linux host, WSL2, or
# the Docker container below). On a non-Linux host it cannot compile the
# `cfg(unix)` arms, so it refuses instead of pretending.
#
# Usage (inside a Linux environment, with the repo checked out):
#
#     ./tools/verify-linux-build.sh [REPO_ROOT]
#
# REPO_ROOT defaults to the repository root (two levels above this script).
# Set CARGO_TARGET_DIR to keep build artifacts out of the repo, e.g.
#     CARGO_TARGET_DIR=/tmp/sico-linux-target ./tools/verify-linux-build.sh
#
# Both workspaces are checked with the SAME commands the `linux-build` CI job
# runs (`.github/workflows/m22-w1-ci.yml`), so a green run here means the CI
# job would be green too. Each workspace reports PASS/FAIL and its exit code;
# the script exits non-zero if either fails.
#
# ---------------------------------------------------------------------------
# Docker equivalent (run from a Windows host; Docker Desktop must be running).
# The worktree is mounted read-write and build products are kept out of the
# repo in a volume. The image is the pinned `rust:1.100` mirror; the workspace
# `rust-toolchain.toml` selects the toolchain (verify with `rustc --version`).
#
#   docker run --rm \
#     -v "D:\\path\\to\\sico:/workspace" \
#     -v sico-linux-target:/build/target \
#     -e CARGO_TARGET_DIR=/build/target \
#     docker.1panel.live/library/rust:1.100@sha256:df62ac7989cb1de3fe91497ed50fdb5148534baafcb75bdabef0a5f7b965f7a2 \
#     bash -c 'cd /workspace && ./tools/verify-linux-build.sh'
#
# Do NOT inject TMPDIR/TMP/TEMP: Docker Desktop rewrites injected values to a
# host %TEMP% path that fails on a read-only mount.
# ---------------------------------------------------------------------------
set -u

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="${1:-$(cd "$SCRIPT_DIR/.." && pwd)}"

if [[ "$(uname -s)" != "Linux" ]]; then
    echo "verify-linux-build.sh: refusing to run on $(uname -s) — the cfg(unix) arms can only be compiled on a Linux host." >&2
    echo "Use WSL2 or the Docker invocation in the script header." >&2
    exit 2
fi

if ! command -v cargo >/dev/null 2>&1; then
    echo "verify-linux-build.sh: cargo not found on PATH." >&2
    exit 2
fi

cd "$REPO_ROOT" || { echo "verify-linux-build.sh: cannot cd to $REPO_ROOT" >&2; exit 2; }

fail=0

check_workspace() {
    local label="$1"
    shift
    echo "== $label =="
    echo "   cd $PWD && cargo $*"
    if cargo "$@"; then
        echo "   $label: PASS"
    else
        echo "   $label: FAIL"
        fail=1
    fi
    echo
}

check_workspace "root workspace (libs + bins)" check --locked --workspace
check_workspace "runner workspace (libs + bins)" check --locked --workspace \
    --manifest-path runner/sico-runner/Cargo.toml

if [[ "$fail" -ne 0 ]]; then
    echo "verify-linux-build.sh: FAILED — see the workspace output above."
    exit 1
fi

echo "verify-linux-build.sh: both workspaces compile for Linux."
exit 0
