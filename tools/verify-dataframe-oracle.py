#!/usr/bin/env python3
"""Read-only Python stdlib CSV + columnar reference oracle for Phase D2
(`sico:user/csv-io@1.0.0` and `sico:user/dataframe@1.0.0`, RFC-0066).

Note: `pandas` is not installed on this host, so this script honestly reports
`oracle=python-stdlib-csv-reference` rather than claiming pandas parity.
"""

from __future__ import annotations

import argparse
import csv
import io
import os
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path


REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_RUNNER = REPO_ROOT / "runner" / "sico-runner" / "target" / "debug" / "sico-runner.exe"
DEFAULT_TOOLCHAIN = "1.100.0-x86_64-pc-windows-gnu"


def sdf_escape(val: str) -> str:
    return (
        val.replace("%", "%25")
        .replace("|", "%7C")
        .replace(",", "%2C")
        .replace("\n", "%0A")
        .replace("\r", "%0D")
    )


def encode_sdf1(cols: list[tuple[str, str, list[str | None]]]) -> bytes:
    rows = len(cols[0][2])
    lines = ["SDF1", f"rows={rows}", f"cols={len(cols)}"]
    for name, dtype, values in cols:
        bits = "".join("0" if v is None else "1" for v in values)
        enc = ",".join("" if v is None else sdf_escape(v) for v in values)
        lines.append(f"col={name}|{dtype}|{bits}|{enc}")
    return "\n".join(lines).encode("utf-8")


def csv_emit_reference(raw_text: str) -> bytes:
    rows = list(csv.reader(io.StringIO(raw_text, newline=""), strict=True))
    buf = io.StringIO(newline="")
    writer = csv.writer(buf, lineterminator="\n", quoting=csv.QUOTE_MINIMAL)
    writer.writerows(rows)
    return buf.getvalue().rstrip("\n").encode("utf-8")


def run_case(
    runner: Path,
    csv_sapp: Path,
    df_sapp: Path,
    wasm: Path,
    args: list[str],
    stdin_bytes: bytes = b"",
) -> tuple[int, str, str]:
    proc = subprocess.run(
        [str(runner), "--package", str(csv_sapp), "--package", str(df_sapp), str(wasm), "--", *args],
        input=stdin_bytes,
        capture_output=True,
        check=False,
    )
    return (
        proc.returncode,
        proc.stdout.decode("utf-8", errors="replace"),
        proc.stderr.decode("utf-8", errors="replace"),
    )


def export_artifacts(target_dir: Path) -> tuple[Path, Path, Path]:
    env = os.environ.copy()
    env.setdefault("RUSTUP_TOOLCHAIN", DEFAULT_TOOLCHAIN)
    env["SICO_DATAFRAME_EXPORT_DIR"] = str(target_dir)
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
            "dataframe_package",
            "export_dataframe_artifacts",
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
            f"failed to export dataframe artifacts:\nstdout={proc.stdout}\nstderr={proc.stderr}"
        )
    return (
        target_dir / "pkgs" / "csv_io.sapp",
        target_dir / "pkgs" / "dataframe.sapp",
        target_dir / "data-dataframe-consumer.wasm",
    )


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
        csv_sapp = args.artifacts_dir / "pkgs" / "csv_io.sapp"
        df_sapp = args.artifacts_dir / "pkgs" / "dataframe.sapp"
        wasm = args.artifacts_dir / "data-dataframe-consumer.wasm"
    else:
        cleanup_dir = Path(tempfile.mkdtemp(prefix="sico-df-oracle-"))
        csv_sapp, df_sapp, wasm = export_artifacts(cleanup_dir)

    positive = 0
    negative = 0

    def assert_ok(label: str, cmd_args: list[str], stdin_bytes: bytes, expected: bytes | str) -> None:
        nonlocal positive
        code, out, err = run_case(runner, csv_sapp, df_sapp, wasm, cmd_args, stdin_bytes)
        exp_str = expected.decode("utf-8") if isinstance(expected, bytes) else expected
        if code != 0 or out != exp_str:
            raise AssertionError(
                f"[POS FAIL] {label}: code={code} err={err!r}\n  got={out!r}\n  exp={exp_str!r}"
            )
        positive += 1

    def assert_err(label: str, cmd_args: list[str], stdin_bytes: bytes, expected_class: str) -> None:
        nonlocal negative
        code, out, err = run_case(runner, csv_sapp, df_sapp, wasm, cmd_args, stdin_bytes)
        if code != 1 or err != expected_class:
            raise AssertionError(
                f"[NEG FAIL] {label}: code={code} out={out!r} err={err!r} exp={expected_class!r}"
            )
        negative += 1

    try:
        # ---- CSV positive cases ----
        cjk_csv = "姓名,备注,分数\n\"张,三\",\"他\"\"好\"\"\",100\n李四,\"line1\nline2\",85"
        assert_ok("csv-validate-cjk", ["csv-validate"], cjk_csv.encode("utf-8"), "3;3")
        assert_ok("csv-rows-cjk", ["csv-rows"], cjk_csv.encode("utf-8"), "3")
        assert_ok("csv-cols-cjk", ["csv-cols"], cjk_csv.encode("utf-8"), "3")
        assert_ok("csv-cell-quoted", ["csv-cell", "1", "0"], cjk_csv.encode("utf-8"), "张,三")
        assert_ok("csv-cell-dquote", ["csv-cell", "1", "1"], cjk_csv.encode("utf-8"), '他"好"')
        assert_ok("csv-cell-nl", ["csv-cell", "2", "1"], cjk_csv.encode("utf-8"), "line1\nline2")
        assert_ok("csv-emit-roundtrip", ["csv-emit"], cjk_csv.encode("utf-8"), csv_emit_reference(cjk_csv))
        crlf_csv = "a,b\r\n1,2\r\n3,4\r\n"
        assert_ok("csv-emit-crlf", ["csv-emit"], crlf_csv.encode("utf-8"), csv_emit_reference(crlf_csv))

        # ---- DataFrame positive cases ----
        base_csv = "team,name,score\nA,\"x,y\",10\nB,\"\",20\nA,NULL,30\nB,z,NULL\nA,w,-5"
        base_df = encode_sdf1(
            [
                ("team", "text", ["A", "B", "A", "B", "A"]),
                ("name", "text", ["x,y", "", None, "z", "w"]),
                ("score", "i64", ["10", "20", "30", None, "-5"]),
            ]
        )
        assert_ok("df-from-csv", ["df-from-csv", "text,text,i64", "NULL"], base_csv.encode("utf-8"), base_df)
        assert_ok("df-validate", ["df-validate"], base_df, "5;3;team,name,score")
        assert_ok("df-to-csv", ["df-to-csv", "NULL"], base_df, csv_emit_reference(base_csv))

        # Empty table (0 rows)
        empty_df = encode_sdf1([("id", "u64", []), ("label", "text", [])])
        assert_ok("df-empty-from-csv", ["df-from-csv", "u64,text", "NULL"], b"id,label", empty_df)
        assert_ok("df-empty-to-csv", ["df-to-csv", "NULL"], empty_df, b"id,label")

        # select
        sel_df = encode_sdf1(
            [
                ("name", "text", ["x,y", "", None, "z", "w"]),
                ("team", "text", ["A", "B", "A", "B", "A"]),
            ]
        )
        assert_ok("df-select", ["df-select", "name,team"], base_df, sel_df)

        # filter_eq (null never matches; empty string "" is distinct from null!)
        eq_empty_df = encode_sdf1(
            [("team", "text", ["B"]), ("name", "text", [""]), ("score", "i64", ["20"])]
        )
        assert_ok("df-filter-eq-empty-vs-null", ["df-filter-eq", "name", ""], base_df, eq_empty_df)

        # filter_gt
        gt_df = encode_sdf1(
            [
                ("team", "text", ["B", "A"]),
                ("name", "text", ["", None]),
                ("score", "i64", ["20", "30"]),
            ]
        )
        assert_ok("df-filter-gt", ["df-filter-gt", "score", "10"], base_df, gt_df)

        # with_column
        wc_df = encode_sdf1(
            [
                ("team", "text", ["A", "B", "A", "B", "A"]),
                ("name", "text", ["x,y", "", None, "z", "w"]),
                ("score", "i64", ["10", "20", "30", None, "-5"]),
                ("flag", "bool", ["1", "0", None, "1", "0"]),
            ]
        )
        assert_ok("df-with-column", ["df-with-column", "flag", "bool", "11011", "1,0,,1,0"], base_df, wc_df)

        # sort (asc and desc, nulls last, stable)
        sort_asc = encode_sdf1(
            [
                ("team", "text", ["A", "A", "B", "A", "B"]),
                ("name", "text", ["w", "x,y", "", None, "z"]),
                ("score", "i64", ["-5", "10", "20", "30", None]),
            ]
        )
        sort_desc = encode_sdf1(
            [
                ("team", "text", ["A", "B", "A", "A", "B"]),
                ("name", "text", [None, "", "x,y", "w", "z"]),
                ("score", "i64", ["30", "20", "10", "-5", None]),
            ]
        )
        assert_ok("df-sort-asc", ["df-sort", "score", "asc"], base_df, sort_asc)
        assert_ok("df-sort-desc", ["df-sort", "score", "desc"], base_df, sort_desc)

        # group_by (count / sum / min / max; first-seen key order; skips nulls)
        assert_ok(
            "df-group-count",
            ["df-group-by", "team", "score", "count"],
            base_df,
            encode_sdf1([("team", "text", ["A", "B"]), ("count", "u64", ["3", "1"])]),
        )
        assert_ok(
            "df-group-sum",
            ["df-group-by", "team", "score", "sum"],
            base_df,
            encode_sdf1([("team", "text", ["A", "B"]), ("sum", "i64", ["35", "20"])]),
        )
        assert_ok(
            "df-group-min",
            ["df-group-by", "team", "score", "min"],
            base_df,
            encode_sdf1([("team", "text", ["A", "B"]), ("min", "i64", ["-5", "20"])]),
        )
        assert_ok(
            "df-group-max",
            ["df-group-by", "team", "score", "max"],
            base_df,
            encode_sdf1([("team", "text", ["A", "B"]), ("max", "i64", ["30", "20"])]),
        )

        # drop_null / fill_null
        dropped_df = encode_sdf1(
            [
                ("team", "text", ["A", "B", "A", "A"]),
                ("name", "text", ["x,y", "", None, "w"]),
                ("score", "i64", ["10", "20", "30", "-5"]),
            ]
        )
        assert_ok("df-drop-null", ["df-drop-null", "score"], base_df, dropped_df)
        filled_df = encode_sdf1(
            [
                ("team", "text", ["A", "B", "A", "B", "A"]),
                ("name", "text", ["x,y", "", None, "z", "w"]),
                ("score", "i64", ["10", "20", "30", "0", "-5"]),
            ]
        )
        assert_ok("df-fill-null", ["df-fill-null", "score", "0"], base_df, filled_df)

        # join (inner and left, duplicate keys, nulls never join)
        left_df = encode_sdf1(
            [
                ("k", "text", ["A", "B", None, "A"]),
                ("lv", "i64", ["1", "2", "3", "4"]),
            ]
        )
        right_df = encode_sdf1(
            [
                ("k", "text", ["A", "A", "C", None]),
                ("rv", "text", ["r1", "r2", "r3", "r4"]),
            ]
        )
        pair = left_df + b"\n---\n" + right_df
        assert_ok(
            "df-join-inner",
            ["df-join", "k", "inner"],
            pair,
            encode_sdf1(
                [
                    ("k", "text", ["A", "A", "A", "A"]),
                    ("lv", "i64", ["1", "1", "4", "4"]),
                    ("rv", "text", ["r1", "r2", "r1", "r2"]),
                ]
            ),
        )
        assert_ok(
            "df-join-left",
            ["df-join", "k", "left"],
            pair,
            encode_sdf1(
                [
                    ("k", "text", ["A", "A", "B", None, "A", "A"]),
                    ("lv", "i64", ["1", "1", "2", "3", "4", "4"]),
                    ("rv", "text", ["r1", "r2", None, None, "r1", "r2"]),
                ]
            ),
        )

        # ---- Negative / hostile / limit+1 matrix ----
        assert_err("csv-invalid-utf8", ["csv-validate"], b"\xff\xfe", "csv.invalid-utf8")
        assert_err("csv-empty", ["csv-validate"], b"", "csv.invalid-input")
        assert_err("csv-unclosed-quote", ["csv-validate"], b'a,b\n"unclosed,2', "csv.invalid-quote")
        assert_err("csv-bad-quote", ["csv-validate"], b"a,b\n1,x\"y", "csv.invalid-quote")
        assert_err("csv-col-mismatch", ["csv-validate"], b"a,b\n1,2,3", "csv.column-count-mismatch")
        assert_err("csv-oob", ["csv-cell", "5", "0"], b"a,b\n1,2", "csv.out-of-bounds")
        cols_257 = ",".join(f"c{i}" for i in range(257)).encode("utf-8")
        assert_err("csv-cols-257", ["csv-validate"], cols_257, "csv.resource-limit")

        assert_err("df-f64-refused", ["df-from-csv", "text,f64", "NULL"], b"a,b\n1,2", "dataframe.unsupported-dtype")
        assert_err("df-dup-col", ["df-from-csv", "text,text", "NULL"], b"a,a\n1,2", "dataframe.duplicate-column")
        assert_err("df-unknown-col", ["df-select", "nope"], base_df, "dataframe.unknown-column")
        assert_err("df-bad-fill-type", ["df-fill-null", "score", "abc"], base_df, "dataframe.invalid-input")
        assert_err("df-bad-magic", ["df-validate"], b"NOPE\nrows=0\ncols=0", "dataframe.invalid-input")
        assert_err("df-filter-gt-text", ["df-filter-gt", "name", "a"], base_df, "dataframe.unsupported-dtype")
        assert_err("df-bad-agg", ["df-group-by", "team", "score", "mean"], base_df, "dataframe.invalid-input")
        assert_err("df-join-dup-col", ["df-join", "k", "inner"], left_df + b"\n---\n" + left_df, "dataframe.duplicate-column")

        ovf_df = encode_sdf1(
            [("k", "text", ["x", "x"]), ("v", "i64", ["9223372036854775807", "1"])]
        )
        assert_err("df-group-sum-overflow", ["df-group-by", "k", "v", "sum"], ovf_df, "dataframe.overflow")

        print(f"DATAFRAME_ORACLE_OK oracle=python-stdlib-csv-reference tolerance=exact-int positive={positive} negative={negative}")
        return 0
    finally:
        if cleanup_dir is not None and cleanup_dir.exists():
            shutil.rmtree(cleanup_dir, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())
