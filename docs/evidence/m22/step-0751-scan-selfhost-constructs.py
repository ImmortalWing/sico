#!/usr/bin/env python3
"""STEP-0751 reproducibility scanner: inventory of '+' operators,
sico.text.replace calls and I64.literal(-1) across the nine selfhost sources,
skipping // line comments and "..." string literals (with backslash escapes).

Run from the repo root:

    python docs/evidence/m22/step-0751-scan-selfhost-constructs.py

Deterministic, stdlib-only. Prints a per-file table and totals. The scanner
tracks string/comment state character by character, so a '+' inside a comment
or a string literal is never counted as a code-level operator; the plus-sign
string literal at selfhost/parser.sico:31745 is therefore reported as a string
content, not as a code '+' operator.
"""
import os

FILES = [
    "compiler_lexer",
    "formatter",
    "compiler",
    "compiler_parser",
    "compiler_semantics",
    "checker",
    "parser_driver",
    "codegen",
    "parser",
]


def scan(path):
    with open(path, encoding="utf-8") as fh:
        text = fh.read()
    n = len(text)
    i = 0
    line = 1
    in_str = False
    code_plus = []
    spaced_lines = set()
    spaced_count = 0
    comment_chars = 0
    replace_calls = 0
    neg_lit = 0
    while i < n:
        c = text[i]
        if c == "\n":
            line += 1
            i += 1
            continue
        if in_str:
            if c == "\\":
                i += 2
                continue
            if c == '"':
                in_str = False
            i += 1
            continue
        if c == '"':
            in_str = True
            i += 1
            continue
        if c == "/" and i + 1 < n and text[i + 1] == "/":
            j = i
            while j < n and text[j] != "\n":
                if text[j] == "+":
                    comment_chars += 1
                j += 1
            sp = text[i:j].count(" + ")
            spaced_count += sp
            if sp:
                spaced_lines.add(line)
            i = j
            continue
        if c == "+":
            code_plus.append((line, text[max(0, i - 40):i + 41].replace("\n", " ")))
        if text[i:i + 15] == "I64.literal(-1)":
            neg_lit += 1
        if text[i:i + 18] == "sico.text.replace":
            replace_calls += 1
        i += 1
    return dict(
        code_plus=code_plus,
        spaced_lines=sorted(spaced_lines),
        spaced_count=spaced_count,
        comment_chars=comment_chars,
        replace_calls=replace_calls,
        neg_lit=neg_lit,
    )


def main():
    tot = dict(code=0, spaced=0, comment=0, neg=0, repl=0)
    for f in FILES:
        path = os.path.join("selfhost", f + ".sico")
        r = scan(path)
        tot["code"] += len(r["code_plus"])
        tot["spaced"] += r["spaced_count"]
        tot["comment"] += r["comment_chars"]
        tot["neg"] += r["neg_lit"]
        tot["repl"] += r["replace_calls"]
        print(
            f"{f}.sico: code_plus={len(r['code_plus'])} "
            f"' + '-in-comment lines={len(r['spaced_lines'])} occ={r['spaced_count']} "
            f"comment_plus_chars={r['comment_chars']} "
            f"I64.literal(-1)={r['neg_lit']} sico.text.replace={r['replace_calls']}"
        )
        for ln, sn in r["code_plus"]:
            print(f"    CODE_PLUS :{ln}: ...{sn}...")
    print(
        f"TOTALS: code_plus={tot['code']} spaced_in_comment={tot['spaced']} "
        f"comment_plus_chars={tot['comment']} I64.literal(-1)={tot['neg']} "
        f"sico.text.replace={tot['repl']}"
    )


if __name__ == "__main__":
    main()
