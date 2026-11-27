#!/usr/bin/env python3
"""Freeze or verify the versioned M22 Script build corpus without touching v0."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import pathlib
import re
import subprocess
import sys
import tempfile

REPO = pathlib.Path(__file__).resolve().parents[1]
PREVIOUS = REPO / "selfhost" / "script-build-corpus-v0.json"
SOURCE_CORPUS = REPO / "selfhost" / "corpus-v0.json"
DEFAULT_OUTPUT = REPO / "selfhost" / "script-build-corpus-v1.json"
VALIDATOR_MANIFEST = REPO / "tools" / "m22-wasm-validate" / "Cargo.toml"
SCHEMA = "sico.m22.script-build-corpus.v1"


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def run(command: list[str], *, cwd: pathlib.Path = REPO) -> subprocess.CompletedProcess[str]:
    return subprocess.run(command, cwd=cwd, text=True, capture_output=True)


def diagnostic_ids(text: str, exit_code: int) -> list[str]:
    identifiers = sorted(set(re.findall(r"\bE\d{4}\b", text)))
    if exit_code != 0 and not identifiers:
        lowered = text.lower()
        if "lexical error" in lowered:
            return ["LEXICAL"]
        if "script profile requires" in lowered:
            return ["SCRIPT_ABI"]
        if "syntax error" in lowered:
            return ["SYNTAX"]
        return ["UNCLASSIFIED"]
    return identifiers


def compiler_identity(compiler: pathlib.Path) -> dict[str, str]:
    version = run([str(compiler), "--version"])
    if version.returncode != 0:
        raise SystemExit(f"compiler --version failed: {version.stdout}{version.stderr}")
    rustc = run(["rustc", "--version"])
    if rustc.returncode != 0:
        raise SystemExit(f"rustc --version failed: {rustc.stdout}{rustc.stderr}")
    verbose = run(["rustc", "-vV"])
    if verbose.returncode != 0:
        raise SystemExit(f"rustc -vV failed: {verbose.stdout}{verbose.stderr}")
    host = next(
        (line.split(":", 1)[1].strip() for line in verbose.stdout.splitlines() if line.startswith("host: ")),
        "unknown",
    )
    toolchain = (REPO / "rust-toolchain.toml").read_text(encoding="utf-8")
    channel = re.search(r'channel\s*=\s*"([^"]+)"', toolchain)
    return {
        "version": version.stdout.strip(),
        "sha256": sha256(compiler.read_bytes()),
        "rustc": rustc.stdout.strip(),
        "host": host,
        "toolchain_channel": channel.group(1) if channel else "unknown",
    }


def generate(compiler: pathlib.Path) -> dict:
    previous_bytes = PREVIOUS.read_bytes()
    previous = json.loads(previous_bytes)
    if previous.get("schema") != "sico.m22.script-build-corpus.v0":
        raise SystemExit("unexpected previous corpus schema")
    source_corpus_sha = sha256(SOURCE_CORPUS.read_bytes())
    if previous.get("source_manifest_sha256") != source_corpus_sha:
        raise SystemExit("v0 source corpus digest does not match corpus-v0.json")

    entries: list[dict] = []
    validator_paths: list[pathlib.Path] = []
    with tempfile.TemporaryDirectory(prefix="sico-m22-corpus-v1-") as temporary:
        artifact_root = pathlib.Path(temporary)
        for index, frozen in enumerate(previous["entries"]):
            relative = frozen["path"]
            source = REPO / relative
            source_bytes = source.read_bytes().replace(b"\r\n", b"\n")
            source_sha = sha256(source_bytes)
            if source_sha != frozen["source_sha256"]:
                raise SystemExit(f"source drift: {relative}: {source_sha}")

            output = artifact_root / f"{index:04d}.component.wasm"
            completed = run(
                [
                    str(compiler),
                    "build",
                    "--profile",
                    "script-v0",
                    "--output",
                    str(output),
                    relative,
                ]
            )
            diagnostic_text = f"{completed.stdout}\n--stderr--\n{completed.stderr}".replace(
                str(output), "<artifact>"
            )
            diagnostic_sha = sha256(diagnostic_text.encode("utf-8"))
            identifiers = diagnostic_ids(diagnostic_text, completed.returncode)
            accepted = completed.returncode == 0
            component_sha = None
            component_bytes = None
            reproducible = False
            if accepted:
                if not output.exists():
                    raise SystemExit(f"successful build left no artifact: {relative}")
                component = output.read_bytes()
                component_sha = sha256(component)
                component_bytes = len(component)
                repeat = artifact_root / f"{index:04d}.repeat.component.wasm"
                repeated = run(
                    [
                        str(compiler),
                        "build",
                        "--profile",
                        "script-v0",
                        "--output",
                        str(repeat),
                        relative,
                    ]
                )
                if repeated.returncode != 0 or not repeat.exists():
                    raise SystemExit(f"repeat build failed: {relative}: {repeated.stdout}{repeated.stderr}")
                reproducible = repeat.read_bytes() == component
                if not reproducible:
                    raise SystemExit(f"non-reproducible component: {relative}")
                validator_paths.append(output)
            elif output.exists():
                raise SystemExit(f"refused build left an artifact: {relative}")

            entries.append(
                {
                    "path": relative,
                    "source_sha256": source_sha,
                    "rust_script_build": "accepted" if accepted else "refused",
                    "rust_script_build_exit": completed.returncode,
                    "component_sha256": component_sha,
                    "component_bytes": component_bytes,
                    "component_reproducible": reproducible,
                    "validator_status": "pending",
                    "build_diagnostic_ids": identifiers,
                    "build_diagnostic_sha256": diagnostic_sha,
                }
            )

        validation = run(
            [
                "cargo",
                "run",
                "--locked",
                "--offline",
                "--manifest-path",
                str(VALIDATOR_MANIFEST),
                "--",
                *[str(path) for path in validator_paths],
            ]
        )
        if validation.returncode != 0:
            raise SystemExit(f"wasmparser validation failed: {validation.stdout}{validation.stderr}")
        if validation.stdout.strip() != f"WASMPARSER_ACCEPTED files={len(validator_paths)}":
            raise SystemExit(f"unexpected validator output: {validation.stdout.strip()}")
        for entry in entries:
            if entry["rust_script_build"] == "accepted":
                entry["validator_status"] = "accepted"
            else:
                entry["validator_status"] = "not-run"

    accepted_count = sum(entry["rust_script_build"] == "accepted" for entry in entries)
    return {
        "schema": SCHEMA,
        "generated_by": "tools/freeze-m22-script-build-corpus.py",
        "compiler": compiler_identity(compiler),
        "validator": {
            "tool": "tools/m22-wasm-validate",
            "wasmparser": "0.253.0",
            "accepted_files": len(validator_paths),
        },
        "source_corpus_sha256": source_corpus_sha,
        "previous_manifest_sha256": sha256(previous_bytes),
        "entry_count": len(entries),
        "accepted_count": accepted_count,
        "refused_count": len(entries) - accepted_count,
        "honesty": "versioned baseline over the same 235 sources as v0; v0 is preserved; every accepted component is double-built and validated by wasmparser 0.253.0; local MSVC evidence is not independent CI",
        "entries": entries,
    }


def compare_with_previous(previous: dict, current: dict) -> dict[str, int]:
    old = {entry["path"]: entry for entry in previous["entries"]}
    new = {entry["path"]: entry for entry in current["entries"]}
    if old.keys() != new.keys():
        raise SystemExit("corpus path set changed")
    accepted = [path for path, entry in new.items() if entry["rust_script_build"] == "accepted"]
    return {
        "v0_verdict_changes": sum(old[path]["rust_script_build"] != new[path]["rust_script_build"] for path in old),
        "v0_diagnostic_id_changes": sum(old[path]["build_diagnostic_ids"] != new[path]["build_diagnostic_ids"] for path in old),
        "v0_diagnostic_sha_changes": sum(old[path]["build_diagnostic_sha256"] != new[path]["build_diagnostic_sha256"] for path in old),
        "v0_accepted_component_changes": sum(old[path]["component_sha256"] != new[path]["component_sha256"] for path in accepted),
    }


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--compiler", type=pathlib.Path, default=REPO / "target" / "debug" / "sico.exe")
    parser.add_argument("--output", type=pathlib.Path, default=DEFAULT_OUTPUT)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    compiler = args.compiler.resolve()
    if not compiler.exists():
        raise SystemExit(f"compiler not found: {compiler}")
    payload = generate(compiler)
    previous = json.loads(PREVIOUS.read_bytes())
    comparison = compare_with_previous(previous, payload)
    encoded = (json.dumps(payload, indent=2, ensure_ascii=False) + "\n").encode("utf-8")
    if args.check:
        existing = args.output.read_bytes()
        if existing != encoded:
            print("M22_SCRIPT_BUILD_CORPUS_V1_STALE")
            return 1
        print(
            "M22_SCRIPT_BUILD_CORPUS_V1_CURRENT "
            f"entries={payload['entry_count']} accepted={payload['accepted_count']} "
            f"refused={payload['refused_count']} validator={payload['validator']['accepted_files']} "
            + " ".join(f"{key}={value}" for key, value in comparison.items())
        )
        return 0
    temporary = args.output.with_suffix(".json.tmp")
    temporary.write_bytes(encoded)
    temporary.replace(args.output)
    print(
        "M22_SCRIPT_BUILD_CORPUS_V1_WRITTEN "
        f"path={args.output} entries={payload['entry_count']} "
        f"accepted={payload['accepted_count']} refused={payload['refused_count']} "
        f"validator={payload['validator']['accepted_files']} "
        + " ".join(f"{key}={value}" for key, value in comparison.items())
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
