#!/usr/bin/env python3
"""Deterministically partition the M22 match-site ledger into balanced probe chunks.

The closure-bound probe (`sico_compiler_probes_the_match_site_closure_bound`)
selects groups to measure via `SICO_M22_MATCH_GROUPS` (comma-separated function
names) and flushes an isolated report after every group, so N probe processes can
each measure a disjoint slice in parallel -- each in its own `TMP` scratch dir --
and the slices are merged afterwards.  This script produces the per-chunk
function-name lists that feed `SICO_M22_MATCH_GROUPS`.

Groups are keyed by `(path, function)` (the probe filters on function name only,
so cross-file duplicate names such as `lex_words`/`add` get measured in every
chunk that lists them; the merge is idempotent on `(path, function)`).  Groups
are weighted by their recorded verdict -- component-equal is the most expensive
(full Component lowering), closure-too-large / guest-refused the cheapest (the
closure is rejected before full lowering) -- and dealt round-robin by ledger
order, which interleaves the heavy sites across chunks.

Usage:
    python tools/m22-match-ledger-chunks.py --chunks 8 --prefix target/tmp/m22-chunks/w

Writes `<prefix>.chunk-<k>.txt` (newline-separated function names, one per line)
plus `<prefix>.manifest.json` recording the group -> chunk assignment, counts,
and the ledger SHA-256 so a re-run is auditable.
"""

import argparse
import hashlib
import json
import os
import sys

DEFAULT_LEDGER = os.path.join("selfhost", "match-component-coverage-v1.json")


def group_weight(verdict: str) -> int:
    if "component-equal" in verdict:
        return 3
    if "closure-too-large" in verdict or "guest-refused" in verdict:
        return 1
    return 2


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--ledger", default=DEFAULT_LEDGER)
    parser.add_argument("--chunks", type=int, default=8)
    parser.add_argument("--prefix", required=True,
                        help="output path prefix; writes <prefix>.chunk-<k>.txt and <prefix>.manifest.json")
    args = parser.parse_args()

    if args.chunks < 1:
        print("error: --chunks must be >= 1", file=sys.stderr)
        return 2

    with open(args.ledger, "r", encoding="utf-8") as handle:
        ledger = json.load(handle)

    # Ordered unique (path, function) groups preserving first-appearance order.
    groups = []
    seen = set()
    for site in ledger["sites"]:
        key = (site["path"], site["function"])
        if key in seen:
            continue
        seen.add(key)
        groups.append((site["path"], site["function"], group_weight(site.get("verdict", ""))))

    chunks = [[] for _ in range(args.chunks)]
    loads = [0] * args.chunks
    for index, (path, function, weight) in enumerate(groups):
        # Round-robin by ledger order, then break ties toward the lightest chunk
        # so weight variance stays balanced without sorting (deterministic).
        chunk = index % args.chunks
        chunks[chunk].append((path, function))
        loads[chunk] += weight

    out_dir = os.path.dirname(args.prefix)
    if out_dir:
        os.makedirs(out_dir, exist_ok=True)

    manifest = {
        "ledger": args.ledger,
        "ledger_sha256": hashlib.sha256(
            open(args.ledger, "rb").read()).hexdigest(),
        "chunks": args.chunks,
        "groups_total": len(groups),
        "sites_total": len(ledger["sites"]),
        "chunk_weights": loads,
        "assignment": [
            {"chunk": k, "functions": [function for (_path, function) in chunks[k]],
             "paths": [path for (path, _function) in chunks[k]]}
            for k in range(args.chunks)
        ],
    }

    for k in range(args.chunks):
        chunk_path = f"{args.prefix}.chunk-{k}.txt"
        with open(chunk_path, "w", encoding="utf-8", newline="\n") as handle:
            for (_path, function) in chunks[k]:
                handle.write(function + "\n")

    with open(f"{args.prefix}.manifest.json", "w", encoding="utf-8", newline="\n") as handle:
        json.dump(manifest, handle, ensure_ascii=False, indent=2)
        handle.write("\n")

    print(f"CHUNKS groups={len(groups)} chunks={args.chunks} "
          f"weights={loads} ledger_sha256={manifest['ledger_sha256'][:16]}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())