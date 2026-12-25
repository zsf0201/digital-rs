#!/usr/bin/env python3
"""Wall-clock benchmarks for Digital-RS (SUP-01 / SUP-14).

Measures:
  * `CLI test -circ combinatorial/FullAdder.dig` (single minimal test, SUP-01)
  * `CLI stats -dig sequential/conway/Conway.dig` (large circuit, SUP-01)
  * full v0.31 `examples` corpus (all files with tests, SUP-01 / SUP-14)
  * full master `dig/test` corpus (all files with tests, SUP-14)

Output is a JSON document on stdout (and optionally written to --out). A short
human-readable summary is printed to stderr. Targets come from
docs/design/surpass.md §3:

  SUP-01: FullAdder test <= 150 ms; examples <= 25 s; Conway stats <= 500 ms
  SUP-14: examples <= 10 s; dig/test <= 15 s

Usage:
  python scripts/bench.py --exe E:/digital-rs-target/release/digital-rs.exe \
      --out dist/bench.json
"""
from __future__ import annotations

import argparse
import concurrent.futures
import datetime as _dt
import io
import json
import os
import platform
import shutil
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

DEFAULT_EXAMPLES = r"D:/digital-ref/Digital-v0.31/Digital/examples"
DEFAULT_DIG_TEST = r"D:/digital-ref/Digital/src/test/resources/dig/test"
DEFAULT_LIB = r"D:/digital-ref/Digital-v0.31/Digital/lib"
DEFAULT_BASELINE_EXAMPLES = "docs/parity/tools/test_baseline.json"
DEFAULT_BASELINE_DIG_TEST = "docs/parity/tools/test_baseline_dig_test.json"

FULL_ADDER_REL = "combinatorial/FullAdder.dig"
CONWAY_REL = "sequential/conway/Conway.dig"

# Target values in milliseconds (docs/design/surpass.md §3).
TARGETS = {
    "full_adder": {"target_ms": 150, "source": "SUP-01"},
    "stats_conway": {"target_ms": 500, "source": "SUP-01"},
    "examples": {"target_ms": 25000, "source": "SUP-01"},
    "examples_sup14": {"target_ms": 10000, "source": "SUP-14"},
    "dig_test": {"target_ms": 15000, "source": "SUP-14"},
}


def _reconfigure_stdio() -> None:
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8", errors="replace")
        except Exception:
            pass


def _default_exe() -> str:
    env = os.environ.get("DIGITAL_RS_EXE")
    if env:
        return env
    candidates = [
        r"E:/digital-rs-target/release/digital-rs.exe",
        r"E:/digital-rs-target/debug/digital-rs.exe",
        "target/release/digital-rs.exe",
        "target/debug/digital-rs.exe",
    ]
    for c in candidates:
        if Path(c).is_file():
            return c
    return candidates[0]


def _child_env(lib: str) -> dict:
    env = os.environ.copy()
    if lib and Path(lib).is_dir():
        env["DIGITAL_RS_LIB"] = lib
    else:
        env.pop("DIGITAL_RS_LIB", None)
    return env


def _peak_working_set(proc: subprocess.Popen) -> int | None:
    """Peak working set (bytes) of a finished Windows child process."""
    if os.name != "nt":
        return None
    try:
        import ctypes
        import ctypes.wintypes as wt

        class ProcessMemoryCounters(ctypes.Structure):
            _fields_ = [
                ("cb", wt.DWORD),
                ("PageFaultCount", wt.DWORD),
                ("PeakWorkingSetSize", ctypes.c_size_t),
                ("WorkingSetSize", ctypes.c_size_t),
                ("QuotaPeakPagedPoolUsage", ctypes.c_size_t),
                ("QuotaPagedPoolUsage", ctypes.c_size_t),
                ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t),
                ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
                ("PagefileUsage", ctypes.c_size_t),
                ("PeakPagefileUsage", ctypes.c_size_t),
            ]

        psapi = ctypes.WinDLL("psapi", use_last_error=True)
        psapi.GetProcessMemoryInfo.argtypes = [
            wt.HANDLE,
            ctypes.POINTER(ProcessMemoryCounters),
            wt.DWORD,
        ]
        psapi.GetProcessMemoryInfo.restype = wt.BOOL
        counters = ProcessMemoryCounters()
        counters.cb = ctypes.sizeof(ProcessMemoryCounters)
        handle = int(proc._handle)  # type: ignore[attr-defined]
        if not psapi.GetProcessMemoryInfo(handle, ctypes.byref(counters), counters.cb):
            return None
        return int(counters.PeakWorkingSetSize)
    except Exception:
        return None


def _run(exe: str, args: list[str], cwd: str, env: dict, timeout: float) -> dict:
    start = time.perf_counter()
    peak = None
    try:
        proc = subprocess.Popen(
            [exe, *args],
            cwd=cwd,
            env=env,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        try:
            out_b, err_b = proc.communicate(timeout=timeout)
            code = proc.returncode
            timed_out = False
        except subprocess.TimeoutExpired:
            proc.kill()
            out_b, err_b = proc.communicate()
            code = 124
            timed_out = True
        elapsed_ms = (time.perf_counter() - start) * 1000.0
        peak = _peak_working_set(proc)
        out = out_b.decode("utf-8", errors="replace")
        err = err_b.decode("utf-8", errors="replace")
    except OSError as e:
        elapsed_ms = (time.perf_counter() - start) * 1000.0
        out = ""
        err = str(e)
        code = 127
        timed_out = False
    lines = [ln for ln in out.splitlines() if ln.strip()]
    return {
        "exit_code": code,
        "elapsed_ms": round(elapsed_ms, 2),
        "first_line": (lines[0] if lines else "")[:200],
        "timed_out": timed_out,
        "stderr": err.strip()[:200],
        "peak_working_set_bytes": peak,
    }


def _percentile(values: list[float], pct: float) -> float:
    if not values:
        return 0.0
    ordered = sorted(values)
    idx = max(0, min(len(ordered) - 1, int(round((pct / 100.0) * (len(ordered) - 1)))))
    return ordered[idx]


def _single_command(
    exe: str,
    args: list[str],
    cwd: str,
    env: dict,
    repeat: int,
    timeout: float,
    warmup: int = 1,
) -> dict:
    for _ in range(max(0, warmup)):
        _run(exe, args, cwd, env, timeout)
    runs = [_run(exe, args, cwd, env, timeout) for _ in range(repeat)]
    times = [r["elapsed_ms"] for r in runs]
    peaks = [
        r["peak_working_set_bytes"]
        for r in runs
        if r.get("peak_working_set_bytes") is not None
    ]
    return {
        "command": [exe, *args],
        "cwd": cwd,
        "warmup_runs": max(0, warmup),
        "runs_ms": times,
        "median_ms": round(statistics.median(times), 2),
        "p95_ms": round(_percentile(times, 95), 2),
        "min_ms": round(min(times), 2),
        "max_ms": round(max(times), 2),
        "exit_code": runs[-1]["exit_code"],
        "first_line": runs[-1]["first_line"],
        "timed_out": any(r["timed_out"] for r in runs),
        "peak_working_set_bytes": max(peaks) if peaks else None,
        "median_peak_working_set_bytes": (
            round(statistics.median(peaks)) if peaks else None
        ),
    }


def _load_baseline(path: str) -> dict | None:
    p = Path(path)
    if not p.is_file():
        return None
    try:
        return json.loads(p.read_text(encoding="utf-8"))
    except Exception:
        return None


def _discover_test_files(root: Path, baseline_path: str) -> tuple[list[str], dict | None]:
    """Returns relative paths of files with tests and the baseline rows (if any)."""
    baseline = _load_baseline(baseline_path)
    rows: dict[str, dict] = {}
    if baseline and isinstance(baseline.get("results"), list):
        for row in baseline["results"]:
            if row.get("has_test"):
                rows[row["path"]] = row
        if rows:
            return sorted(rows.keys()), baseline
    # Fallback: scan for <Testcase elements.
    found = []
    for p in sorted(root.rglob("*.dig")):
        try:
            text = p.read_text(encoding="utf-8", errors="ignore")
        except OSError:
            continue
        if "<Testcase" in text:
            found.append(p.relative_to(root).as_posix())
    return found, baseline


def _run_corpus(
    exe: str,
    root: Path,
    files: list[str],
    baseline: dict | None,
    lib: str,
    jobs: int,
    timeout: float,
) -> dict:
    env = _child_env(lib)
    expected_exit: dict[str, int | None] = {}
    expected_failed: set[str] = set()
    if baseline and isinstance(baseline.get("results"), list):
        for row in baseline["results"]:
            if row.get("has_test"):
                expected_exit[row["path"]] = row.get("exit_code")
                if row.get("status") == "failed":
                    expected_failed.add(row["path"])

    def one(rel: str) -> dict:
        res = _run(exe, ["CLI", "test", "-circ", rel], str(root), env, timeout)
        return {"path": rel, **res}

    start = time.perf_counter()
    if jobs <= 1:
        results = [one(rel) for rel in files]
    else:
        with concurrent.futures.ThreadPoolExecutor(max_workers=jobs) as pool:
            results = list(pool.map(one, files))
    wall_ms = (time.perf_counter() - start) * 1000.0

    passed = [r for r in results if r["exit_code"] == 0]
    failed = [r for r in results if r["exit_code"] != 0]
    mismatches = []
    for r in results:
        exp = expected_exit.get(r["path"])
        if exp is not None and r["exit_code"] != exp:
            mismatches.append(
                {
                    "path": r["path"],
                    "expected_exit": exp,
                    "actual_exit": r["exit_code"],
                    "first_line": r["first_line"],
                }
            )
    slowest = sorted(results, key=lambda r: r["elapsed_ms"], reverse=True)[:5]
    peaks = [
        r["peak_working_set_bytes"]
        for r in results
        if r.get("peak_working_set_bytes") is not None
    ]
    return {
        "root": str(root),
        "files": len(files),
        "passed": len(passed),
        "failed": len(failed),
        "expected_failures": len(expected_failed),
        "unexpected_failures": [
            {
                "path": r["path"],
                "exit_code": r["exit_code"],
                "first_line": r["first_line"],
            }
            for r in failed
            if r["path"] not in expected_failed
        ],
        "exit_code_mismatches": mismatches,
        "wall_ms": round(wall_ms, 2),
        "sum_file_ms": round(sum(r["elapsed_ms"] for r in results), 2),
        "jobs": jobs,
        "max_peak_working_set_bytes": max(peaks) if peaks else None,
        "median_peak_working_set_bytes": (
            round(statistics.median(peaks)) if peaks else None
        ),
        "slowest": [
            {
                "path": r["path"],
                "elapsed_ms": r["elapsed_ms"],
                "exit_code": r["exit_code"],
                "peak_working_set_bytes": r.get("peak_working_set_bytes"),
            }
            for r in slowest
        ],
    }


def _verdict(actual_ms: float, target_ms: float, source: str, exit_code: int = 0) -> dict:
    return {
        "actual_ms": round(actual_ms, 2),
        "target_ms": target_ms,
        "source": source,
        "met": bool(exit_code == 0 and actual_ms <= target_ms),
        "exit_code": exit_code,
    }


def main() -> int:
    _reconfigure_stdio()
    ap = argparse.ArgumentParser(description="Digital-RS wall-clock benchmarks (SUP-01/SUP-14)")
    ap.add_argument("--exe", default=_default_exe(), help="digital-rs executable")
    ap.add_argument("--examples", default=DEFAULT_EXAMPLES, help="v0.31 examples root")
    ap.add_argument("--dig-test", default=DEFAULT_DIG_TEST, help="master dig/test root")
    ap.add_argument("--lib", default=DEFAULT_LIB, help="bundled lib root (DIGITAL_RS_LIB)")
    ap.add_argument("--baseline-examples", default=DEFAULT_BASELINE_EXAMPLES)
    ap.add_argument("--baseline-dig-test", default=DEFAULT_BASELINE_DIG_TEST)
    ap.add_argument("--jobs", type=int, default=min(4, os.cpu_count() or 1))
    ap.add_argument("--repeat", type=int, default=5, help="repetitions for single-command benchmarks")
    ap.add_argument("--warmup", type=int, default=1, help="unmeasured warm-up runs before timing")
    ap.add_argument("--timeout", type=float, default=60.0, help="per-file timeout in seconds")
    ap.add_argument("--serial", action="store_true", help="also measure corpora with --jobs 1")
    ap.add_argument("--skip-svg", action="store_true", help="skip the SVG export benchmarks")
    ap.add_argument("--out", default="", help="write JSON to this path as well as stdout")
    args = ap.parse_args()

    exe = str(Path(args.exe))
    if not Path(exe).is_file():
        print(f"bench: executable not found: {exe}", file=sys.stderr)
        return 2
    examples = Path(args.examples)
    dig_test = Path(args.dig_test)
    if not examples.is_dir():
        print(f"bench: examples directory not found: {examples}", file=sys.stderr)
        return 2
    if not dig_test.is_dir():
        print(f"bench: dig/test directory not found: {dig_test}", file=sys.stderr)
        return 2

    env = _child_env(args.lib)
    exe_stat = Path(exe).stat()
    report: dict = {
        "generated_at": _dt.datetime.now(_dt.timezone.utc).isoformat(timespec="seconds"),
        "exe": exe,
        "exe_size_bytes": exe_stat.st_size,
        "exe_modified": _dt.datetime.fromtimestamp(
            exe_stat.st_mtime, _dt.timezone.utc
        ).isoformat(timespec="seconds"),
        "lib": args.lib if Path(args.lib).is_dir() else "",
        "jobs": args.jobs,
        "repeat": args.repeat,
        "warmup": args.warmup,
        "environment": {
            "platform": platform.platform(),
            "python": platform.python_version(),
            "cpu_count": os.cpu_count(),
        },
        "results": {},
        "targets": {},
    }

    # --- single-command benchmarks -----------------------------------------
    full_adder = _single_command(
        exe,
        ["CLI", "test", "-circ", FULL_ADDER_REL],
        str(examples),
        env,
        args.repeat,
        args.timeout,
        args.warmup,
    )
    report["results"]["full_adder"] = full_adder

    conway_path = examples / CONWAY_REL
    if conway_path.is_file():
        stats_conway = _single_command(
            exe,
            ["CLI", "stats", "-dig", CONWAY_REL],
            str(examples),
            env,
            args.repeat,
            args.timeout,
            args.warmup,
        )
    else:
        stats_conway = {
            "command": [exe, "CLI", "stats", "-dig", CONWAY_REL],
            "cwd": str(examples),
            "runs_ms": [],
            "median_ms": 0.0,
            "p95_ms": 0.0,
            "min_ms": 0.0,
            "max_ms": 0.0,
            "exit_code": 127,
            "first_line": f"missing {conway_path}",
            "timed_out": False,
        }
    report["results"]["stats_conway"] = stats_conway

    # --- additional CLI / SVG benchmarks -------------------------------------
    report["results"]["cli_startup"] = _single_command(
        exe,
        ["CLI"],
        str(examples),
        env,
        args.repeat,
        args.timeout,
        args.warmup,
    )
    report["results"]["cli_missing_file"] = _single_command(
        exe,
        ["CLI", "test", "-circ", "does_not_exist.dig"],
        str(examples),
        env,
        args.repeat,
        args.timeout,
        args.warmup,
    )
    report["results"]["stats_full_adder"] = _single_command(
        exe,
        ["CLI", "stats", "-dig", FULL_ADDER_REL],
        str(examples),
        env,
        args.repeat,
        args.timeout,
        args.warmup,
    )
    if (examples / "processor/ProcessorTest.dig").is_file():
        report["results"]["test_processor"] = _single_command(
            exe,
            ["CLI", "test", "-circ", "processor/ProcessorTest.dig"],
            str(examples),
            env,
            args.repeat,
            args.timeout,
            args.warmup,
        )

    svg_dir = None
    if not args.skip_svg:
        svg_dir = Path(tempfile.mkdtemp(prefix="digital_rs_bench_svg_"))
        fa_svg = svg_dir / "FullAdder.svg"
        svg_fa = _single_command(
            exe,
            ["CLI", "svg", "-dig", FULL_ADDER_REL, "-svg", str(fa_svg)],
            str(examples),
            env,
            args.repeat,
            args.timeout,
            args.warmup,
        )
        svg_fa["output_bytes"] = fa_svg.stat().st_size if fa_svg.is_file() else None
        report["results"]["svg_full_adder"] = svg_fa
        if conway_path.is_file():
            conway_svg = svg_dir / "Conway.svg"
            svg_conway = _single_command(
                exe,
                ["CLI", "svg", "-dig", CONWAY_REL, "-svg", str(conway_svg)],
                str(examples),
                env,
                args.repeat,
                args.timeout,
                args.warmup,
            )
            svg_conway["output_bytes"] = (
                conway_svg.stat().st_size if conway_svg.is_file() else None
            )
            report["results"]["svg_conway"] = svg_conway

    # --- corpus benchmarks ---------------------------------------------------
    # Warm up the executable once (file cache / AV scan) before timing corpora.
    if args.warmup > 0 and (examples / FULL_ADDER_REL).is_file():
        _run(exe, ["CLI", "test", "-circ", FULL_ADDER_REL], str(examples), env, args.timeout)
    ex_files, ex_baseline = _discover_test_files(examples, args.baseline_examples)
    dt_files, dt_baseline = _discover_test_files(dig_test, args.baseline_dig_test)

    examples_res = _run_corpus(
        exe, examples, ex_files, ex_baseline, args.lib, args.jobs, args.timeout
    )
    report["results"]["examples"] = examples_res
    dig_test_res = _run_corpus(
        exe, dig_test, dt_files, dt_baseline, args.lib, args.jobs, args.timeout
    )
    report["results"]["dig_test"] = dig_test_res

    if args.serial:
        report["results"]["examples_serial"] = _run_corpus(
            exe, examples, ex_files, ex_baseline, args.lib, 1, args.timeout
        )
        report["results"]["dig_test_serial"] = _run_corpus(
            exe, dig_test, dt_files, dt_baseline, args.lib, 1, args.timeout
        )
        report["parallel"] = {
            "jobs": args.jobs,
            "examples_speedup": round(
                report["results"]["examples_serial"]["wall_ms"]
                / max(examples_res["wall_ms"], 0.001),
                2,
            ),
            "dig_test_speedup": round(
                report["results"]["dig_test_serial"]["wall_ms"]
                / max(dig_test_res["wall_ms"], 0.001),
                2,
            ),
        }

    # --- target comparison ---------------------------------------------------
    targets = report["targets"]
    targets["full_adder"] = _verdict(
        full_adder["median_ms"], TARGETS["full_adder"]["target_ms"],
        TARGETS["full_adder"]["source"], full_adder["exit_code"],
    )
    targets["stats_conway"] = _verdict(
        stats_conway["median_ms"], TARGETS["stats_conway"]["target_ms"],
        TARGETS["stats_conway"]["source"], stats_conway["exit_code"],
    )
    targets["examples"] = _verdict(
        examples_res["wall_ms"], TARGETS["examples"]["target_ms"],
        TARGETS["examples"]["source"],
        0 if examples_res["unexpected_failures"] == [] else 1,
    )
    targets["examples_sup14"] = _verdict(
        examples_res["wall_ms"], TARGETS["examples_sup14"]["target_ms"],
        TARGETS["examples_sup14"]["source"],
        0 if examples_res["unexpected_failures"] == [] else 1,
    )
    targets["dig_test"] = _verdict(
        dig_test_res["wall_ms"], TARGETS["dig_test"]["target_ms"],
        TARGETS["dig_test"]["source"],
        0 if dig_test_res["unexpected_failures"] == [] else 1,
    )
    report["all_targets_met"] = all(t["met"] for t in targets.values())

    text = json.dumps(report, ensure_ascii=False, indent=2)
    print(text)
    if args.out:
        out_path = Path(args.out)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        out_path.write_text(text + "\n", encoding="utf-8", newline="\n")

    # Human-readable summary on stderr.
    print("\n=== Digital-RS benchmark summary ===", file=sys.stderr)
    print(
        f"exe: {exe} ({exe_stat.st_size / 1048576:.1f} MB, {report['exe_modified']})",
        file=sys.stderr,
    )
    print(
        f"FullAdder test : median {full_adder['median_ms']:.1f} ms "
        f"(p95 {full_adder['p95_ms']:.1f}, exit {full_adder['exit_code']}) "
        f"target <= {TARGETS['full_adder']['target_ms']} ms "
        f"[{'PASS' if targets['full_adder']['met'] else 'MISS'}]",
        file=sys.stderr,
    )
    print(
        f"Conway stats   : median {stats_conway['median_ms']:.1f} ms "
        f"(p95 {stats_conway['p95_ms']:.1f}, exit {stats_conway['exit_code']}) "
        f"target <= {TARGETS['stats_conway']['target_ms']} ms "
        f"[{'PASS' if targets['stats_conway']['met'] else 'MISS'}]"
        + (f" first line: {stats_conway['first_line']}" if stats_conway["exit_code"] != 0 else ""),
        file=sys.stderr,
    )
    print(
        f"examples ({examples_res['files']} files, jobs={args.jobs}): "
        f"wall {examples_res['wall_ms'] / 1000:.2f} s, passed {examples_res['passed']}, "
        f"failed {examples_res['failed']} (expected {examples_res['expected_failures']}), "
        f"targets <= 25 s SUP-01 [{'PASS' if targets['examples']['met'] else 'MISS'}], "
        f"<= 10 s SUP-14 [{'PASS' if targets['examples_sup14']['met'] else 'MISS'}]",
        file=sys.stderr,
    )
    print(
        f"dig/test ({dig_test_res['files']} files, jobs={args.jobs}): "
        f"wall {dig_test_res['wall_ms'] / 1000:.2f} s, passed {dig_test_res['passed']}, "
        f"failed {dig_test_res['failed']} (expected {dig_test_res['expected_failures']}), "
        f"target <= 15 s SUP-14 [{'PASS' if targets['dig_test']['met'] else 'MISS'}]",
        file=sys.stderr,
    )
    cli_startup = report["results"]["cli_startup"]
    print(
        f"CLI startup    : median {cli_startup['median_ms']:.1f} ms "
        f"(p95 {cli_startup['p95_ms']:.1f}, exit {cli_startup['exit_code']})",
        file=sys.stderr,
    )
    stats_fa = report["results"]["stats_full_adder"]
    print(
        f"FullAdder stats: median {stats_fa['median_ms']:.1f} ms "
        f"(p95 {stats_fa['p95_ms']:.1f}, exit {stats_fa['exit_code']})",
        file=sys.stderr,
    )
    if "svg_conway" in report["results"]:
        svg_c = report["results"]["svg_conway"]
        size_mb = (svg_c.get("output_bytes") or 0) / 1048576
        print(
            f"Conway SVG     : median {svg_c['median_ms']:.1f} ms "
            f"(p95 {svg_c['p95_ms']:.1f}, exit {svg_c['exit_code']}, {size_mb:.2f} MB)",
            file=sys.stderr,
        )
    if "parallel" in report:
        par = report["parallel"]
        print(
            f"parallel speedup (jobs={par['jobs']} vs serial): "
            f"examples x{par['examples_speedup']}, dig/test x{par['dig_test_speedup']}",
            file=sys.stderr,
        )
    if svg_dir is not None:
        shutil.rmtree(svg_dir, ignore_errors=True)
    return 0


if __name__ == "__main__":
    sys.exit(main())
