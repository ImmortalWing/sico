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
* it keeps the recorded verdict and digests of the sites that did not move,
  matching a recorded site to its successor by `head` so that a site whose
  ordinal shifts -- or whose enclosing function changes -- keeps its own
  measurement instead of inheriting a neighbour's;
* a site with no recorded `head` anywhere is new, and enters the ledger as
  `pending` with no digest and no epoch.  `--check` accepts a pending record
  only while it carries no measurement, so a verdict can never appear without
  the firmware test.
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
import hashlib
import json
import os
import pathlib
import re
import sys
import tempfile
from functools import lru_cache

REPO = pathlib.Path(__file__).resolve().parents[1]
SOURCE_DIRECTORY = REPO / "selfhost"
LEDGER = SOURCE_DIRECTORY / "match-component-coverage-v1.json"
ACTUAL = pathlib.Path(tempfile.gettempdir()) / "sico-m22-match-coverage" / "actual.json"

FN_START = re.compile(r"^function\s+([A-Za-z_][A-Za-z0-9_]*)\s*\(")
MATCH = re.compile(r"^(\s*)match\s+(.*?):\s*$")
CASE = re.compile(r"^\s*case\s+([A-Za-z_][A-Za-z0-9_]*)\s*(\([^)]*\))?\s*:\s*$")

SCHEMA = "sico.m22.match-coverage.v1"

# STEP-0690: the closure digest is a pure function of the frozen S text and
# two harness constants.  Mirroring the four Rust helpers below makes
# `--check` a real freshness check without running the guest compiler or the
# Rust oracle.  All constants and the epoch are read from the firmware test
# source, so this script cannot silently drift from the harness it guards.
HARNESS_TEST = REPO / "runner" / "sico-runner" / "tests" / "selfhost_compiler.rs"


@lru_cache(maxsize=None)
def harness_text() -> str:
    return HARNESS_TEST.read_text(encoding="utf-8")


@lru_cache(maxsize=None)
def rust_string(name: str) -> str:
    text = harness_text()
    matched = re.search(r'const ' + re.escape(name) + r': &str = "(.*?)";', text, re.S)
    if matched is None:
        raise SystemExit(f"HARNESS_MISSING_CONST {name}")
    # Rust and JSON agree on these `\n` escapes; json.loads keeps this honest.
    return json.loads('"' + matched.group(1) + '"')


@lru_cache(maxsize=None)
def rust_usize(name: str) -> int:
    matched = re.search(r'const ' + re.escape(name) + r': usize = ([\d_]+);', harness_text())
    if matched is None:
        raise SystemExit(f"HARNESS_MISSING_CONST {name}")
    return int(matched.group(1).replace("_", ""))


@lru_cache(maxsize=None)
def measurement_epoch() -> str:
    matched = re.search(r'const MATCH_MEASUREMENT_EPOCH: &str = "([^"]+)";', harness_text())
    if matched is None:
        raise SystemExit("HARNESS_MISSING_CONST MATCH_MEASUREMENT_EPOCH")
    return matched.group(1)


def ascii_alphanumeric(byte: int) -> bool:
    return 48 <= byte <= 57 or 65 <= byte <= 90 or 97 <= byte <= 122


def sico_functions(text: str) -> list[tuple[str, str]]:
    """Mirror `match_sico_functions`: (name, whole function text) in file order."""
    lines = text.split("\n")
    out: list[tuple[str, str]] = []
    index = 0
    while index < len(lines):
        stripped = lines[index].lstrip()
        if not stripped.startswith("function "):
            index += 1
            continue
        name = ""
        for character in stripped[len("function "):]:
            if character.isascii() and (character.isalnum() or character == "_"):
                name += character
            else:
                break
        end = index
        while end < len(lines) and lines[end].strip() != "end function":
            end += 1
        if end < len(lines) and name:
            out.append((name, "\n".join(lines[index : end + 1])))
            index = end + 1
            continue
        index += 1
    return out


def sico_callees(text: str, known: list[str]) -> list[str]:
    """Mirror `match_sico_callees`: bare `name(` calls to known same-file names."""
    data = text.encode("utf-8")
    found: list[str] = []
    known_set = set(known)
    for index, byte in enumerate(data):
        if byte != 0x28:  # '('
            continue
        start = index
        while start > 0 and (ascii_alphanumeric(data[start - 1]) or data[start - 1] == 0x5F):
            start -= 1
        if start == index or start == 0:
            continue
        before = data[start - 1]
        if before == 0x2E or ascii_alphanumeric(before) or before == 0x5F:
            continue
        name = data[start:index].decode("ascii", errors="ignore")
        if name in known_set and name not in found:
            found.append(name)
    return found


def sico_closure(text: str, root: str, function_limit: int, byte_limit: int) -> tuple[str, str]:
    """Mirror `match_sico_closure`: returns (closure_text, bound_reason)."""
    functions = sico_functions(text)
    names = [name for name, _ in functions]
    selected: set[int] = set()
    stack = [root]
    count = 0
    size = 0
    while stack:
        name = stack.pop()
        if name not in names:
            continue
        position = names.index(name)
        if position in selected:
            continue
        selected.add(position)
        count += 1
        size += len(functions[position][1].encode("utf-8"))
        if count > function_limit or size > byte_limit:
            return "", f"closure-too-large:{count}fn/{size}B"
        for callee in sico_callees(functions[position][1], names):
            stack.append(callee)
    closure = "".join(functions[i][1] + "\n" for i in range(len(functions)) if i in selected)
    return closure, ""


def expected_evidence(path: str, function: str) -> tuple[str, str]:
    """Return (source_sha256, verdict_reason); exactly one is non-empty."""
    text = (SOURCE_DIRECTORY / path).read_text(encoding="utf-8")
    closure, reason = sico_closure(
        text,
        function,
        rust_usize("MATCH_CLOSURE_FUNCTION_LIMIT"),
        rust_usize("MATCH_CLOSURE_BYTE_LIMIT"),
    )
    if reason:
        return "", reason
    source = f"{rust_string('HOST_CALL_SHAPE_PRELUDE')}{closure}\n{rust_string('HOST_CALL_SHAPE_RUN')}"
    return hashlib.sha256(source.encode("utf-8")).hexdigest(), ""


def validate_actual(entry: dict[str, str], expected: tuple[str, str] | None) -> str:
    """Reject a measurement report taken against a different closure source."""
    if expected is None:
        return "the report names a group absent from the ledger"
    digest, reason = expected
    if reason:
        if not str(entry.get("verdict", "")).startswith(reason):
            return f"expected bound reason {reason}, got {entry.get('verdict', '')}"
        if entry.get("source_sha256") or entry.get("ir_sha256") or entry.get("component_sha256"):
            return "a closure-too-large measurement must carry no compared digests"
        return ""
    if str(entry.get("source_sha256", "")) != digest:
        return f"source digest {entry.get('source_sha256', '')[:12]} != current {digest[:12]}"
    return ""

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
# so it contributes no site of its own.  The candidate set is now 511.
# The STEP-0710 `sico.*` result-subject route adds `gw_char_at_subject_packed`
# to `parser.sico`, whose four checked_add guards (the two operand end
# offsets, the close-offset end and the `base + count` value slot) raise the
# candidate set to 546.
# The STEP-0740 (M39, T2-g3) bare-int/bool single-token user-call operand
# routes add three more checked_add guards: two in `stc_call_operand_packed`
# (the bare-integer and bare-boolean call-operand end offsets, Arm A) and one
# in `straight_environment_operand_pack` (the bare-integer operand end offset,
# Arm B).  The candidate set is now 549.
EXPECTED_SITES = 549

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


def _keyed_ledger(data: dict[str, object]) -> dict[str, dict[str, object]]:
    """Key the ledger's records the way `site_key` names a site.

    The ledger records do not carry an ordinal, so the key is derived from the
    per-scope position in file order -- the same position `enumerate_sites`
    assigns.  This is the identity `--check` and the rewrite use, so a record
    keeps its own verdict only while it sits at the ordinal that matches.
    """
    out: dict[str, dict[str, object]] = {}
    counters: dict[str, int] = {}
    for site in data.get("sites", []):
        scope = f"{site['path']}:{site['function']}"
        ordinal = counters.get(scope, 0)
        counters[scope] = ordinal + 1
        out[f"{scope}:{ordinal}"] = site
    return out


def load_ledger() -> dict[str, dict[str, object]]:
    if not LEDGER.exists():
        return {}
    return _keyed_ledger(json.loads(LEDGER.read_text(encoding="utf-8")))


def load_committed_ledger() -> tuple[dict[str, dict[str, object]], str | None]:
    """The ledger as committed at HEAD, the reference for "was measured".

    Returns ``(records, None)`` when the committed ledger is read.  On failure
    returns ``({}, reason)`` with a short reason naming the failure mode (git
    missing / not committed / timeout / unreadable), so the rewrite can refuse
    loudly instead of silently degrading (see ``main()``).  A committed ledger
    that parses but carries no sites is *legitimately empty*, not unavailable.
    """
    import subprocess

    rel = LEDGER.relative_to(REPO)
    try:
        out = subprocess.run(
            ["git", "show", f"HEAD:{rel.as_posix()}"],
            cwd=REPO,
            capture_output=True,
            text=True,
            timeout=10,
            check=True,
        ).stdout
    except subprocess.TimeoutExpired:
        return {}, f"git show HEAD:{rel.as_posix()} timed out after 10s"
    except FileNotFoundError:
        return {}, "git is not on PATH"
    except subprocess.CalledProcessError as exc:
        detail = (exc.stderr or "").strip().splitlines()
        detail = detail[-1] if detail else "non-zero exit"
        return {}, f"git show HEAD:{rel.as_posix()} failed: {detail}"
    except OSError as exc:
        return {}, f"cannot run git: {exc}"
    try:
        return _keyed_ledger(json.loads(out)), None
    except ValueError:
        return {}, f"committed ledger is not valid JSON"


def record_measured(record: dict[str, object]) -> bool:
    """True when a ledger record carries a measurement (a real verdict or any
    compared digest/epoch).  A pending record with empty fields is the honest
    "never measured" state and is not measured.
    """
    return (
        str(record.get("verdict", "")) not in ("", "pending")
        or any(
            record.get(f)
            for f in ("source_sha256", "ir_sha256", "component_sha256", "measurement_epoch")
        )
    )


def displaced_by_head(
    sites: list[dict[str, object]], ledger: dict[str, dict[str, object]]
) -> tuple[set[str], dict[str, dict[str, object]]]:
    """Split a ledger into claimed keys and displaced-by-head records.

    A key is claimed only when the record sitting at it has the same `head` as
    the site now there: an ordinal shift or a helper split moves the site, but
    the head survives.  Every other record is displaced and is re-homed by
    head, the first record carrying a given head winning.  A site whose head is
    nowhere is genuinely new.
    """
    claimed = {
        site_key(site)
        for site in sites
        if str(ledger.get(site_key(site), {}).get("head", "")) == str(site["head"])
    }
    moved_by_head: dict[str, dict[str, object]] = {}
    for rkey, record in ledger.items():
        if rkey in claimed:
            continue
        moved_by_head.setdefault(record["head"], record)
    return claimed, moved_by_head


def baseline_record(
    site: dict[str, object],
    baseline: dict[str, dict[str, object]],
    baseline_moved: dict[str, dict[str, object]],
) -> dict[str, object]:
    """The committed record for a site, mirroring the rewrite's key/head logic.

    The record at the site's own key is claimed only while its head matches;
    a displaced record is re-homed from ``baseline_moved``, which holds only
    *unclaimed* keys.  An honest new site whose head duplicates a still-claimed
    measured record therefore matches nothing and is treated as new, exactly as
    the derivation does.  A site whose head is nowhere returns ``{}``.
    """
    record = baseline.get(site_key(site), {})
    if str(record.get("head", "")) != str(site["head"]):
        record = baseline_moved.get(str(site["head"]), {})
    return record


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
    parser.add_argument(
        "--baseline-optional",
        action="store_true",
        help=(
            "proceed when the committed baseline is unavailable, with the "
            "downgrade guard reduced to the on-disk evidence alone"
        ),
    )
    arguments = parser.parse_args()

    sites = enumerate_sites()
    if len(sites) != EXPECTED_SITES:
        print(f"CENSUS_MISMATCH expected={EXPECTED_SITES} actual={len(sites)}")
        return 1
    previous = load_ledger()
    # `--check` keeps its pending acceptance as-is (it names `pending-carries-
    # measurement`); only the rewrite needs the committed baseline, so it is
    # loaded only then and `--check` stays a pure, git-free offline check.
    if arguments.check:
        committed: dict[str, dict[str, object]] = {}
        baseline_reason: str | None = None
    else:
        committed, baseline_reason = load_committed_ledger()
        # The committed baseline is the "was measured" reference for the
        # downgrade guard.  When it is empty but the on-disk ledger holds
        # records, the guard would be reduced to on-disk evidence -- the silent
        # fail-open the guard exists to prevent.  Refuse loudly by default
        # (AGENTS.md forbids hidden fallbacks) and require an explicit
        # --baseline-optional to proceed.  A genuine first-ever re-freeze has
        # no on-disk record either, so it neither cries wolf nor is refused.
        if not committed and previous:
            if baseline_reason is None:
                baseline_reason = "the committed ledger carries no records"
            print(
                f"CENSUS_BASELINE_UNAVAILABLE {baseline_reason}; "
                "downgrade guard reduced to on-disk evidence",
                file=sys.stderr,
            )
            if not arguments.baseline_optional:
                print(
                    "refusing to proceed: pass --baseline-optional to run with "
                    "the reduced guard",
                    file=sys.stderr,
                )
                return 1
    actuals = load_actuals()

    # STEP-0690: a report is only admissible when its measured closure digest
    # still matches the current frozen S.  This makes a stale `actual.json`
    # from an interrupted/older run harmless and removes the need to trust
    # file timestamps or report names.
    epoch = measurement_epoch()
    expected: dict[tuple[str, str], tuple[str, str]] = {}
    for path, function in sorted({(str(site["path"]), str(site["function"])) for site in sites} | set(actuals)):
        expected[(path, function)] = expected_evidence(path, function)
    if arguments.update:
        for (path, function), entry in actuals.items():
            problem = validate_actual(entry, expected.get((path, function)))
            if problem:
                print(f"ACTUAL_STALE {path}:{function} {problem}")
                return 1

    # A site's recorded verdict transfers only when the site can be identified.  The
    # key is (path, function, ordinal), but an ordinal shifts whenever a new
    # guard is inserted ahead of an existing one in the same function, so a key
    # can name a *different* site after the source grows -- or a site can move
    # between functions when a refactor splits a helper out of its enclosing
    # function (e.g. the general-while terminator-block match moving into
    # `gw_terminator_blocks`).  Either way the head survives the move.
    #
    # A key is therefore claimed only when the record sitting at that key has the
    # same `head` as the site now there.  Every other recorded site is
    # displaced and is re-homed by head.  A site whose head is recorded nowhere
    # is genuinely new and enters the ledger as `pending`.
    claimed, moved_by_head = displaced_by_head(sites, previous)
    _, baseline_moved = displaced_by_head(sites, committed)

    records = []
    adopted_legacy = 0
    for number, site in enumerate(sites, start=1):
        key = site_key(site)
        old = previous.get(key, {})
        if str(old.get("head", "")) != str(site["head"]):
            # The key now names a different site; never inherit its measurement.
            old = {}
        if not old:
            old = moved_by_head.get(site["head"], {})
        actual = actuals.get((str(site["path"]), str(site["function"]))) if arguments.update else None
        verdict = str(old.get("verdict", "pending"))
        source_digest = str(old.get("source_sha256", ""))
        ir_digest = str(old.get("ir_sha256", ""))
        component_digest = str(old.get("component_sha256", ""))
        note = str(old.get("note", ""))
        measured_epoch = str(old.get("measurement_epoch", ""))
        if actual is not None:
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
            measured_epoch = epoch
        elif not measured_epoch:
            # Legacy records predate the epoch field. Their closure digest
            # proves the evidence was measured on the current source; adopt
            # them only when that digest/reason is actually current. A real
            # epoch bump leaves a non-empty old epoch and is never adopted.
            digest, reason = expected[(str(site["path"]), str(site["function"]))]
            current = (
                (bool(reason) and str(verdict).startswith(reason))
                or (bool(digest) and source_digest == digest)
            )
            if current:
                measured_epoch = epoch
                adopted_legacy += 1
        if verdict == "pending":
            # Pending means "never measured".  A pending record must carry no
            # digest and no epoch, so the regeneration is idempotent even when
            # an older record was corrupted into carrying one; --check then
            # names that corruption via `pending-carries-measurement`.
            #
            # The *rewrite* goes further and closes the downgrade hole: a site
            # that previously carried a measurement must never be reset to
            # pending, because that would drop real evidence while the offline
            # gate stayed green.  Two corruption classes are refused with a
            # typed error naming the site and the old verdict:
            #   * the on-disk record still carries evidence (a measured verdict
            #     or any compared digest/epoch), or
            #   * the committed baseline (matched only at unclaimed keys, so a
            #     duplicate-head new site is not falsely matched) shows it was
            #     measured and the on-disk record was fully zeroed (pending +
            #     empty fields), which a pure re-derivation cannot otherwise
            #     distinguish from a new site.
            # `--check` keeps its pending acceptance as-is so it can still
            # report the exact corruption; only the rewrite refuses it.  When
            # the committed baseline itself is unavailable the rewrite already
            # refused loudly above (unless --baseline-optional).
            was_measured = record_measured(old)
            baseline = baseline_record(site, committed, baseline_moved)
            was_measured_baseline = record_measured(baseline)
            if not arguments.check and (was_measured or was_measured_baseline):
                carried = [
                    field
                    for field in (
                        "source_sha256",
                        "ir_sha256",
                        "component_sha256",
                        "measurement_epoch",
                    )
                    if old.get(field)
                ]
                if carried:
                    detail = f"pending carrying {', '.join(carried)}"
                elif was_measured_baseline:
                    detail = str(baseline.get("verdict", "")) or "measured"
                else:
                    detail = str(old.get("verdict", "")) or "measured"
                print(
                    f"CENSUS_DOWNGRADE {site['path']}:{site['function']} was "
                    f"{detail}, refusing pending reset"
                )
                return 1
            source_digest = ir_digest = component_digest = ""
            note = ""
            measured_epoch = ""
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
                "measurement_epoch": measured_epoch,
            }
        )

    ledger = {
        "schema": SCHEMA,
        "measurement_epoch": epoch,
        "generated_by": "tools/census-m22-match-sites.py",
        "source_set": "selfhost/*.sico (frozen S)",
        "rule": (
            "a `match` statement whose head is U64.checked_add, at any parameter "
            "count -- the 549 candidate sites of the frozen S (the 396 of "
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
            "`cg_b_const_bytes`)), and the STEP-0710 `sico.*` result-subject "
            "route adds four guards in `parser.sico` "
            "(`gw_char_at_subject_packed`: the two operand end offsets, the "
            "close-offset end and the `base + count` value slot), and the "
            "STEP-0740 (M39, T2-g3) bare-int/bool single-token user-call "
            "operand routes add three guards in `parser.sico` -- two in "
            "`stc_call_operand_packed` (the bare-integer and bare-boolean "
            "call-operand end offsets, Arm A) and one in "
            "`straight_environment_operand_pack` (the bare-integer operand "
            "end offset, Arm B))"
        ),
        "sites": records,
    }
    text = json.dumps(ledger, indent=2, ensure_ascii=False, sort_keys=False) + "\n"

    if arguments.check:
        if not LEDGER.exists():
            print("LEDGER_MISSING")
            return 1
        current_text = LEDGER.read_text(encoding="utf-8")
        current = json.loads(current_text)
        counters: dict[str, int] = {}
        new_by_key: dict[str, dict[str, object]] = {}
        for record in records:
            scope = f"{record['path']}:{record['function']}"
            ordinal = counters.get(scope, 0)
            counters[scope] = ordinal + 1
            new_by_key[f"{scope}:{ordinal}"] = record
        reasons: list[str] = []
        for key, old in previous.items():
            new = new_by_key.get(key)
            if new is None:
                reasons.append(f"{key}: removed from the frozen S")
                continue
            for field in (
                "line", "function_line", "function", "head", "labels",
                "case_shape", "parameter_count", "verdict", "source_sha256",
                "ir_sha256", "component_sha256", "note", "measurement_epoch",
            ):
                if str(old.get(field, "")) != str(new.get(field, "")):
                    reasons.append(f"{key}:{field}")
            digest, reason = expected[(str(old["path"]), str(old["function"]))]
            if str(old.get("verdict", "")) == "pending":
                # A pending site is a real candidate that has not been measured.
                # It is honest only while it carries no measurement at all: any
                # digest or epoch in it means a verdict was claimed without the
                # firmware test, which is exactly the drift this guard stops.
                if any(old.get(field) for field in (
                    "source_sha256", "ir_sha256", "component_sha256",
                    "measurement_epoch",
                )):
                    reasons.append(f"{key}:pending-carries-measurement")
            else:
                if reason and not str(old.get("verdict", "")).startswith(reason):
                    reasons.append(f"{key}:bound-reason {reason}")
                if digest and str(old.get("source_sha256", "")) != digest:
                    reasons.append(f"{key}:closure-digest {digest[:12]}")
                if str(old.get("measurement_epoch", "")) != epoch:
                    reasons.append(f"{key}:measurement-epoch {old.get('measurement_epoch', '')!r}")
        if current_text != text or reasons:
            print(f"LEDGER_STALE sites={len(records)} reasons={len(reasons)}")
            for reason in reasons[:12]:
                print(f"  {reason}")
            if not reasons:
                print("  root metadata or record order differs")
            return 1
        print(f"LEDGER_CURRENT sites={len(records)} groups={len(expected)} epoch={epoch}")
        return 0

    LEDGER.write_text(text, encoding="utf-8", newline="\n")
    pending = sum(1 for record in records if record["verdict"] == "pending")
    print(
        f"LEDGER_WRITTEN sites={len(records)} pending={pending} "
        f"measured={len(actuals)} adopted_legacy={adopted_legacy}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
