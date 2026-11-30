#!/usr/bin/env python3
"""M22 R0.4: the frozen `match` site ledger for the self-hosting source set.

STEP-0535 proved four **synthetic** `match` fixtures byte for byte at the
component layer and then wrote "42 / 519 sites (shape面)".  The owner audit
(AGENTS.md §10.1 / §10.4 R0.4) rejects that extrapolation: the 42 candidates
are real S sites, and each of them needs its own verdict against the Rust
oracle.

This script owns the ledger `selfhost/match-component-coverage-v1.json`:

* it re-derives the candidate sites from the **frozen** S (every `match`
  statement whose head is `U64.checked_add`, at any parameter count);
* it keeps the recorded verdict and digests of the sites that did not move;
* with `--update` it merges the actual outcomes measured by the firmware test
  `sico_compiler_reproduces_the_frozen_match_site_ledger` (which writes
  `sico-m22-match-coverage/actual.json` into the temporary directory).

The ledger is a **frozen expectation table**: the firmware test fails when a
site's verdict moves, exactly like the frontend frontier probe.

Usage:
    python tools/census-m22-match-sites.py            # rewrite, keeping verdicts
    python tools/census-m22-match-sites.py --update   # merge measured verdicts
    python tools/census-m22-match-sites.py --check    # verify only, no write
"""

from __future__ import annotations

import argparse
import json
import os
import pathlib
import re
import sys
import tempfile

REPO = pathlib.Path(__file__).resolve().parents[1]
SOURCE_DIRECTORY = REPO / "selfhost"
LEDGER = SOURCE_DIRECTORY / "match-component-coverage-v1.json"
ACTUAL = pathlib.Path(tempfile.gettempdir()) / "sico-m22-match-coverage" / "actual.json"

FN_START = re.compile(r"^function\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(")
MATCH = re.compile(r"^(\s*)match\s+(.*?):\s*$")
CASE = re.compile(r"^\s*case\s+([A-Za-z_][A-Za-z0-9_]*)\s*(\([^)]*\))?\s*:\s*$")

SCHEMA = "sico.m22.match-coverage.v1"

# The number of `U64.checked_add` match statements in the frozen S, at any
# parameter count.  STEP-0534 measured 354 of them behind the parameter-count
# gate and 42 below it; STEP-0536 removed the gate, so the candidate set is
# the whole 396.  STEP-0619 closed the W3-a frontend construct gap and added
# the `construct_expression_parts` / `construct_intrinsic_parts` /
# `construct_field_value_ir` routes to the frozen S, seven of whose `match`
# statements are `checked_add` heads; the candidate set is now the whole 403.
# STEP-0623 closed the W3-a variant-construct leading-`let` gap, adding a
# `construct_let_materializable` scan to `record_variant_function_ir` whose
# `checked_add` field-offset guard adds two more; the candidate set is 405.
# STEP-0627 closed the B1 no-`while` general-route gap, adding a `gw_*`
# fallback gate to `scalar_ir` whose `checked_add` end-offset guard adds one
# more; the candidate set is 406.  The 2026-11-20 guest enum-emission routes
# add six more `checked_add` guards, so the candidate set is 412.  The W3-b
# nested-return record-construct route (`gw_record_construct_rhs_packed`, the
# STEP-0642 `gw_rhs_packed` rename plus its `checked_add` count / wrap-end
# guards) adds four more, so the candidate set is 416.  The W3-b bare-parameter
# construct-field route (`construct_field_value_ir`, the `read_local` end-offset
# guard for a bare function parameter used as a record field value) adds one
# more, so the candidate set is 417.  The W3-b fixed-operand nested-close and
# fixed-compare close-offset guards add two more, so the candidate set is 419.
# The W3-b Result parameter-match helpers add eleven more checked_add guards;
# fixing the sibling-match boundary recovers two older sites merged into one.
# The W3-b numeric-list lowering routes add ten more checked_add guards.
# The STEP-0655 record-construct `is_cfg` threading adds the
# `construct_intrinsic_parts` / `construct_field_call_count` /
# `construct_field_call_ir` / `construct_lowering` checked_add guards (the
# record-construct host-call count / wrap-end offsets) plus the W3-b
# straight-environment nested-fixed / operand / call-arguments / expression /
# fixed-operands pack guards; the general-while terminator-block refactor moves
# one older site into `gw_terminator_blocks`, so the candidate set is 463.
# The W3-b checked-arithmetic operand and match-range helpers move four older
# guards into `gw_checked_add_match_ranges` and add two operand guards plus the
# range helper's own three guards, so the candidate set is now 464.
# The W3-b straight-environment/call-argument/construct lowering fixes add
# nine real checked_add guards, so the candidate set was 473.  The W3-b
# straight-machine equality/compare/condition/projection/subject/result-match/
# word-end/field-count/stream-close/construct-route widening and the machine
# self-host packed widening added further checked_add guards (six in
# `gw_infix_equality_packed`, five in `straight_intrinsic_call_packed`, four in
# `gw_condition_packed`, two each in `gw_checked_add_projection_operand_packed`
# and `result_match_expression_pack`, and one each in `word_end_offset`,
# `construct_field_call_count`, `gw_checked_add_subject_packed`,
# `gw_stream_close_condition_packed` and `general_while_function_ir`); the
# checked-arithmetic compare helper rename (`gw_u64_less_than_value_packed` ->
# `gw_u64_compare_value_packed`) rewrote the helper's match heads, replacing
# the two older sites with four compare guards there.  The candidate set
# was 498.
# The STEP-0674 binary IR v1 transcoder adds five checked_add guards in
# `codegen.sico` (`cg_b_uleb`, `cg_b_sleb`, `cg_b_u16` and two in
# `cg_b_const_bytes`).  Its JSON-string escaper deliberately increments through
# the existing `cg_next` helper rather than inlining a `match U64.checked_add`
# so it contributes no site of its own.  The candidate set is now 503.
EXPECTED_SITES = 503

# The files whose whole-file canonical IR differential is pinned by the
# firmware; a site whose closure is too large leans on that pin.
WHOLE_FILE_PINS = {
    "parser.sico": "sico_guest_arena_accommodates_full_parser_selfhost_input",
}


def enumerate_sites() -> list[dict[str, object]]:
    """Every `checked_add` match head, at any parameter count."""
    sites: list[dict[str, object]] = []
    for path in sorted(SOURCE_DIRECTORY.glob("*.sico")):
        text = path.read_text(encoding="utf-8")
        lines = text.split("\n")
        current_function = ""
        current_function_line = 0
        current_params = 0
        current_ordinal = 0
        index = 0
        while index < len(lines):
            line = lines[index]
            matched = FN_START.match(line)
            if matched:
                current_function = matched.group(1)
                current_function_line = index + 1
                current_ordinal = 0
                raw = line[line.index("(") + 1 : line.rindex(")")]
                current_params = len([part for part in raw.split(",") if part.strip()])
            matched = MATCH.match(line)
            if not matched:
                index += 1
                continue
            indent = len(matched.group(1))
            match_line = index + 1
            head = matched.group(2).strip()
            operator = "?"
            open_paren = head.find("(")
            if open_paren >= 0:
                prefix = head[:open_paren].strip()
                operator = prefix.split(".")[-1] if prefix else "?"
            labels: list[str] = []
            shapes: list[str] = []
            case_indent: int | None = None
            index += 1
            while index < len(lines):
                body_line = lines[index]
                body_indent = len(body_line) - len(body_line.lstrip())
                if body_line.strip() == "end match" and body_indent == indent:
                    break
                if body_line.strip() and body_indent <= indent:
                    break
                case = CASE.match(body_line)
                if case and (case_indent is None or body_indent == case_indent):
                    case_indent = body_indent
                    labels.append(case.group(1))
                    statements = 0
                    kinds: list[str] = []
                    index += 1
                    while index < len(lines):
                        inner_line = lines[index]
                        inner_indent = len(inner_line) - len(inner_line.lstrip())
                        if inner_line.strip() == "" or inner_indent <= indent:
                            break
                        if CASE.match(inner_line):
                            break
                        kinds.append(inner_line.strip().split(" ", 1)[0])
                        statements += 1
                        index += 1
                    shapes.append(f"{statements}:{'/'.join(kinds)}")
                    continue
                index += 1
            # The case bodies are consumed above, so a `match` nested inside a
            # case body is not counted twice -- the same top-level-only rule
            # the STEP-0534 census used (519 statements, 478 of them top level).
            if operator != "checked_add":
                continue
            sites.append(
                {
                    "path": path.name,
                    "line": match_line,
                    "function": current_function,
                    "function_line": current_function_line,
                    "parameter_count": current_params,
                    "head": head,
                    "labels": "+".join(labels),
                    "case_shape": " | ".join(shapes),
                    "ordinal": current_ordinal,
                }
            )
            current_ordinal += 1
    return sites


def site_key(site: dict[str, object]) -> str:
    """A site's identity, independent of the line it happens to sit on.

    The line number moves whenever the frozen S grows or shrinks; the site's
    identity does not.  The key is therefore the path, the enclosing function
    and the ordinal of the `checked_add` match inside that function.
    """
    return f"{site['path']}:{site['function']}:{site['ordinal']}"


def load_ledger() -> dict[str, dict[str, object]]:
    if not LEDGER.exists():
        return {}
    data = json.loads(LEDGER.read_text(encoding="utf-8"))
    out: dict[str, dict[str, object]] = {}
    counters: dict[str, int] = {}
    for site in data.get("sites", []):
        scope = f"{site['path']}:{site['function']}"
        ordinal = counters.get(scope, 0)
        counters[scope] = ordinal + 1
        out[f"{scope}:{ordinal}"] = site
    return out


def load_actuals() -> dict[tuple[str, str], dict[str, str]]:
    # STEP-0623: a surgical re-freeze probe writes its report under a distinct
    # name (SICO_M22_MATCH_ACTUAL) so it never clobbers the whole-ledger
    # actual.json the default recompute produces.  Merge semantics are per
    # group, so a partial report refreshes only the groups it measured.
    # The parallel driver supplies an absolute path; bare names retain the
    # firmware's default temporary report directory.
    name = os.environ.get("SICO_M22_MATCH_ACTUAL", "actual.json")
    configured = pathlib.Path(name)
    if configured.is_absolute() or configured.parent != pathlib.Path("."):
        report = configured
    else:
        report = ACTUAL.with_name(configured.name)
    if not report.exists():
        return {}
    data = json.loads(report.read_text(encoding="utf-8"))
    return {(entry["path"], entry["function"]): entry for entry in data}


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--update", action="store_true", help="merge measured verdicts")
    parser.add_argument("--check", action="store_true", help="verify only, never write")
    arguments = parser.parse_args()

    sites = enumerate_sites()
    if len(sites) != EXPECTED_SITES:
        print(f"CENSUS_MISMATCH expected={EXPECTED_SITES} actual={len(sites)}")
        return 1
    previous = load_ledger()
    actuals = load_actuals()

    # A site can move between functions when a refactor splits a helper out of
    # its enclosing function (e.g. the general-while terminator-block match
    # moving into `gw_terminator_blocks`).  Its identity (path + head) survives;
    # transfer the recorded verdict/digests when the head uniquely identifies a
    # site that no longer sits at its old key.
    removed = {
        rkey: record
        for rkey, record in previous.items()
        if rkey not in {site_key(site) for site in sites}
    }
    moved_by_head: dict[str, dict[str, object]] = {}
    for record in removed.values():
        moved_by_head.setdefault(record["head"], record)

    records = []
    for number, site in enumerate(sites, start=1):
        key = site_key(site)
        old = previous.get(key, {})
        if not old:
            # A new key may be a moved site: transfer by unique head.
            old = moved_by_head.get(site["head"], {})
        actual = actuals.get((str(site["path"]), str(site["function"])))
        verdict = str(old.get("verdict", "pending"))
        source_digest = str(old.get("source_sha256", ""))
        ir_digest = str(old.get("ir_sha256", ""))
        component_digest = str(old.get("component_sha256", ""))
        note = str(old.get("note", ""))
        if actual is not None and (arguments.update or verdict == "pending"):
            verdict = str(actual["verdict"])
            source_digest = str(actual["source_sha256"])
            ir_digest = str(actual["ir_sha256"])
            component_digest = str(actual["component_sha256"])
            if verdict.startswith("closure-too-large"):
                pin = WHOLE_FILE_PINS.get(str(site["path"]))
                if pin is None:
                    print(
                        f"CENSUS_MISMATCH {site['path']} has no whole-file IR pin for a "
                        "closure-too-large site"
                    )
                    return 1
                note = f"IR witness: the whole-file differential pin {pin}"
            elif not note:
                note = "measured by the frozen ledger firmware test"
        records.append(
            {
                "id": f"MS-{number:03d}",
                "path": site["path"],
                "line": site["line"],
                "function": site["function"],
                "function_line": site["function_line"],
                "parameter_count": site["parameter_count"],
                "head": site["head"],
                "labels": site["labels"],
                "case_shape": site["case_shape"],
                "verdict": verdict,
                "source_sha256": source_digest,
                "ir_sha256": ir_digest,
                "component_sha256": component_digest,
                "note": note,
            }
        )

    ledger = {
        "schema": SCHEMA,
        "generated_by": "tools/census-m22-match-sites.py",
        "source_set": "selfhost/*.sico (frozen S)",
        "rule": (
            "a `match` statement whose head is U64.checked_add, at any parameter "
            "count -- the 503 candidate sites of the frozen S (the 396 of "
            "STEP-0536 plus the 7 added by the STEP-0619 construct routes, "
            "the 2 added by the STEP-0623 variant-construct leading-let scan, "
            "the 1 added by the STEP-0627 no-while general-route gate, "
            "6 added by the 2026-11-20 guest enum-emission routes, the 4 "
            "added by the W3-b nested-return record-construct route "
            "gw_record_construct_rhs_packed, the 1 added by the STEP-0644 "
            "bare-parameter construct-field value arm, the 2 added by the "
            "W3-b fixed-operand nested-close and fixed-compare close-offset guards, "
            "the 11 added by the W3-b Result parameter-match helpers, 2 "
            "older sibling sites recovered by correcting the census boundary, "
            "and the 21 added by the STEP-0655 record-construct `is_cfg` "
            "threading / straight-environment pack guards, with the "
            "general-while terminator-block refactor moving one older site "
            "into `gw_terminator_blocks`, the W3-b checked-arithmetic "
            "operand/range helper extraction adding a net one site, and the "
            "W3-b straight-machine equality/compare/condition/projection/"
            "subject/result-match/word-end/field-count/stream-close widening "
            "adding the sites whose enclosing functions are "
            "`gw_infix_equality_packed` (6), `straight_intrinsic_call_packed` "
            "(5), `gw_condition_packed` (4), "
            "`gw_checked_add_projection_operand_packed` (2) and "
            "`result_match_expression_pack` (2), with one each in "
            "`word_end_offset`, `construct_field_call_count`, "
            "`gw_checked_add_subject_packed`, `gw_stream_close_condition_packed` "
            "and `general_while_function_ir` -- while the checked-arithmetic "
            "compare helper rename (`gw_u64_less_than_value_packed` -> "
            "`gw_u64_compare_value_packed`) rewrote the helper's match heads, "
            "replacing the two older sites with four compare guards there, and "
            "the STEP-0674 binary IR v1 transcoder adds five guards in "
            "`codegen.sico` (`cg_b_uleb`, `cg_b_sleb`, `cg_b_u16` and two in "
            "`cg_b_const_bytes`))"
        ),
        "sites": records,
    }
    text = json.dumps(ledger, indent=2, ensure_ascii=False, sort_keys=False) + "\n"

    if arguments.check:
        if not LEDGER.exists():
            print("LEDGER_MISSING")
            return 1
        current = LEDGER.read_text(encoding="utf-8")
        if current != text:
            print("LEDGER_STALE")
            return 1
        print(f"LEDGER_CURRENT sites={len(records)}")
        return 0

    LEDGER.write_text(text, encoding="utf-8", newline="\n")
    pending = sum(1 for record in records if record["verdict"] == "pending")
    print(f"LEDGER_WRITTEN sites={len(records)} pending={pending}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
