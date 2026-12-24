"""Measure the guest input boundary. This diagnostic never updates a frozen manifest."""

import argparse
import hashlib
import json
from pathlib import Path
import struct
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SOURCES = ("compiler", "compiler_lexer", "compiler_parser", "parser", "codegen")
FUEL = 8_000_000_000


def bundle(root, paths):
    # Fixed repository paths only. Mirror the valid wire form in src/bootstrap.rs.
    data = bytearray(b"SICOBND0" + struct.pack("<I", len(paths)))
    for path in sorted(paths):
        name = path.encode()
        source = (root / path).read_bytes().replace(b"\r\n", b"\n")
        source.decode("utf-8")
        if b"\r" in source or len(source) > 8 * 1024 * 1024:
            raise ValueError(path)
        data.extend(struct.pack("<IQ", len(name), len(source)))
        data.extend(name)
        data.extend(source)
        data.extend(hashlib.sha256(source).digest())
    return bytes(data)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", type=Path, default=ROOT, help="Sico checkout with debug binaries")
    root = parser.parse_args().root.resolve()
    compiler = root / "target/debug/sico.exe"
    runner = root / "runner/sico-runner/target/debug/sico-runner.exe"
    echo = "tests/end-to-end/script-echo.sico"
    with tempfile.TemporaryDirectory(prefix="sico-bootstrap-") as temp:
        seed = Path(temp) / "seed.wasm"
        subprocess.run([compiler, "build", "--profile", "script-v0", "-o", seed,
                        "selfhost/compiler.sico"], check=True, cwd=root, timeout=240,
                       stdout=subprocess.DEVNULL)
        print(json.dumps({"seed_sha256": hashlib.sha256(seed.read_bytes()).hexdigest(),
                          "fuel": FUEL}), flush=True)
        probes = [
            ("source", (root / echo).read_bytes()),
            ("one-file", bundle(root, [echo])),
            ("five-files", bundle(root, [f"selfhost/{name}.sico" for name in SOURCES])),
        ]
        for name, data in probes:
            result = subprocess.run([runner, "--json", "--fuel", str(FUEL), seed,
                                     "--", "--emit-component-hex"],
                                    input=data, capture_output=True, cwd=root, timeout=120)
            row = {"input": name, "bytes": len(data), "exit": result.returncode,
                   "input_sha256": hashlib.sha256(data).hexdigest(),
                   "stderr": result.stderr[:1024].decode("utf-8", "replace")}
            if result.returncode == 0:
                component = bytes.fromhex(result.stdout.decode("ascii"))
                if not component.startswith(b"\0asm\r\0\1\0"):
                    raise ValueError(f"{name}: expected a Component header")
                row["component_sha256"] = hashlib.sha256(component).hexdigest()
                if name != "five-files":
                    path = Path(temp) / "echo.wasm"
                    path.write_bytes(component)
                    run = subprocess.run([runner, "--json", path], input=b"hello-sico",
                                         cwd=root, capture_output=True, timeout=30)
                    if run.returncode or run.stdout != run.stderr or run.stdout != b"hello-sico":
                        raise ValueError(f"{name}: echo execution failed")
                    row["echo_verified"] = True
            print(json.dumps(row), flush=True)
            if name == "source" and result.returncode:
                raise SystemExit("Single-source control failed")
    # A completed measurement is not a bootstrap pass. Inspect each exit code.


if __name__ == "__main__":
    main()
