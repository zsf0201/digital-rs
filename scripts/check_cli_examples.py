#!/usr/bin/env python3
"""Re-runnable M1 progress probe: run `digital-rs CLI test` over the v0.31
example corpus and report which files pass.

Usage:
  python scripts/check_cli_examples.py \
      --examples D:/digital-ref/Digital-v0.31/Digital/examples \
      --exe E:/digital-rs-target/debug/digital-rs.exe \
      --baseline docs/parity/tools/test_baseline.json \
      --out docs/parity/tools/m1_cli_progress.json
"""
import argparse
import collections
import json
import os
import subprocess
import sys


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--examples", required=True)
    ap.add_argument("--exe", required=True)
    ap.add_argument("--baseline", default="docs/parity/tools/test_baseline.json")
    ap.add_argument("--out", default="")
    ap.add_argument("--timeout", type=float, default=60.0)
    ap.add_argument(
        "--lib",
        default="",
        help="Bundled element library root for DIGITAL_RS_LIB (e.g. D:/digital-ref/Digital-v0.31/Digital/lib)",
    )
    args = ap.parse_args()

    child_env = os.environ.copy()
    if args.lib:
        child_env["DIGITAL_RS_LIB"] = args.lib

    baseline = json.load(open(args.baseline, encoding="utf-8"))
    base_rows = {r["path"]: r for r in baseline["results"] if r.get("has_test")}
    files = list(base_rows.keys())
    passed, failed = [], []
    exit_code_matches = []
    exit_code_mismatches = []
    reasons = collections.Counter()
    for rel in files:
        try:
            p = subprocess.run(
                [args.exe, "CLI", "test", "-circ", rel],
                cwd=args.examples,
                capture_output=True,
                timeout=args.timeout,
                env=child_env,
            )
            code = p.returncode
            out = p.stdout.decode("utf-8", errors="replace").strip()
        except subprocess.TimeoutExpired:
            code, out = 124, "timeout"
        expected_code = base_rows[rel].get("exit_code")
        if expected_code is not None:
            if code == expected_code:
                exit_code_matches.append(rel)
            else:
                exit_code_mismatches.append(
                    {"path": rel, "expected_exit": expected_code, "actual_exit": code,
                     "first_line": (out.splitlines() or ["(empty)"])[0][:160]}
                )
        if code == 0:
            passed.append(rel)
        else:
            first = out.splitlines()[0] if out else "(empty)"
            msg = first.split(": ", 1)[1] if ": " in first else first
            reasons[msg[:70]] += 1
            failed.append({"path": rel, "exit": code, "first_line": first[:160],
                           "expected_exit": expected_code})

    expected_failures = sum(
        1 for r in base_rows.values() if r.get("status") == "failed"
    )
    summary = {
        "total": len(files),
        "passed": len(passed),
        "failed": len(failed),
        "expected_failed": expected_failures,
        "passed_files": passed,
        "failure_reasons": dict(reasons.most_common()),
        "failures": failed,
        "exit_code_matches": len(exit_code_matches),
        "exit_code_mismatches": exit_code_mismatches,
    }
    print(f"passed {len(passed)} / {len(files)}")
    if expected_failures or any(r.get("exit_code") is not None for r in base_rows.values()):
        print(
            f"exit-code parity with baseline: {len(exit_code_matches)} / {len(files)} "
            f"(Java expected failures: {expected_failures}; unexpected non-zero exit: "
            f"{len(failed) - sum(1 for f in failed if f.get('expected_exit') not in (None, 0))})"
        )
    for k, v in reasons.most_common(12):
        print(f"  {v:3d}  {k}")
    if args.out:
        os.makedirs(os.path.dirname(args.out) or ".", exist_ok=True)
        with open(args.out, "w", encoding="utf-8", newline="\n") as f:
            json.dump(summary, f, ensure_ascii=False, indent=2)
            f.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
