#!/usr/bin/env python3
"""M22 W3-b: report the guest-vs-Rust Component parity of accepted corpus entries.

The measurement itself lives in the runner test
``w3b_measure_accepted_corpus_component_parity`` (``#[ignore]``); this wrapper
runs it with a stable report path and summarises the named verdicts.  It never
edits ``selfhost/script-build-corpus-v0.json`` -- a digest drift is reported as
such, not silently rebaselined.

Usage:
    python tools/measure-m22-w3b-components.py            # run probe + report
    python tools/measure-m22-w3b-components.py --report-only PATH
"""

from __future__ import annotations

import argparse
import collections
import json
import os
import pathlib
import subprocess
import sys
import tempfile

REPO = pathlib.Path(__file__).resolve().parents[1]
RUNNER = REPO / "runner" / "sico-runner"
REPORT = pathlib.Path(tempfile.gettempdir()) / "sico-m22-w3b" / "component-parity.json"
PROBE = "w3b_measure_accepted_corpus_component_parity"

SCHEMA_EXPECTED = 42  # accepted entries in the frozen script-build corpus (2026-11-07)


def run_probe() -> int:
    env = os.environ.copy()
    env["SICO_M22_W3B_REPORT"] = str(REPORT)
    command = [
        "cargo", "test", "--offline", "--test", "selfhost_compiler",
        "--", "--ignored", "--exact", PROBE, "--test-threads=1", "--nocapture",
    ]
    completed = subprocess.run(command, cwd=RUNNER, env=env)
    return completed.returncode


def summarise(path: pathlib.Path) -> int:
    if not path.exists():
        print(f"W3B_REPORT_MISSING {path}")
        return 1
    payload = json.loads(path.read_text(encoding="utf-8"))
    # The probe writes a bare array; the frozen artifact wraps it with a schema.
    if isinstance(payload, dict):
        records = payload.get("entries", [])
        print(f"W3B_ARTIFACT schema={payload.get('schema', '?')}")
    elif isinstance(payload, list):
        records = payload
    else:
        print("W3B_REPORT_SHAPE")
        return 1
    records = list(records)
    if not isinstance(records, list):
        print("W3B_REPORT_SHAPE")
        return 1
    counts: collections.Counter[str] = collections.Counter()
    frozen: collections.Counter[str] = collections.Counter()
    for record in records:
        verdict = str(record.get("axis_verdict", record.get("verdict", "")))
        # Collapse the message-bearing verdicts into their stable family.
        counts[verdict.split(":", 1)[0]] += 1
        frozen[str(record.get("frozen_digest", "unknown"))] += 1
    print(f"W3B_REPORT path={path} entries={len(records)}")
    for family, count in sorted(counts.items()):
        print(f"  axis {family}: {count}")
    for family, count in sorted(frozen.items()):
        print(f"  digest {family}: {count}")
    equal = counts.get("component-equal", 0)
    if len(records) == SCHEMA_EXPECTED and equal == SCHEMA_EXPECTED:
        print("W3B_ALL_EQUAL")
        return 0
    print("W3B_NOT_CLOSED")
    return 2


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--report-only", metavar="PATH", help="summarise an existing report")
    arguments = parser.parse_args()
    if arguments.report_only:
        return summarise(pathlib.Path(arguments.report_only))
    code = run_probe()
    print(f"W3B_PROBE_EXIT {code}")
    return summarise(REPORT)


if __name__ == "__main__":
    raise SystemExit(main())
