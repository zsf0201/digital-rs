#!/usr/bin/env python3
"""Run the embedded test cases of a .dig corpus with the Digital release jar.

Read-only with respect to the reference tree: only writes the JSON/CSV summary
files requested via --out-json / --out-csv.

Usage:
  python test_run_baseline.py \
      --examples D:\\digital-ref\\Digital-v0.31\\Digital\\examples \
      --jar D:\\digital-ref\\Digital-v0.31\\Digital\\Digital.jar \
      --out-json test_baseline.json --out-csv test_baseline.csv \
      [--workers 4] [--timeout 300] [--only sub/path.dig]
"""
import argparse
import concurrent.futures
import csv
import json
import os
import re
import subprocess
import sys
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import test_scan_corpus  # noqa: E402

LOCK = threading.Lock()


def decode(data):
    for enc in ("utf-8", "gbk", "cp1252"):
        try:
            return data.decode(enc)
        except UnicodeDecodeError:
            continue
    return data.decode("utf-8", errors="replace")


def clean_lines(text):
    out = []
    for line in text.splitlines():
        s = line.rstrip()
        if not s:
            continue
        if s.startswith("WARNING:") or s.startswith("Picked up JAVA_TOOL_OPTIONS"):
            continue
        if re.match(r"^\[\w+\] (INFO|DEBUG|WARN|ERROR|TRACE) ", s):
            continue
        if s.startswith("SLF4J:"):
            continue
        out.append(s)
    return out


PASSED_RE = re.compile(r"^(?P<label>.*): passed$")
FAILED_RE = re.compile(
    r"^(?P<label>.*): failed(?P<rest> due to an error| \(\d+%\))?$")


def parse_output(text):
    """Split CLI output into per-test results and miscellaneous lines."""
    passed, failed, other = [], [], []
    for s in clean_lines(text):
        m = PASSED_RE.match(s)
        if m:
            passed.append(m.group("label"))
            continue
        m = FAILED_RE.match(s)
        if m:
            failed.append(s)
            continue
        other.append(s)
    return passed, failed, other


def run_one(entry, examples, jar, timeout):
    path = entry["path"]
    expected = entry["enabled_test_cases"]
    cmd = ["java", "-cp", jar, "CLI", "test", "-circ", path]
    t0 = time.monotonic()
    rec = {
        "path": path,
        "has_test": entry["has_test"],
        "test_cases": expected,
        "status": "no_test",
        "exit_code": None,
        "duration_ms": 0,
        "tests_passed": 0,
        "tests_failed": 0,
        "tests_other": 0,
        "labels_passed": [],
        "failed_tests": [],
        "notes": "",
        "features": entry.get("features", []),
    }
    disabled_notes = [
        "disabled testcase: %s" % (t["label"] or "<unnamed>")
        for t in entry.get("tests", []) if not t["enabled"]
    ]
    if not entry["has_test"]:
        notes = []
        if entry.get("error"):
            notes.append(entry["error"])
        notes.extend(disabled_notes)
        rec["notes"] = "; ".join(notes)
        return rec

    try:
        proc = subprocess.run(
            cmd, cwd=examples, stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT, timeout=timeout)
        rec["duration_ms"] = int((time.monotonic() - t0) * 1000)
        rec["exit_code"] = proc.returncode
        text = decode(proc.stdout)
        passed, failed, other = parse_output(text)
        rec["tests_passed"] = len(passed)
        rec["tests_failed"] = len(failed)
        rec["labels_passed"] = passed
        rec["failed_tests"] = failed
        # any non-result line that is not the summary emitted by CLIException
        noise = [s for s in other if s not in ("Tests have failed.", "Tests have failed")
                 and not s.startswith("Tests have failed")]
        rec["tests_other"] = max(0, expected - len(passed) - len(failed))
        if proc.returncode == 0 and len(passed) == expected:
            rec["status"] = "passed"
        elif proc.returncode == 0:
            # exit 0 but count mismatch: record as passed_with_note
            rec["status"] = "passed"
            rec["notes"] = ("count mismatch: expected %d passed lines, got %d"
                            % (expected, len(passed)))
        elif 0 < proc.returncode < 200:
            rec["status"] = "failed"
            rec["notes"] = "; ".join(failed[:5])
            if noise:
                rec["notes"] += (" | " if rec["notes"] else "") + " | ".join(noise[:5])
        else:
            rec["status"] = "error"
            rec["notes"] = "; ".join(other[:8])
        if noise and rec["status"] == "passed":
            rec["notes"] = " | ".join(noise[:5])
        # keep raw output for failing/error cases in the JSON only (not too long)
        if rec["status"] != "passed":
            rec["raw_output_tail"] = clean_lines(text)[-30:]
        if disabled_notes:
            parts = [x for x in [rec["notes"]] + disabled_notes if x]
            dedup = []
            for x in parts:
                if x not in dedup:
                    dedup.append(x)
            rec["notes"] = "; ".join(dedup)
    except subprocess.TimeoutExpired:
        rec["duration_ms"] = int((time.monotonic() - t0) * 1000)
        rec["status"] = "timeout"
        rec["notes"] = "timeout after %ss" % timeout
    except Exception as e:  # noqa: BLE001
        rec["duration_ms"] = int((time.monotonic() - t0) * 1000)
        rec["status"] = "error"
        rec["notes"] = "runner exception: %r" % (e,)
    return rec


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--examples", required=True)
    ap.add_argument("--jar", required=True)
    ap.add_argument("--out-json", required=True)
    ap.add_argument("--out-csv", required=True)
    ap.add_argument("--workers", type=int, default=4)
    ap.add_argument("--timeout", type=int, default=300)
    ap.add_argument("--only", action="append", default=None)
    args = ap.parse_args()

    examples = os.path.abspath(args.examples)
    jar = os.path.abspath(args.jar)
    entries = test_scan_corpus.scan(examples)
    if args.only:
        wanted = set(x.replace("\\", "/") for x in args.only)
        entries = [e for e in entries if e["path"] in wanted]
    todo = [e for e in entries if e["has_test"]]
    results = {}
    done = 0
    t0 = time.monotonic()
    with concurrent.futures.ThreadPoolExecutor(max_workers=args.workers) as ex:
        futs = {ex.submit(run_one, e, examples, jar, args.timeout): e for e in todo}
        for fut in concurrent.futures.as_completed(futs):
            rec = fut.result()
            results[rec["path"]] = rec
            done += 1
            with LOCK:
                print("[%3d/%3d] %-52s %-8s exit=%-4s %6dms  passed=%d failed=%d"
                      % (done, len(todo), rec["path"], rec["status"],
                         rec["exit_code"], rec["duration_ms"],
                         rec["tests_passed"], rec["tests_failed"]), flush=True)
    # merge full inventory preserving order
    out = []
    for e in entries:
        if e["path"] in results:
            out.append(results[e["path"]])
        else:
            out.append(run_one(e, examples, jar, args.timeout))
    elapsed = int((time.monotonic() - t0) * 1000)
    summary = {
        "generated_at": time.strftime("%Y-%m-%dT%H:%M:%S"),
        "examples_root": examples,
        "jar": jar,
        "command_template": "java -cp <Digital.jar> CLI test -circ <relative .dig path>",
        "files_total": len(out),
        "files_with_tests": sum(1 for r in out if r["has_test"]),
        "test_cases_total": sum(r["test_cases"] for r in out),
        "status_counts": {},
        "elapsed_ms": elapsed,
        "results": out,
    }
    for r in out:
        if r["has_test"]:
            summary["status_counts"][r["status"]] = summary["status_counts"].get(r["status"], 0) + 1
    with open(args.out_json, "w", encoding="utf-8") as f:
        json.dump(summary, f, indent=1, ensure_ascii=False)
    with open(args.out_csv, "w", encoding="utf-8", newline="") as f:
        w = csv.writer(f)
        w.writerow(["path", "has_test", "status", "test_cases", "tests_passed",
                    "tests_failed", "exit_code", "duration_ms", "notes"])
        for r in out:
            w.writerow([r["path"], str(r["has_test"]).lower(), r["status"],
                        r["test_cases"], r["tests_passed"], r["tests_failed"],
                        "" if r["exit_code"] is None else r["exit_code"],
                        r["duration_ms"], r["notes"]])
    print("SUMMARY", json.dumps({
        "files_total": summary["files_total"],
        "files_with_tests": summary["files_with_tests"],
        "test_cases_total": summary["test_cases_total"],
        "status_counts": summary["status_counts"],
        "elapsed_ms": elapsed,
        "passed_cases": sum(r["tests_passed"] for r in out),
        "failed_cases": sum(r["tests_failed"] for r in out),
    }, ensure_ascii=False), flush=True)


if __name__ == "__main__":
    main()
