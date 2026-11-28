#!/usr/bin/env python3
"""M22 W4 refusal-axis reconciliation for the self-hosting corpus.

W4 (AGENTS.md section 10.11-C / plan section 3.3.7) requires the guest
self-host frontend's refusal behaviour to be reconciled per corpus entry
against the Rust oracle's frozen expectation, on the (verdict, diagnostic id,
span) triple.  This script is the read-only reconciliation driver.

Two corpora share the same path set (235 entries):

* ``selfhost/script-build-corpus-v0.json``  -- the W4 target set.  Its refused
  entries (``rust_script_build == "refused"``) carry the frozen build-stage
  diagnostic ids.  At the STEP-0220 freeze this was 37 accepted / 178 refused
  (LEXICAL 116 / SCRIPT_ABI 28 / misc 34); the current file has drifted to
  42 accepted / 193 refused (LEXICAL 116 / SCRIPT_ABI 31 / misc 46).  The
  SCRIPT_ABI entries are explicitly NOT guest-frontend-reachable
  (``check = accepted`` / ``build = refused``; STEP-0561 documented the
  exclusion), so they are classified ``not-guest-reachable`` rather than run
  through the guest and misreported as a soundness hole.

* ``selfhost/corpus-v0.json`` -- the check-stage corpus.  Its refused entries
  (``rust_check == "refused"``, currently 162 = LEXICAL 116 + E-code 46) are
  exactly the guest-frontend-reachable subset, and this is the set the frozen
  parity probe ``tools/probe-m22-corpus-parity.ps1`` runs against.

The guest is compiled once from the five current selfhost sources, then the
source is piped on stdin to that fixed Component through ``sico-runner``.  The
W4 measurement uses the existing differential-harness budget (800B fuel); the
runner's other defaults (150 s, 2560 MiB, 128 MiB hostcall fuel) are recorded in
the report.  The guest's refusal identity is the ``ERR:`` marker in its outcome
JSON.  Classification follows ``selfhost/corpus-parity-map-v1.json`` (the
STEP-0564 mapping contract):

    exact       guest refused AND (rust id -> guest code) pair is registered
    structural  guest refused but the pair is NOT registered (verdict-only)
    zero        guest did NOT refuse (lowered = soundness hole, failed = fuel
                wall or other runtime failure)
    not-guest-reachable  SCRIPT_ABI exclusion (build-stage only)

SPAN AXIS: the frozen corpora carry no span and the guest emits a bare
``ERR:E-SH-IR-*`` code with no span.  True (verdict, id, span) triple parity is
structurally unreachable with current evidence -- registered as a residual gap
in ``selfhost/corpus-parity-map-v1.json`` .span_axis -- so this script reports
the span axis as ``not-comparable`` and does not assert span equality.  It
never fabricates an expected span.

The script is read-only by default: it prints a per-entry line plus a summary,
and only writes files when an explicit ``--out`` (CSV) or ``--json-out``
(JSON) path is given.  ``--update`` (freeze the measured expectations) is
deliberately fail-closed: it requires an explicit ``--freeze-out`` path and
refuses to overwrite an existing file or any path under ``selfhost/``, so a
stray invocation cannot clobber a frozen corpus.

Usage:
    python tools/reconcile-m22-w4-refusals.py                 # build corpus, all, stdout
    python tools/reconcile-m22-w4-refusals.py --corpus check --limit 40
    python tools/reconcile-m22-w4-refusals.py --corpus check --out target/tmp/w4.csv
    python tools/reconcile-m22-w4-refusals.py --corpus check --json-out target/tmp/w4.json
    python tools/reconcile-m22-w4-refusals.py --corpus check --validate-report target/tmp/w4.json
    python tools/reconcile-m22-w4-refusals.py --update --freeze-out target/tmp/w4-freeze.json

Set ``SICO_CLI`` and ``SICO_RUNNER`` to select explicit binary paths; the
legacy ``target/debug`` locations remain the defaults.
"""

from __future__ import annotations

import argparse
import csv
import hashlib
import json
import os
import pathlib
import subprocess
import sys
import tempfile

REPO = pathlib.Path(__file__).resolve().parents[1]

CORPUS_CHECK = REPO / "selfhost" / "corpus-v0.json"
CORPUS_BUILD = REPO / "selfhost" / "script-build-corpus-v0.json"
MAP = REPO / "selfhost" / "corpus-parity-map-v1.json"
GUEST = REPO / "selfhost" / "compiler.sico"
CLI = pathlib.Path(
    os.environ.get("SICO_CLI", REPO / "target" / "debug" / "sico.exe")
)
RUNNER = pathlib.Path(
    os.environ.get(
        "SICO_RUNNER",
        REPO / "runner" / "sico-runner" / "target" / "debug" / "sico-runner.exe",
    )
)

REPORT_SCHEMA = "sico.m22.w4-refusal-reconcile.v1"
RUNNER_TIMEOUT_SECONDS = 150
GUEST_FUEL = 800_000_000_000
COMPILER_SOURCES = (
    "selfhost/compiler.sico",
    "selfhost/compiler_lexer.sico",
    "selfhost/compiler_parser.sico",
    "selfhost/parser.sico",
    "selfhost/codegen.sico",
)
COMPILER_COMPONENT: pathlib.Path | None = None
EXECUTION_IDENTITY: dict = {}

# Frozen corpus-baseline counts for the build corpus (the tool's default
# corpus).  STEP-0220 froze 37 accepted / 178 refused (LEXICAL 116 /
# SCRIPT_ABI 28 / misc 34).  Owner directive 2026-11-28 (M22 plan item 3)
# re-aligned the baseline to the current ``script-build-corpus-v0.json``
# composition: 42 accepted / 193 refused (LEXICAL 116 / SCRIPT_ABI 31 /
# misc 46).  The old 178 numbers stay documented in the module docstring as
# the historical freeze point; they are no longer the comparison target.
#
# Note the check corpus (``--corpus check``) is *not* expected to match these
# counts: it carries the guest-frontend-reachable subset only (162 = LEXICAL
# 116 + misc 46), because the 31 SCRIPT_ABI entries are build-stage only and
# classify as ``not-guest-reachable`` there.  ``composition_matches_frozen``
# is therefore asserted true only for the build corpus.
FROZEN_TOTAL = 193
FROZEN_LEXICAL = 116
FROZEN_SCRIPT_ABI = 31
FROZEN_MISC = 46

# Expected span is structurally unavailable (see module docstring).
SPAN_STATUS = "not-comparable: frozen corpus carries no span; guest emits a bare ERR:E-SH-IR-* code with no span (see selfhost/corpus-parity-map-v1.json .span_axis)"


def die(message: str) -> None:
    print(f"ERROR: {message}", file=sys.stderr)
    sys.exit(1)


def load_json(path: pathlib.Path):
    if not path.is_file():
        die(f"required input not found: {path}")
    try:
        with open(path, encoding="utf-8") as fh:
            return json.load(fh)
    except json.JSONDecodeError as exc:
        die(f"invalid JSON in {path}: {exc}")


def load_corpus(kind: str) -> dict:
    if kind == "check":
        return load_json(CORPUS_CHECK)
    if kind == "build":
        return load_json(CORPUS_BUILD)
    die(f"unknown corpus '{kind}' (expected 'check' | 'build')")


def load_mapping() -> dict:
    m = load_json(MAP)
    if m.get("schema") != "sico.m22.corpus-parity-map.v1":
        die(f"unexpected mapping schema '{m.get('schema')}' (expected sico.m22.corpus-parity-map.v1)")
    if int(m.get("version", 0)) != 1:
        die(f"unsupported mapping version {m.get('version')} (expected 1)")
    entries = m.get("mappings") or []
    if not entries:
        die("mapping artifact registers no equivalence classes")
    rust_to_guest: dict[str, set[str]] = {}
    pair_seen: set[tuple[str, str]] = set()
    for e in entries:
        rc = e.get("rust_code")
        gc = e.get("guest_code")
        if not rc or not gc:
            die("mapping entry has empty rust_code/guest_code")
        if e.get("grain") not in ("refined", "coarse"):
            die(f"mapping grain '{e.get('grain')}' is not refined|coarse")
        pair = (rc, gc)
        if pair in pair_seen:
            die(f"duplicate mapping pair {pair[0]}|{pair[1]}")
        pair_seen.add(pair)
        rust_to_guest.setdefault(rc, set()).add(gc)
    return {"entries": entries, "rust_to_guest": rust_to_guest, "m": m}


def sha256_file(path: pathlib.Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def prepare_guest(scratch: pathlib.Path) -> None:
    global COMPILER_COMPONENT
    component = scratch / "compiler.component.wasm"
    command = [
        str(CLI),
        "build",
        "--profile",
        "script-v0",
        "--output",
        str(component),
        str(GUEST),
    ]
    try:
        proc = subprocess.run(command, capture_output=True, timeout=300, check=False)
    except (OSError, subprocess.TimeoutExpired) as exc:
        die(f"guest compiler build failed: {exc}")
    if proc.returncode != 0 or not component.is_file():
        detail = (proc.stdout + proc.stderr).decode("utf-8", "replace")
        die(f"guest compiler build failed ({proc.returncode}): {detail[:400]}")
    sources = [
        {"path": name, "source_sha256": sha256_file(REPO / name)}
        for name in COMPILER_SOURCES
    ]
    EXECUTION_IDENTITY.update({
        "driver": "sico-runner",
        "fuel": GUEST_FUEL,
        "timeout_ms": int(RUNNER_TIMEOUT_SECONDS * 1000),
        "memory_bytes": 2560 * 1024 * 1024,
        "hostcall_fuel": 128 << 20,
        "guest_arguments": [],
        "compiler_component_sha256": sha256_file(component),
        "compiler_sources": sources,
    })
    COMPILER_COMPONENT = component


def run_guest(entry: dict) -> dict:
    """Run one precompiled guest snapshot under the registered W4 budget."""
    if COMPILER_COMPONENT is None:
        die("guest compiler snapshot was not prepared")
    src_path = REPO / entry["path"]
    if not src_path.is_file():
        return {"ok": False, "verdict": "MISSING-SOURCE", "code": None}
    try:
        source = src_path.read_text(encoding="utf-8")
    except (OSError, UnicodeDecodeError) as exc:
        return {"ok": False, "verdict": f"READ-FAILED:{exc}", "code": None}
    source = source.replace("\r\n", "\n")

    try:
        proc = subprocess.run(
            [str(RUNNER), "--fuel", str(GUEST_FUEL), str(COMPILER_COMPONENT)],
            input=source.encode("utf-8"),
            capture_output=True,
            timeout=RUNNER_TIMEOUT_SECONDS,
        )
    except subprocess.TimeoutExpired:
        return {"ok": False, "verdict": "FAILED:timeout", "code": None}
    except OSError as exc:
        return {"ok": False, "verdict": f"FAILED:os-error:{exc}", "code": None}

    raw = (proc.stdout + proc.stderr).decode("utf-8", "replace")
    flat = raw.replace("\r\n", " ").replace("\n", " ")
    marker = flat.find("ERR:")
    if marker >= 0:
        code = flat[marker:]
        end = code.find('"')
        if end > 0:
            code = code[:end]
        code = code.rstrip("\\\" ")
        return {"ok": True, "verdict": f"REFUSED:{code}", "code": code}
    if '"schema":"sico.ir.v0"' in flat:
        return {"ok": True, "verdict": "LOWERED", "code": None}
    return {"ok": True, "verdict": "FAILED:" + flat[:80], "code": None}


def classify(entry: dict, guest: dict, rust_to_guest: dict) -> tuple[str, str]:
    """Return (parity, diff_class) for one entry.

    build-stage SCRIPT_ABI entries are not guest-frontend-reachable
    (check = accepted / build = refused); they are excluded rather than run.
    """
    rust_ids = [str(d) for d in (entry.get("build_diagnostic_ids") or entry.get("diagnostic_ids") or [])]
    if any(d == "SCRIPT_ABI" for d in rust_ids):
        return "not-guest-reachable", "not-guest-reachable"

    if not guest["ok"]:
        return "zero", "missing-source" if guest["verdict"] == "MISSING-SOURCE" else "run-failed"

    if guest["code"] is None:
        if guest["verdict"] == "LOWERED":
            return "zero", "zero-lowered"
        if "FuelExhausted" in guest["verdict"] or 'resource-limit.fuel' in guest["verdict"]:
            return "zero", "zero-fuel"
        return "zero", "zero-failed-other"

    mapped = "unmapped"
    for rid in rust_ids:
        if rid in rust_to_guest and guest["code"] in rust_to_guest[rid]:
            mapped = guest["code"]
            break
    if mapped == "unmapped":
        return "structural", "structural-unmapped"
    return "exact", "exact"


def entry_expected(entry: dict, kind: str) -> dict:
    if kind == "build":
        ids = entry.get("build_diagnostic_ids") or []
        verdict = "REFUSED" if entry.get("rust_script_build") == "refused" else "accepted"
    else:
        ids = entry.get("diagnostic_ids") or []
        verdict = "REFUSED" if entry.get("rust_check") == "refused" else "accepted"
    return {
        "verdict": verdict,
        "diagnostic_ids": list(ids),
        "span": SPAN_STATUS,
    }


def is_sha256(value: object) -> bool:
    return (
        isinstance(value, str)
        and len(value) == 64
        and all(character in "0123456789abcdef" for character in value)
    )


def validate_report(payload: object, corpus: dict, mapping: dict, kind: str) -> str | None:
    expected_fields = {
        "schema",
        "corpus",
        "checked_count",
        "exact_count",
        "structural_count",
        "zero_count",
        "not_guest_reachable_count",
        "diff_class_counts",
        "composition_current",
        "composition_frozen",
        "composition_matches_frozen",
        "span_axis",
        "corpus_sha256",
        "execution",
        "mapped_by",
        "entries",
    }
    row_fields = {
        "path",
        "expected_verdict",
        "expected_diagnostic_ids",
        "expected_span",
        "actual_verdict",
        "mapped_id",
        "parity",
        "diff_class",
    }
    if not isinstance(payload, dict) or set(payload) != expected_fields:
        return "report schema mismatch"
    if payload["schema"] != REPORT_SCHEMA or payload["corpus"] != kind:
        return "report schema or corpus mismatch"
    if payload["span_axis"] != SPAN_STATUS:
        return "span axis changed"
    corpus_path = CORPUS_BUILD if kind == "build" else CORPUS_CHECK
    if payload["corpus_sha256"] != sha256_file(corpus_path):
        return "corpus digest mismatch"
    execution = payload["execution"]
    execution_fields = {
        "driver",
        "fuel",
        "timeout_ms",
        "memory_bytes",
        "hostcall_fuel",
        "guest_arguments",
        "compiler_component_sha256",
        "compiler_sources",
    }
    if not isinstance(execution, dict) or set(execution) != execution_fields:
        return "execution schema mismatch"
    expected_execution = {
        "driver": "sico-runner",
        "fuel": GUEST_FUEL,
        "timeout_ms": int(RUNNER_TIMEOUT_SECONDS * 1000),
        "memory_bytes": 2560 * 1024 * 1024,
        "hostcall_fuel": 128 << 20,
        "guest_arguments": [],
    }
    for field, expected in expected_execution.items():
        if execution[field] != expected:
            return f"execution {field} mismatch"
    if not is_sha256(execution["compiler_component_sha256"]):
        return "invalid compiler Component digest"
    sources = execution["compiler_sources"]
    if not isinstance(sources, list) or len(sources) != len(COMPILER_SOURCES):
        return "compiler source set mismatch"
    for name, source in zip(COMPILER_SOURCES, sources, strict=True):
        if not isinstance(source, dict) or set(source) != {"path", "source_sha256"}:
            return "compiler source schema mismatch"
        if source["path"] != name or source["source_sha256"] != sha256_file(REPO / name):
            return f"compiler source snapshot mismatch: {name}"
    if payload["mapped_by"] != {
        "schema": mapping["m"].get("schema"),
        "version": mapping["m"].get("version"),
    }:
        return "mapping identity changed"
    frozen = {
        "lexical": FROZEN_LEXICAL,
        "script_abi": FROZEN_SCRIPT_ABI,
        "misc": FROZEN_MISC,
        "total": FROZEN_TOTAL,
    }
    if payload["composition_frozen"] != frozen:
        return "frozen composition changed"
    refused = [
        entry
        for entry in corpus["entries"]
        if entry.get("rust_script_build" if kind == "build" else "rust_check") == "refused"
    ]
    expected_by_path = {entry["path"]: entry for entry in refused}
    rows = payload["entries"]
    if not isinstance(rows, list) or not all(isinstance(row, dict) for row in rows):
        return "entries must be objects"
    paths = [row.get("path") for row in rows]
    if any(not isinstance(path, str) for path in paths):
        return "entry path is not text"
    if len(paths) != len(set(paths)) or set(paths) != set(expected_by_path):
        return "entry coverage does not match the full refused corpus"
    counts = {"exact": 0, "structural": 0, "zero": 0, "not-guest-reachable": 0}
    diff_counts: dict[str, int] = {}
    for row in rows:
        if set(row) != row_fields:
            return f"{row.get('path')}: row schema mismatch"
        entry = expected_by_path[row["path"]]
        expected = entry_expected(entry, kind)
        if row["expected_verdict"] != expected["verdict"]:
            return f"{row['path']}: expected verdict mismatch"
        if row["expected_diagnostic_ids"] != "|".join(expected["diagnostic_ids"]):
            return f"{row['path']}: expected diagnostic ids mismatch"
        if row["expected_span"] != expected["span"]:
            return f"{row['path']}: expected span mismatch"
        actual = row["actual_verdict"]
        mapped_id = row["mapped_id"]
        if not isinstance(actual, str) or not isinstance(mapped_id, str):
            return f"{row['path']}: actual result must be text"
        if actual.startswith("REFUSED:") and mapped_id != actual.removeprefix("REFUSED:"):
            return f"{row['path']}: mapped id disagrees with refusal"
        if not actual.startswith("REFUSED:") and mapped_id:
            return f"{row['path']}: non-refusal carries a mapped id"
        guest = {
            "ok": not actual.startswith(("MISSING-SOURCE", "READ-FAILED:")),
            "verdict": actual,
            "code": mapped_id or None,
        }
        parity, diff = classify(entry, guest, mapping["rust_to_guest"])
        if row["parity"] != parity or row["diff_class"] != diff:
            return f"{row['path']}: parity classification mismatch"
        counts[parity] += 1
        diff_counts[diff] = diff_counts.get(diff, 0) + 1
    for field, value in (
        ("checked_count", len(rows)),
        ("exact_count", counts["exact"]),
        ("structural_count", counts["structural"]),
        ("zero_count", counts["zero"]),
        ("not_guest_reachable_count", counts["not-guest-reachable"]),
    ):
        if type(payload[field]) is not int or payload[field] != value:
            return f"{field} disagrees with entries"
    if payload["diff_class_counts"] != diff_counts:
        return "diff class counts disagree with entries"
    lexical = sum(
        1
        for entry in refused
        if "LEXICAL"
        in entry.get("build_diagnostic_ids" if kind == "build" else "diagnostic_ids", [])
    )
    abi = sum(
        1
        for entry in refused
        if "SCRIPT_ABI"
        in entry.get("build_diagnostic_ids" if kind == "build" else "diagnostic_ids", [])
    )
    current = {
        "lexical": lexical,
        "script_abi": abi,
        "misc": len(refused) - lexical - abi,
        "total": len(refused),
    }
    if payload["composition_current"] != current:
        return "current composition disagrees with corpus"
    matches_frozen = current == frozen
    if payload["composition_matches_frozen"] is not matches_frozen:
        return "composition comparison disagrees with corpus"
    return None


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--corpus", choices=["build", "check"], default="build",
                    help="which corpus to traverse (default: build = the W4 target set)")
    ap.add_argument("--limit", type=int, default=0,
                    help="run only the first N refused entries (0 = all)")
    ap.add_argument("--out", help="write per-entry CSV to this path (default: stdout)")
    ap.add_argument("--json-out", help="write the full report JSON to this path")
    ap.add_argument("--validate-report", help="validate a full JSON report without running the guest")
    ap.add_argument("--update", action="store_true",
                    help="freeze the measured expectations (fail-closed: requires --freeze-out)")
    ap.add_argument("--freeze-out", help="path for --update output; refuses selfhost/ and existing files")
    args = ap.parse_args()

    if args.validate_report:
        corpus = load_corpus(args.corpus)
        mapping = load_mapping()
        payload = load_json(pathlib.Path(args.validate_report))
        error = validate_report(payload, corpus, mapping, args.corpus)
        if error:
            die(error)
        print(
            f"W4_RECONCILE_VALID corpus={args.corpus} "
            f"checked={payload['checked_count']} exact={payload['exact_count']} "
            f"structural={payload['structural_count']} zero={payload['zero_count']} "
            f"not-guest-reachable={payload['not_guest_reachable_count']}"
        )
        return 0

    if args.update:
        if not args.freeze_out:
            die("--update requires --freeze-out <path>; refusing to guess a freeze location")
        fo = pathlib.Path(args.freeze_out).resolve()
        if fo.is_file():
            die(f"--update refuses to overwrite existing file: {fo}")
        if str(fo).replace("\\", "/").startswith(str(REPO / "selfhost").replace("\\", "/") + "/"):
            die("--update refuses to write under selfhost/ (frozen corpus space)")
        # --update is a deliberate freeze action; it is NOT executed by this
        # driver.  The caller must have reviewed the measured results first.
        print(f"--update would freeze expectations to {fo} (not executed in read-only mode)")

    corpus = load_corpus(args.corpus)
    mapping = load_mapping()
    rust_to_guest = mapping["rust_to_guest"]

    if args.corpus == "build":
        refusals = [e for e in corpus["entries"] if e.get("rust_script_build") == "refused"]
    else:
        refusals = [e for e in corpus["entries"] if e.get("rust_check") == "refused"]
    if args.limit > 0:
        refusals = refusals[: args.limit]

    scratch = tempfile.TemporaryDirectory(prefix="sico-m22-w4-")
    prepare_guest(pathlib.Path(scratch.name))

    counts = {"exact": 0, "structural": 0, "zero": 0, "not-guest-reachable": 0}
    diff_counts = {}
    rows = []
    for entry in refusals:
        expected = entry_expected(entry, args.corpus)
        if "SCRIPT_ABI" in expected["diagnostic_ids"]:
            guest = {"ok": True, "verdict": "NOT-RUN:SCRIPT_ABI", "code": None}
        else:
            guest = run_guest(entry)
        parity, diff = classify(entry, guest, rust_to_guest)
        counts[parity] = counts.get(parity, 0) + 1
        diff_counts[diff] = diff_counts.get(diff, 0) + 1
        rows.append({
            "path": entry["path"],
            "expected_verdict": expected["verdict"],
            "expected_diagnostic_ids": "|".join(expected["diagnostic_ids"]),
            "expected_span": SPAN_STATUS,
            "actual_verdict": guest["verdict"],
            "mapped_id": guest["code"] if guest["code"] else "",
            "parity": parity,
            "diff_class": diff,
        })

    # Per-line output.
    for r in rows:
        flag = {"exact": "EXACT  ", "structural": "STRUCT ", "zero": "ZERO   ",
                "not-guest-reachable": "N/A    "}[r["parity"]]
        print(f"{flag} {r['path'][:56]:<56} exp={r['expected_verdict']}:{r['expected_diagnostic_ids'][:18]:<18} "
              f"guest={r['actual_verdict'][:34]:<34} cls={r['diff_class']}")

    # Composition facts (frozen point vs current).
    lex = sum(1 for e in refusals if "LEXICAL" in (e.get("build_diagnostic_ids") or e.get("diagnostic_ids") or []))
    abi = sum(1 for e in refusals if "SCRIPT_ABI" in (e.get("build_diagnostic_ids") or e.get("diagnostic_ids") or []))
    misc = len(refusals) - lex - abi

    summary = {
        "schema": REPORT_SCHEMA,
        "corpus": args.corpus,
        "checked_count": len(rows),
        "exact_count": counts["exact"],
        "structural_count": counts["structural"],
        "zero_count": counts["zero"],
        "not_guest_reachable_count": counts["not-guest-reachable"],
        "diff_class_counts": diff_counts,
        "composition_current": {"lexical": lex, "script_abi": abi, "misc": misc, "total": len(refusals)},
        "composition_frozen": {"lexical": FROZEN_LEXICAL, "script_abi": FROZEN_SCRIPT_ABI,
                               "misc": FROZEN_MISC, "total": FROZEN_TOTAL},
        "composition_matches_frozen": (lex == FROZEN_LEXICAL and abi == FROZEN_SCRIPT_ABI
                                       and misc == FROZEN_MISC and len(refusals) == FROZEN_TOTAL),
        "span_axis": SPAN_STATUS,
        "corpus_sha256": sha256_file(CORPUS_BUILD if args.corpus == "build" else CORPUS_CHECK),
        "execution": EXECUTION_IDENTITY,
        "mapped_by": {"schema": mapping["m"].get("schema"), "version": mapping["m"].get("version")},
        "entries": rows,
    }
    invalid = validate_report(summary, corpus, mapping, args.corpus)
    if invalid:
        die(f"generated report failed validation: {invalid}")

    if args.json_out:
        p = pathlib.Path(args.json_out)
        p.parent.mkdir(parents=True, exist_ok=True)
        with open(p, "w", encoding="utf-8", newline="\n") as fh:
            json.dump(summary, fh, ensure_ascii=False, indent=1)
            fh.write("\n")
        print(f"\nwrote {p}")

    if args.out:
        p = pathlib.Path(args.out)
        p.parent.mkdir(parents=True, exist_ok=True)
        with open(p, "w", encoding="utf-8", newline="\n") as fh:
            writer = csv.DictWriter(fh, fieldnames=list(rows[0].keys()) if rows else
                                    ["path", "expected_verdict", "expected_diagnostic_ids", "expected_span",
                                     "actual_verdict", "mapped_id", "parity", "diff_class"])
            writer.writeheader()
            writer.writerows(rows)
        print(f"wrote {p}")

    print(f"\nW4_RECONCILE corpus={args.corpus} checked={len(rows)} "
          f"exact={counts['exact']} structural={counts['structural']} "
          f"zero={counts['zero']} not-guest-reachable={counts['not-guest-reachable']}")
    print(f"COMPOSITION current={len(refusals)} (lexical={lex} script_abi={abi} misc={misc}) "
          f"frozen={FROZEN_TOTAL} (lexical={FROZEN_LEXICAL} script_abi={FROZEN_SCRIPT_ABI} misc={FROZEN_MISC}) "
          f"matches_frozen={summary['composition_matches_frozen']}")
    print(f"SPAN_AXIS {SPAN_STATUS[:80]}...")

    return 0 if counts["zero"] == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
