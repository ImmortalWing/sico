#!/usr/bin/env python3
"""Measure and validate independent M22 W3-b component and semantic axes.

The ignored runner probe executes the 42 accepted frozen corpus entries through
both compilers, validates each available Component independently, and compares
typed runner outcomes for three bounded ScriptInput vectors. This wrapper never
rewrites the frozen corpus and never treats probe success as M22 gate closure.
"""

from __future__ import annotations

import argparse
import collections
import hashlib
import json
import os
import pathlib
import subprocess
import tempfile

REPO = pathlib.Path(__file__).resolve().parents[1]
RUNNER = REPO / "runner" / "sico-runner"
REPORT = pathlib.Path(tempfile.gettempdir()) / "sico-m22-w3b" / "semantic-parity.json"
ARTIFACT = REPO / "selfhost" / "w3b-semantic-parity-v1.json"
PROBE = "w3b_measure_accepted_corpus_semantic_parity"
SCHEMA = "sico.m22.w3b-semantic-parity.v1"
CASE_NAMES = ["empty", "text", "binary"]

TOP_FIELDS = {
    "schema",
    "source_manifest_sha256",
    "source_manifest",
    "accepted_entries",
    "measured_entries",
    "complete",
    "guest_compiler_component_sha256",
    "guest_compiler_sources",
    "runner_limits",
    "authority",
    "semantic_case_names",
    "semantic_cases",
    "summary",
    "entries",
}
RECORD_FIELDS = {
    "path",
    "source_sha256",
    "source_worktree_sha256",
    "frozen_component_sha256",
    "rust_component_sha256",
    "guest_component_sha256",
    "rust_component_bytes",
    "guest_component_bytes",
    "component_parity",
    "rust_validator_status",
    "guest_validator_status",
    "frozen_digest",
    "semantic_status",
    "semantic_cases",
    "rust_error",
    "guest_error",
}
CASE_FIELDS = {"name", "rust", "guest", "verdict"}
CASE_DEFINITION_FIELDS = {"name", "arguments", "stdin_hex", "input_sha256"}
SUMMARY_AXES = {
    "component_parity",
    "rust_validator_status",
    "guest_validator_status",
    "frozen_digest",
    "semantic_status",
    "semantic_case_verdicts",
}


def is_sha256(value: object) -> bool:
    return (
        isinstance(value, str)
        and len(value) == 64
        and all(character in "0123456789abcdef" for character in value)
    )


def counter_values(records: list[dict], field: str) -> collections.Counter[str]:
    return collections.Counter(str(record[field]) for record in records)


def validate_payload(payload: object, *, require_complete: bool) -> str | None:
    if not isinstance(payload, dict) or set(payload) != TOP_FIELDS:
        return "top-level schema mismatch"
    if payload["schema"] != SCHEMA:
        return "unexpected schema"
    corpus_path = REPO / "selfhost" / "script-build-corpus-v0.json"
    corpus_bytes = corpus_path.read_bytes()
    if payload["source_manifest_sha256"] != hashlib.sha256(corpus_bytes).hexdigest():
        return "source manifest digest mismatch"
    if payload["source_manifest"] != "selfhost/script-build-corpus-v0.json":
        return "source manifest path mismatch"
    corpus = json.loads(corpus_bytes)
    accepted = {
        entry["path"]: entry
        for entry in corpus["entries"]
        if entry["rust_script_build"] == "accepted"
    }
    if payload["accepted_entries"] != len(accepted):
        return "accepted entry count mismatch"
    if type(payload["complete"]) is not bool:
        return "complete is not boolean"
    if not is_sha256(payload["guest_compiler_component_sha256"]):
        return "invalid guest compiler Component digest"
    sources = payload["guest_compiler_sources"]
    if not isinstance(sources, list) or len(sources) != 5:
        return "guest compiler source set mismatch"
    source_names = set()
    for source in sources:
        if not isinstance(source, dict) or set(source) != {"path", "source_sha256"}:
            return "guest compiler source schema mismatch"
        if not isinstance(source["path"], str) or not source["path"].startswith("selfhost/"):
            return "invalid guest compiler source path"
        if not is_sha256(source["source_sha256"]):
            return "invalid guest compiler source digest"
        source_names.add(source["path"])
    if source_names != {
        "selfhost/compiler.sico",
        "selfhost/compiler_lexer.sico",
        "selfhost/compiler_parser.sico",
        "selfhost/parser.sico",
        "selfhost/codegen.sico",
    }:
        return "guest compiler source set mismatch"
    limits = payload["runner_limits"]
    if not isinstance(limits, dict) or set(limits) != {
        "fuel",
        "timeout_ms",
        "memory_bytes",
        "hostcall_fuel",
    }:
        return "runner limits schema mismatch"
    if any(type(value) is not int or value <= 0 for value in limits.values()):
        return "runner limits must be positive integers"
    if payload["authority"] != "default-deny filesystem and network grants":
        return "authority scope changed"
    if payload["semantic_case_names"] != CASE_NAMES:
        return "semantic case names mismatch"
    definitions = payload["semantic_cases"]
    if not isinstance(definitions, list) or len(definitions) != len(CASE_NAMES):
        return "semantic case definition count mismatch"
    for name, definition in zip(CASE_NAMES, definitions, strict=True):
        if not isinstance(definition, dict) or set(definition) != CASE_DEFINITION_FIELDS:
            return "semantic case definition schema mismatch"
        if definition["name"] != name:
            return "semantic case definition order mismatch"
        if not isinstance(definition["arguments"], list) or not all(
            isinstance(argument, str) for argument in definition["arguments"]
        ):
            return "semantic arguments must be text"
        try:
            stdin = bytes.fromhex(definition["stdin_hex"])
        except (TypeError, ValueError):
            return "invalid semantic stdin hex"
        if definition["stdin_hex"] != stdin.hex():
            return "semantic stdin hex is not canonical"
        identity = json.dumps(
            [definition["arguments"], definition["stdin_hex"]],
            ensure_ascii=False,
            separators=(",", ":"),
        ).encode()
        if definition["input_sha256"] != hashlib.sha256(identity).hexdigest():
            return "semantic input digest mismatch"
    records = payload["entries"]
    if not isinstance(records, list) or not all(isinstance(record, dict) for record in records):
        return "entries must be objects"
    paths = [record.get("path") for record in records]
    if any(not isinstance(path, str) for path in paths):
        return "record path is not text"
    if len(paths) != len(set(paths)):
        return "duplicate corpus path"
    if set(paths) - set(accepted):
        return "non-accepted corpus paths"
    if require_complete and set(paths) != set(accepted):
        return "missing accepted corpus paths"
    if payload["measured_entries"] != len(records):
        return "measured entry count mismatch"
    if payload["complete"] != (set(paths) == set(accepted)):
        return "complete flag disagrees with entry coverage"
    for record in records:
        path = record["path"]
        if set(record) != RECORD_FIELDS:
            return f"{path}: record schema mismatch"
        frozen_entry = accepted[path]
        if record["source_sha256"] != frozen_entry["source_sha256"]:
            return f"{path}: source digest mismatch"
        worktree_source = (REPO / path).read_bytes()
        if record["source_worktree_sha256"] != hashlib.sha256(worktree_source).hexdigest():
            return f"{path}: worktree source digest mismatch"
        if record["source_sha256"] != hashlib.sha256(
            worktree_source.replace(b"\r\n", b"\n")
        ).hexdigest():
            return f"{path}: canonical source digest mismatch"
        if record["frozen_component_sha256"] != frozen_entry["component_sha256"]:
            return f"{path}: frozen Component digest mismatch"
        rust_sha = record["rust_component_sha256"]
        guest_sha = record["guest_component_sha256"]
        for side, digest in (("rust", rust_sha), ("guest", guest_sha)):
            size = record[f"{side}_component_bytes"]
            if type(size) is not int or size < 0:
                return f"{path}: invalid {side} Component size"
            if size == 0 and digest is not None:
                return f"{path}: unavailable {side} Component has a digest"
            if size > 0 and not is_sha256(digest):
                return f"{path}: available {side} Component lacks a digest"
        expected_component = (
            "equal"
            if rust_sha is not None and rust_sha == guest_sha
            else "mismatch"
            if rust_sha is not None and guest_sha is not None
            else "rust-unavailable"
            if rust_sha is None
            else "guest-unavailable"
        )
        if record["component_parity"] != expected_component:
            return f"{path}: component axis disagrees with digests"
        expected_frozen = (
            "rust-unavailable"
            if rust_sha is None
            else "equal"
            if rust_sha == record["frozen_component_sha256"]
            else "drift"
        )
        if record["frozen_digest"] != expected_frozen:
            return f"{path}: frozen axis disagrees with Rust digest"
        for field in ("rust_validator_status", "guest_validator_status"):
            status = record[field]
            if status not in {"accepted", "refused", "not-run"}:
                return f"{path}: invalid {field}"
            available = record[f"{field.removesuffix('_validator_status')}_component_bytes"] > 0
            if (status == "not-run") == available:
                return f"{path}: {field} disagrees with Component availability"
        if not isinstance(record["rust_error"], str) or not isinstance(record["guest_error"], str):
            return f"{path}: compiler errors must be text"
        cases = record["semantic_cases"]
        if not isinstance(cases, list) or len(cases) != len(CASE_NAMES):
            return f"{path}: semantic case count mismatch"
        equal = True
        ran = True
        for name, case in zip(CASE_NAMES, cases, strict=True):
            if not isinstance(case, dict) or set(case) != CASE_FIELDS:
                return f"{path}: semantic case schema mismatch"
            if case["name"] != name:
                return f"{path}: semantic case order mismatch"
            if not isinstance(case["rust"], dict) or not isinstance(case["guest"], dict):
                return f"{path}: semantic outcomes must be objects"
            both_ran = (
                case["rust"].get("kind") != "not-run"
                and case["guest"].get("kind") != "not-run"
            )
            expected = (
                "not-run"
                if not both_ran
                else "equal"
                if case["rust"] == case["guest"]
                else "mismatch"
            )
            if case["verdict"] != expected:
                return f"{path}/{name}: semantic verdict disagrees with outcomes"
            ran &= both_ran
            equal &= case["rust"] == case["guest"]
        expected_semantic = (
            "equal" if ran and equal else "mismatch" if ran else "not-run"
        )
        if record["semantic_status"] != expected_semantic:
            return f"{path}: semantic axis disagrees with case outcomes"
    summary = payload["summary"]
    if not isinstance(summary, dict) or set(summary) != SUMMARY_AXES:
        return "summary schema mismatch"
    expected_summary = {
        "component_parity": counter_values(records, "component_parity"),
        "rust_validator_status": counter_values(records, "rust_validator_status"),
        "guest_validator_status": counter_values(records, "guest_validator_status"),
        "frozen_digest": counter_values(records, "frozen_digest"),
        "semantic_status": counter_values(records, "semantic_status"),
        "semantic_case_verdicts": collections.Counter(
            str(case["verdict"])
            for record in records
            for case in record["semantic_cases"]
        ),
    }
    for axis, expected in expected_summary.items():
        actual = summary[axis]
        if not isinstance(actual, dict) or any(
            not isinstance(name, str) or type(count) is not int or count < 0
            for name, count in actual.items()
        ):
            return f"{axis}: summary shape mismatch"
        if actual != dict(expected):
            return f"{axis}: summary disagrees with entries"
    if require_complete and not payload["complete"]:
        return "complete report required"
    return None


def run_probe() -> int:
    env = os.environ.copy()
    env["SICO_M22_W3B_REPORT"] = str(REPORT)
    env.pop("SICO_M22_W3B_FILTER", None)
    REPORT.unlink(missing_ok=True)
    command = [
        "cargo",
        "test",
        "--locked",
        "--offline",
        "--test",
        "selfhost_compiler",
        "--",
        "--ignored",
        "--exact",
        PROBE,
        "--test-threads=1",
        "--nocapture",
    ]
    return subprocess.run(command, cwd=RUNNER, env=env).returncode


def summarise(payload: dict, path: pathlib.Path) -> int:
    print(f"W3B_SEMANTIC_REPORT path={path} entries={len(payload['entries'])}")
    for axis, counts in payload["summary"].items():
        rendered = " ".join(f"{name}={count}" for name, count in sorted(counts.items()))
        print(f"  {axis}: {rendered}")
    complete = payload["complete"]
    semantic_equal = payload["summary"]["semantic_status"] == {"equal": 42}
    validators_accepted = (
        payload["summary"]["rust_validator_status"] == {"accepted": 42}
        and payload["summary"]["guest_validator_status"] == {"accepted": 42}
    )
    if complete and semantic_equal and validators_accepted:
        print("W3B_SEMANTIC_PROBE_ALL_EQUAL")
        print("W3B_NOT_FULL_E2E_OR_GATE_CLOSURE: generic default-deny probes only")
        return 0
    print("W3B_SEMANTIC_NOT_CLOSED")
    return 2


def write_artifact(payload: dict) -> None:
    temporary = ARTIFACT.with_suffix(".json.tmp")
    temporary.write_text(
        json.dumps(payload, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
        newline="\n",
    )
    temporary.replace(ARTIFACT)
    print(f"W3B_SEMANTIC_ARTIFACT_WRITTEN path={ARTIFACT}")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--report-only", metavar="PATH")
    parser.add_argument("--write-artifact", action="store_true")
    arguments = parser.parse_args()
    path = pathlib.Path(arguments.report_only) if arguments.report_only else REPORT
    if not arguments.report_only:
        code = run_probe()
        print(f"W3B_SEMANTIC_PROBE_EXIT {code}")
        if code != 0:
            return code
    if not path.exists():
        print(f"W3B_SEMANTIC_REPORT_MISSING {path}")
        return 1
    try:
        payload = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        print(f"W3B_SEMANTIC_REPORT_INVALID {error}")
        return 1
    invalid = validate_payload(payload, require_complete=arguments.write_artifact)
    if invalid is not None:
        print(f"W3B_SEMANTIC_REPORT_INVALID {invalid}")
        return 1
    if arguments.write_artifact:
        write_artifact(payload)
    return summarise(payload, path)


if __name__ == "__main__":
    raise SystemExit(main())
