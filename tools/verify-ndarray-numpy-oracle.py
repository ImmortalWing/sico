#!/usr/bin/env python3
"""Read-only NumPy oracle verifier for `sico:user/ndarray@1.0.0` (RFC-0066 Phase D1).

Compiles/exports fresh `ndarray.sapp` and `data-ndarray-consumer.wasm` (or reads
them from `--artifacts-dir`), runs every positive and negative/limit+1 case
against the real `sico-runner.exe`, and compares results with exact-int parity
against Python `numpy` (read-only oracle).
"""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np


REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_RUNNER = REPO_ROOT / "runner" / "sico-runner" / "target" / "debug" / "sico-runner.exe"
DEFAULT_TOOLCHAIN = "1.100.0-x86_64-pc-windows-gnu"


def encode_snd1(arr: np.ndarray, dtype: str) -> bytes:
    if dtype == "bool":
        flat = ["1" if bool(x) else "0" for x in arr.reshape(-1)]
    else:
        flat = [str(int(x)) for x in arr.reshape(-1)]
    shape_csv = ",".join(str(d) for d in arr.shape)
    data_csv = ",".join(flat)
    return f"SND1\ndtype={dtype}\nshape={shape_csv}\ndata={data_csv}".encode("utf-8")


def pair_stdin(a: bytes, b: bytes) -> bytes:
    return a + b"\n---\n" + b


def run_case(runner: Path, sapp: Path, wasm: Path, args: list[str], stdin_bytes: bytes = b"") -> tuple[int, str, str]:
    proc = subprocess.run(
        [str(runner), "--package", str(sapp), str(wasm), "--", *args],
        input=stdin_bytes,
        capture_output=True,
        check=False,
    )
    return (
        proc.returncode,
        proc.stdout.decode("utf-8", errors="replace"),
        proc.stderr.decode("utf-8", errors="replace"),
    )


def export_artifacts(target_dir: Path) -> tuple[Path, Path]:
    env = os.environ.copy()
    env.setdefault("RUSTUP_TOOLCHAIN", DEFAULT_TOOLCHAIN)
    env["SICO_NDARRAY_EXPORT_DIR"] = str(target_dir)
    cargo = Path.home() / ".cargo" / "bin" / "cargo.exe"
    cargo_cmd = str(cargo) if cargo.is_file() else "cargo"
    proc = subprocess.run(
        [
            cargo_cmd,
            "test",
            "--offline",
            "-p",
            "sico-cli",
            "--test",
            "ndarray_package",
            "export_ndarray_artifacts",
            "--",
            "--ignored",
        ],
        cwd=str(REPO_ROOT),
        env=env,
        capture_output=True,
        text=True,
        check=False,
    )
    if proc.returncode != 0:
        raise RuntimeError(
            f"failed to export ndarray artifacts:\nstdout={proc.stdout}\nstderr={proc.stderr}"
        )
    return target_dir / "pkgs" / "ndarray.sapp", target_dir / "data-ndarray-consumer.wasm"


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--artifacts-dir", type=Path, default=None)
    parser.add_argument("--runner", type=Path, default=None)
    args = parser.parse_args()

    runner = args.runner or Path(os.environ.get("SICO_RUNNER", DEFAULT_RUNNER))
    if not runner.is_file():
        print(f"MISSING_RUNNER: {runner}", file=sys.stderr)
        return 2

    cleanup_dir: Path | None = None
    if args.artifacts_dir is not None:
        sapp = args.artifacts_dir / "pkgs" / "ndarray.sapp"
        wasm = args.artifacts_dir / "data-ndarray-consumer.wasm"
    else:
        cleanup_dir = Path(tempfile.mkdtemp(prefix="sico-ndarray-oracle-"))
        sapp, wasm = export_artifacts(cleanup_dir)

    positive = 0
    negative = 0

    def assert_ok(label: str, cmd_args: list[str], stdin_bytes: bytes, expected: bytes | str) -> None:
        nonlocal positive
        code, out, err = run_case(runner, sapp, wasm, cmd_args, stdin_bytes)
        exp_str = expected.decode("utf-8") if isinstance(expected, bytes) else expected
        if code != 0 or out != exp_str:
            raise AssertionError(
                f"[POS FAIL] {label}: code={code} err={err!r}\n  got={out!r}\n  exp={exp_str!r}"
            )
        positive += 1

    def assert_err(label: str, cmd_args: list[str], stdin_bytes: bytes, expected_class: str) -> None:
        nonlocal negative
        code, out, err = run_case(runner, sapp, wasm, cmd_args, stdin_bytes)
        if code != 1 or err != expected_class:
            raise AssertionError(
                f"[NEG FAIL] {label}: code={code} out={out!r} err={err!r} exp={expected_class!r}"
            )
        negative += 1

    try:
        # ---- Positive matrix (exact-int parity with numpy) ----
        for dt, np_dt in [("i64", np.int64), ("u64", np.uint64), ("bool", np.bool_)]:
            for shape in [(4,), (2, 3), (2, 2, 2)]:
                z = np.zeros(shape, dtype=np_dt)
                o = np.ones(shape, dtype=np_dt)
                sc = ",".join(str(d) for d in shape)
                assert_ok(f"zeros-{dt}-{sc}", ["zeros", dt, sc], b"", encode_snd1(z, dt))
                assert_ok(f"ones-{dt}-{sc}", ["ones", dt, sc], b"", encode_snd1(o, dt))

        for start, stop, step in [(-3, 5, 2), (5, -1, -2), (5, 2, 1), (0, 6, 1)]:
            expected = np.arange(start, stop, step, dtype=np.int64)
            assert_ok(
                f"arange-{start}-{stop}-{step}",
                ["arange", str(start), str(stop), str(step)],
                b"",
                encode_snd1(expected, "i64"),
            )

        a_i64 = np.array([[1, -2, 3], [4, 5, -6]], dtype=np.int64)
        b_i64 = np.array([[7, 8, -9], [10, -11, 12]], dtype=np.int64)
        sa_i64 = encode_snd1(a_i64, "i64")
        sb_i64 = encode_snd1(b_i64, "i64")

        assert_ok(
            "from-csv-i64",
            ["from-csv", "i64", "2,3", "1,-2,3,4,5,-6"],
            b"",
            sa_i64,
        )
        assert_ok("validate-i64", ["validate"], sa_i64, "i64;2,3;6")
        assert_ok("reshape-2x3-3x2", ["reshape", "3,2"], sa_i64, encode_snd1(a_i64.reshape(3, 2), "i64"))
        assert_ok("reshape-2x3-1d", ["reshape", "6"], sa_i64, encode_snd1(a_i64.reshape(6), "i64"))
        assert_ok("transpose-2x3", ["transpose"], sa_i64, encode_snd1(a_i64.T, "i64"))

        vec = np.array([10, -20, 30, -40, 50], dtype=np.int64)
        svec = encode_snd1(vec, "i64")
        assert_ok("slice-1d-mid", ["slice-1d", "1", "4"], svec, encode_snd1(vec[1:4], "i64"))
        assert_ok("slice-1d-empty", ["slice-1d", "3", "3"], svec, encode_snd1(vec[3:3], "i64"))
        assert_ok("slice-1d-full", ["slice-1d", "0", "5"], svec, encode_snd1(vec[0:5], "i64"))

        assert_ok("add-i64", ["add"], pair_stdin(sa_i64, sb_i64), encode_snd1(a_i64 + b_i64, "i64"))
        assert_ok("sub-i64", ["sub"], pair_stdin(sa_i64, sb_i64), encode_snd1(a_i64 - b_i64, "i64"))
        assert_ok("mul-i64", ["mul"], pair_stdin(sa_i64, sb_i64), encode_snd1(a_i64 * b_i64, "i64"))
        div_trunc = np.trunc(b_i64 / a_i64).astype(np.int64)
        assert_ok("div-i64-trunc", ["div"], pair_stdin(sb_i64, sa_i64), encode_snd1(div_trunc, "i64"))
        assert_ok("eq-i64", ["eq"], pair_stdin(sa_i64, sa_i64), encode_snd1(a_i64 == a_i64, "bool"))
        assert_ok("lt-i64", ["lt"], pair_stdin(sa_i64, sb_i64), encode_snd1(a_i64 < b_i64, "bool"))

        assert_ok("sum-i64", ["sum"], sa_i64, str(int(np.sum(a_i64))))
        assert_ok("min-i64", ["min"], sa_i64, str(int(np.min(a_i64))))
        assert_ok("max-i64", ["max"], sa_i64, str(int(np.max(a_i64))))
        assert_ok("sum-empty", ["sum"], b"SND1\ndtype=i64\nshape=0\ndata=", "0")

        # u64 ops including > i64::MAX
        au = np.array([10, 20, 30], dtype=np.uint64)
        bu = np.array([3, 4, 5], dtype=np.uint64)
        sau = encode_snd1(au, "u64")
        sbu = encode_snd1(bu, "u64")
        assert_ok("add-u64", ["add"], pair_stdin(sau, sbu), encode_snd1(au + bu, "u64"))
        assert_ok("sub-u64", ["sub"], pair_stdin(sau, sbu), encode_snd1(au - bu, "u64"))
        assert_ok("mul-u64", ["mul"], pair_stdin(sau, sbu), encode_snd1(au * bu, "u64"))
        assert_ok("div-u64", ["div"], pair_stdin(sau, sbu), encode_snd1(au // bu, "u64"))
        assert_ok("lt-u64", ["lt"], pair_stdin(sbu, sau), encode_snd1(bu < au, "bool"))
        assert_ok("dot-u64", ["dot"], pair_stdin(sau, sbu), str(int(np.dot(au, bu))))

        # bool eq
        ba = np.array([True, False, True], dtype=np.bool_)
        bb = np.array([True, True, False], dtype=np.bool_)
        assert_ok(
            "eq-bool",
            ["eq"],
            pair_stdin(encode_snd1(ba, "bool"), encode_snd1(bb, "bool")),
            encode_snd1(ba == bb, "bool"),
        )

        # dot + matmul (i64 and u64)
        v1 = np.array([2, -3, 5], dtype=np.int64)
        v2 = np.array([-7, 11, 13], dtype=np.int64)
        assert_ok("dot-i64", ["dot"], pair_stdin(encode_snd1(v1, "i64"), encode_snd1(v2, "i64")), str(int(np.dot(v1, v2))))

        m1 = np.array([[1, -2, 3], [4, 5, -6]], dtype=np.int64)
        m2 = np.array([[7, 8], [-9, 10], [11, -12]], dtype=np.int64)
        assert_ok(
            "matmul-i64-2x3-3x2",
            ["matmul"],
            pair_stdin(encode_snd1(m1, "i64"), encode_snd1(m2, "i64")),
            encode_snd1(np.matmul(m1, m2), "i64"),
        )

        um1 = np.array([[1, 2], [3, 4], [5, 6]], dtype=np.uint64)
        um2 = np.array([[7, 8, 9, 10], [11, 12, 13, 14]], dtype=np.uint64)
        assert_ok(
            "matmul-u64-3x2-2x4",
            ["matmul"],
            pair_stdin(encode_snd1(um1, "u64"), encode_snd1(um2, "u64")),
            encode_snd1(np.matmul(um1, um2), "u64"),
        )

        # ---- Negative / hostile / limit+1 matrix ----
        assert_err("f64-zeros", ["zeros", "f64", "2,2"], b"", "ndarray.unsupported-dtype")
        assert_err("f64-validate", ["validate"], b"SND1\ndtype=f64\nshape=1\ndata=1", "ndarray.unsupported-dtype")
        assert_err("ndim-9", ["zeros", "i64", "1,1,1,1,1,1,1,1,1"], b"", "ndarray.resource-limit")
        assert_err("elem-65537", ["zeros", "i64", "65537"], b"", "ndarray.resource-limit")
        assert_err("elem-257x256", ["zeros", "i64", "257,256"], b"", "ndarray.resource-limit")
        assert_err("shape-overflow", ["zeros", "i64", "10000000000,10000000000"], b"", "ndarray.resource-limit")
        assert_err("shape-empty", ["zeros", "i64", ""], b"", "ndarray.invalid-shape")
        assert_err("shape-leading-zero", ["zeros", "i64", "02,3"], b"", "ndarray.invalid-shape")
        assert_err("arange-step-0", ["arange", "0", "5", "0"], b"", "ndarray.invalid-input")
        assert_err("bad-magic", ["validate"], b"NOPE\ndtype=i64\nshape=1\ndata=1", "ndarray.invalid-input")
        assert_err("neg-zero", ["validate"], b"SND1\ndtype=i64\nshape=1\ndata=-0", "ndarray.invalid-input")
        assert_err("count-mismatch", ["validate"], b"SND1\ndtype=i64\nshape=2\ndata=1", "ndarray.invalid-input")
        assert_err("bad-bool", ["validate"], b"SND1\ndtype=bool\nshape=1\ndata=2", "ndarray.invalid-input")
        assert_err("crlf-rejected", ["validate"], b"SND1\r\ndtype=i64\r\nshape=1\r\ndata=1", "ndarray.invalid-input")
        assert_err("dtype-mismatch", ["add"], pair_stdin(sa_i64, sau), "ndarray.dtype-mismatch")
        assert_err("shape-mismatch-add", ["add"], pair_stdin(sa_i64, svec), "ndarray.shape-mismatch")
        assert_err("shape-mismatch-reshape", ["reshape", "2,4"], sa_i64, "ndarray.shape-mismatch")
        assert_err("shape-mismatch-transpose", ["transpose"], svec, "ndarray.shape-mismatch")
        assert_err("shape-mismatch-dot", ["dot"], pair_stdin(svec, encode_snd1(v1, "i64")), "ndarray.shape-mismatch")
        assert_err("shape-mismatch-matmul", ["matmul"], pair_stdin(sa_i64, sb_i64), "ndarray.shape-mismatch")
        assert_err("bool-lt", ["lt"], pair_stdin(encode_snd1(ba, "bool"), encode_snd1(bb, "bool")), "ndarray.unsupported-dtype")
        assert_err("bool-sum", ["sum"], encode_snd1(ba, "bool"), "ndarray.unsupported-dtype")
        assert_err(
            "div-by-zero",
            ["div"],
            pair_stdin(b"SND1\ndtype=i64\nshape=1\ndata=7", b"SND1\ndtype=i64\nshape=1\ndata=0"),
            "ndarray.div-by-zero",
        )
        assert_err(
            "i64-add-overflow",
            ["add"],
            pair_stdin(
                b"SND1\ndtype=i64\nshape=1\ndata=9223372036854775807",
                b"SND1\ndtype=i64\nshape=1\ndata=1",
            ),
            "ndarray.overflow",
        )
        assert_err(
            "i64-min-div-neg1",
            ["div"],
            pair_stdin(
                b"SND1\ndtype=i64\nshape=1\ndata=-9223372036854775808",
                b"SND1\ndtype=i64\nshape=1\ndata=-1",
            ),
            "ndarray.overflow",
        )
        assert_err(
            "u64-sub-underflow",
            ["sub"],
            pair_stdin(
                b"SND1\ndtype=u64\nshape=1\ndata=0",
                b"SND1\ndtype=u64\nshape=1\ndata=1",
            ),
            "ndarray.overflow",
        )
        assert_err("slice-neg", ["slice-1d", "-1", "2"], svec, "ndarray.out-of-bounds")
        assert_err("slice-oob", ["slice-1d", "0", "6"], svec, "ndarray.out-of-bounds")
        assert_err("empty-min", ["min"], b"SND1\ndtype=i64\nshape=0\ndata=", "ndarray.empty-reduction")
        assert_err("empty-max", ["max"], b"SND1\ndtype=u64\nshape=0\ndata=", "ndarray.empty-reduction")

        print(f"NDARRAY_NUMPY_ORACLE_OK numpy={np.__version__} tolerance=exact-int positive={positive} negative={negative}")
        return 0
    finally:
        if cleanup_dir is not None and cleanup_dir.exists():
            shutil.rmtree(cleanup_dir, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())
