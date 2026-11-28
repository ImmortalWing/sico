#!/usr/bin/env python3
"""M22 W3-b: report the guest-vs-Rust Component parity of accepted corpus entries.

The measurement itself lives in the runner test
``w3b_measure_accepted_corpus_component_parity`` (``#[ignore]``); this wrapper
runs it with a stable report path and summarises the named verdicts.  It never
edits ``selfhost/script-build-corpus-v0.json`` -- a digest drift is reported as
such, not silently rebaselined.

Usage:
    python tools/measure-m22-w3b-components.py            # run probe + report
    python tools/measure-m22-w3b-components.py --allow-source-drift
    python tools/measure-m22-w3b-components.py --report-only PATH
    python tools/measure-m22-w3b-components.py --report-only PATH --write-artifact
"""

from __future__ import annotations

import argparse
import collections
import hashlib
import json
import os
import pathlib
import subprocess
import sys
import tempfile

REPO = pathlib.Path(__file__).resolve().parents[1]
RUNNER = REPO / "runner" / "sico-runner"
REPORT = pathlib.Path(tempfile.gettempdir()) / "sico-m22-w3b" / "component-parity.json"
ARTIFACT = REPO / "selfhost" / "w3b-component-parity-v1.json"
PROBE = "w3b_measure_accepted_corpus_component_parity"

SCHEMA_EXPECTED = 42  # current accepted entries in the frozen script-build corpus
ARTIFACT_FIELDS = {
    "schema",
    "generated_by",
    "source_manifest_sha256",
    "measurement",
    "verdict_families",
    "frozen_digest_drift",
    "honesty",
    "entries",
}
RECORD_FIELDS = {
    "path",
    "source_sha256",
    "frozen_component_sha256",
    "rust_component_sha256",
    "guest_component_sha256",
    "rust_component_bytes",
    "guest_component_bytes",
    "axis_verdict",
    "frozen_digest",
    "validator_status",
}
DRIFT_FIELDS = {"frozen_source_sha256", "source_drift"}


def run_probe(*, allow_source_drift: bool) -> int:
    env = os.environ.copy()
    env["SICO_M22_W3B_REPORT"] = str(REPORT)
    env.pop("SICO_M22_W3B_FILTER", None)
    if allow_source_drift:
        env["SICO_M22_W3B_ALLOW_SOURCE_DRIFT"] = "1"
    else:
        env.pop("SICO_M22_W3B_ALLOW_SOURCE_DRIFT", None)
    REPORT.unlink(missing_ok=True)
    command = [
        "cargo", "test", "--locked", "--offline", "--test", "selfhost_compiler",
        "--", "--ignored", "--exact", PROBE, "--test-threads=1", "--nocapture",
    ]
    completed = subprocess.run(command, cwd=RUNNER, env=env)
    return completed.returncode


def load_records(path: pathlib.Path) -> list[dict] | None:
    if not path.exists():
        print(f"W3B_REPORT_MISSING {path}")
        return None
    payload = json.loads(path.read_text(encoding="utf-8"))
    if isinstance(payload, dict):
        if set(payload) != ARTIFACT_FIELDS or payload.get("schema") != "sico.m22.w3b-component-parity.v1":
            print("W3B_ARTIFACT_SCHEMA")
            return None
        for field in ("generated_by", "measurement", "honesty"):
            if not isinstance(payload.get(field), str) or not payload[field]:
                print("W3B_ARTIFACT_SCHEMA")
                return None
        corpus_bytes = (REPO / "selfhost" / "script-build-corpus-v0.json").read_bytes()
        expected_manifest = hashlib.sha256(corpus_bytes).hexdigest()
        if payload.get("source_manifest_sha256") != expected_manifest:
            print("W3B_ARTIFACT_MANIFEST_DIGEST")
            return None
        records = payload.get("entries")
        if not isinstance(records, list):
            print("W3B_REPORT_SHAPE")
            return None
        print(f"W3B_ARTIFACT schema={payload.get('schema')}")
    elif isinstance(payload, list):
        records = payload
    else:
        print("W3B_REPORT_SHAPE")
        return None
    if not isinstance(records, list) or not all(isinstance(record, dict) for record in records):
        print("W3B_REPORT_SHAPE")
        return None
    if isinstance(payload, dict):
        families = payload.get("verdict_families")
        if not isinstance(families, dict) or not all(
            isinstance(name, str) and name and type(count) is int and count >= 0
            for name, count in families.items()
        ):
            print("W3B_ARTIFACT_SCHEMA")
            return None
        drift = payload.get("frozen_digest_drift")
        if type(drift) is not int or drift < 0:
            print("W3B_ARTIFACT_SCHEMA")
            return None
        actual_families = collections.Counter(
            str(record.get("axis_verdict", "")).removeprefix("guest-domain:invalid-input:")
            for record in records
        )
        actual_drift = sum(record.get("frozen_digest") == "frozen-drift" for record in records)
        if dict(actual_families) != families or drift != actual_drift:
            print("W3B_ARTIFACT_SUMMARY")
            return None
    return records


def is_sha256(value: object) -> bool:
    return (
        isinstance(value, str)
        and len(value) == 64
        and all(character in "0123456789abcdef" for character in value)
    )


def validate_records(
    records: list[dict], *, require_complete: bool, allow_source_drift: bool = False
) -> str | None:
    corpus_path = REPO / "selfhost" / "script-build-corpus-v0.json"
    corpus = json.loads(corpus_path.read_text(encoding="utf-8"))
    accepted = {
        entry["path"]: entry
        for entry in corpus["entries"]
        if entry["rust_script_build"] == "accepted"
    }
    paths = [record.get("path") for record in records]
    if any(not isinstance(path, str) for path in paths):
        return "record path is not text"
    if len(paths) != len(set(paths)):
        return "duplicate corpus path"
    unknown = set(paths) - set(accepted)
    if unknown:
        return f"non-accepted corpus paths: {sorted(unknown)}"
    if require_complete and set(paths) != set(accepted):
        missing = sorted(set(accepted) - set(paths))
        return f"missing accepted corpus paths: {missing}"
    for record in records:
        fields = set(record)
        if fields != RECORD_FIELDS and fields != RECORD_FIELDS | DRIFT_FIELDS:
            return f"{record.get('path', '<missing-path>')}: record schema mismatch"
        path = record["path"]
        entry = accepted[path]
        if fields == RECORD_FIELDS:
            if record.get("source_sha256") != entry["source_sha256"]:
                return f"{path}: source digest mismatch"
        else:
            frozen_source_sha = record.get("frozen_source_sha256")
            source_drift = record.get("source_drift")
            if frozen_source_sha != entry["source_sha256"]:
                return f"{path}: frozen source digest mismatch"
            if not is_sha256(record.get("source_sha256")):
                return f"{path}: invalid current source digest"
            current_source_sha = hashlib.sha256((REPO / path).read_bytes()).hexdigest()
            if record["source_sha256"] != current_source_sha:
                return f"{path}: current source digest disagrees with worktree"
            if type(source_drift) is not bool or source_drift != (
                current_source_sha != frozen_source_sha
            ):
                return f"{path}: source drift verdict disagrees with digests"
            if source_drift and not allow_source_drift:
                return f"{path}: frozen source digest moved; use --allow-source-drift to measure"
        if record.get("frozen_component_sha256") != entry["component_sha256"]:
            return f"{path}: frozen component digest mismatch"
        verdict = record.get("axis_verdict")
        guest_sha = record.get("guest_component_sha256")
        rust_sha = record.get("rust_component_sha256")
        frozen_sha = record.get("frozen_component_sha256")
        frozen_digest = record.get("frozen_digest")
        validator_status = record.get("validator_status")
        if not isinstance(verdict, str) or not verdict:
            return f"{path}: missing axis verdict"
        if not is_sha256(guest_sha) or not is_sha256(rust_sha):
            return f"{path}: invalid guest/Rust component digest"
        if validator_status not in {"accepted", "refused", "not-run"}:
            return f"{path}: invalid validator status"
        expected_frozen_digest = "frozen-equal" if rust_sha == frozen_sha else "frozen-drift"
        if frozen_digest != expected_frozen_digest:
            return f"{path}: frozen digest verdict disagrees with Rust digest"
        for field in ("guest_component_bytes", "rust_component_bytes"):
            if type(record.get(field)) is not int or record[field] < 0:
                return f"{path}: invalid {field}"
        if validator_status == "accepted" and not (
            guest_sha == rust_sha
            and record["guest_component_bytes"] > 0
            and record["rust_component_bytes"] > 0
        ):
            return f"{path}: validator acceptance lacks equal non-empty bytes"
        if verdict == "component-equal":
            if not (
                guest_sha
                and guest_sha == rust_sha == frozen_sha
                and type(record.get("guest_component_bytes")) is int
                and record["guest_component_bytes"] > 0
                and type(record.get("rust_component_bytes")) is int
                and record["rust_component_bytes"] > 0
                and frozen_digest == "frozen-equal"
                and record.get("validator_status") == "accepted"
            ):
                return f"{path}: component-equal lacks equal non-empty bytes, validator acceptance, and frozen digest"
        elif verdict == "component-equal-frozen-drift":
            if not (
                guest_sha
                and guest_sha == rust_sha
                and guest_sha != frozen_sha
                and type(record.get("guest_component_bytes")) is int
                and record["guest_component_bytes"] > 0
                and type(record.get("rust_component_bytes")) is int
                and record["rust_component_bytes"] > 0
                and frozen_digest == "frozen-drift"
                and record.get("validator_status") == "accepted"
            ):
                return f"{path}: frozen-drift lacks equal non-empty guest/Rust bytes and validator acceptance"
    return None


def summarise(records: list[dict], path: pathlib.Path) -> int:
    counts: collections.Counter[str] = collections.Counter()
    frozen: collections.Counter[str] = collections.Counter()
    for record in records:
        verdict = str(record.get("axis_verdict", record.get("verdict", "")))
        counts[verdict.split(":", 1)[0]] += 1
        frozen[str(record.get("frozen_digest", "unknown"))] += 1
    print(f"W3B_REPORT path={path} entries={len(records)}")
    source_drift = sum(record.get("source_drift") is True for record in records)
    print(f"  source drift: {source_drift}")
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


def write_artifact(records: list[dict]) -> int:
    invalid = validate_records(records, require_complete=True, allow_source_drift=True)
    if invalid is not None:
        print(f"W3B_ARTIFACT_INVALID {invalid}")
        return 1
    drifted = [record["path"] for record in records if record.get("source_drift") is True]
    if drifted:
        print(f"W3B_ARTIFACT_SOURCE_DRIFT paths={drifted}")
        return 1
    corpus_path = REPO / "selfhost" / "script-build-corpus-v0.json"
    corpus_bytes = corpus_path.read_bytes()
    families = collections.Counter(
        str(record.get("axis_verdict", "")).removeprefix("guest-domain:invalid-input:")
        for record in records
    )
    artifact = {
        "schema": "sico.m22.w3b-component-parity.v1",
        "generated_by": "tools/measure-m22-w3b-components.py --write-artifact (via tests/selfhost_compiler.rs::w3b_measure_accepted_corpus_component_parity)",
        "source_manifest_sha256": hashlib.sha256(corpus_bytes).hexdigest(),
        "measurement": "guest --emit-component-hex vs sico build --profile script-v0, both over the 42 accepted corpus entries",
        "verdict_families": dict(sorted(families.items())),
        "frozen_digest_drift": sum(
            record.get("frozen_digest") == "frozen-drift" for record in records
        ),
        "honesty": "measurement only; no gate flipped; component-equal requires guest bytes == rust bytes == frozen component_sha256 + wasmparser::Validator; digest drift is reported, never silently rebaselined",
        "entries": records,
    }
    temporary = ARTIFACT.with_suffix(".json.tmp")
    with temporary.open("w", encoding="utf-8", newline="\n") as handle:
        handle.write(json.dumps(artifact, indent=2, ensure_ascii=False) + "\n")
    temporary.replace(ARTIFACT)
    print(f"W3B_ARTIFACT_WRITTEN path={ARTIFACT}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--report-only", metavar="PATH", help="summarise an existing report")
    parser.add_argument(
        "--allow-source-drift",
        action="store_true",
        help="measure current worktree sources while preserving frozen and current digests",
    )
    parser.add_argument(
        "--write-artifact",
        action="store_true",
        help="regenerate the frozen parity artifact from a complete report",
    )
    arguments = parser.parse_args()
    path = pathlib.Path(arguments.report_only) if arguments.report_only else REPORT
    if not arguments.report_only:
        code = run_probe(allow_source_drift=arguments.allow_source_drift)
        print(f"W3B_PROBE_EXIT {code}")
        if code != 0:
            return code
    records = load_records(path)
    if records is None:
        return 1
    invalid = validate_records(
        records,
        require_complete=arguments.write_artifact,
        allow_source_drift=arguments.allow_source_drift,
    )
    if invalid is not None:
        print(f"W3B_REPORT_INVALID {invalid}")
        return 1
    if arguments.write_artifact:
        code = write_artifact(records)
        if code != 0:
            return code
    return summarise(records, path)


if __name__ == "__main__":
    raise SystemExit(main())
