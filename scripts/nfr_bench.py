#!/usr/bin/env python3
"""NFR benchmarks for the release Digital-RS executable (round 5 / S29).

Measures the headless CLI paths that back the SUP-01 / SUP-06 / SUP-16 NFR
targets:

  * `CLI` (no subcommand, prints help)          -- headless CLI startup
  * `CLI test -circ combinatorial/FullAdder.dig` -- SUP-01 target <= 150 ms
  * `CLI svg -dig sequential/conway/Conway.dig`  -- large-circuit SVG export
  * `CLI stats -dig sequential/conway/Conway.dig`-- SUP-01 target <= 500 ms

Every run records wall-clock time (median / p95 / min / max) and the Windows
peak working set (`GetProcessMemoryInfo`). The JSON report is written to
`E:/digital-rs-target/nfr_bench.json` by default (and printed to stdout).

GUI first-window timing is **off by default**. Pass `--gui` to launch the
release executable without arguments and poll `MainWindowHandle` through
PowerShell; this is an approximate "window created" time (it does not prove
the first frame is painted or interactive) and the process is killed right
after the measurement. Never run `--gui` in CI / unattended runs.

Usage:
  python scripts/nfr_bench.py \
      --exe E:/digital-rs-target/release/digital-rs.exe \
      --out E:/digital-rs-target/nfr_bench.json
"""
from __future__ import annotations

import argparse
import datetime as _dt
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

DEFAULT_EXE = r"E:/digital-rs-target/release/digital-rs.exe"
DEFAULT_EXAMPLES = r"D:/digital-ref/Digital-v0.31/Digital/examples"
DEFAULT_LIB = r"D:/digital-ref/Digital-v0.31/Digital/lib"
DEFAULT_OUT = r"E:/digital-rs-target/nfr_bench.json"

FULL_ADDER_REL = "combinatorial/FullAdder.dig"
CONWAY_REL = "sequential/conway/Conway.dig"

# Target values in milliseconds (docs/design/surpass.md §3).
TARGETS = {
    "full_adder_test": {"target_ms": 150, "source": "SUP-01"},
    "conway_stats": {"target_ms": 500, "source": "SUP-01"},
}

# Java v0.31 baselines from docs/design/surpass.md §2.1 (informational only).
JAVA_BASELINE_MS = {
    "cli_startup": 612.0,
    "full_adder_test": 1997.0,
    "conway_stats": 2358.0,
    "conway_svg": 3056.0,
}


def _reconfigure_stdio() -> None:
    for stream in (sys.stdout, sys.stderr):
        try:
            stream.reconfigure(encoding="utf-8", errors="replace")
        except Exception:
            pass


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


def _verdict(actual_ms: float, target_ms: float, source: str, exit_code: int = 0) -> dict:
    return {
        "actual_ms": round(actual_ms, 2),
        "target_ms": target_ms,
        "source": source,
        "met": bool(exit_code == 0 and actual_ms <= target_ms),
        "exit_code": exit_code,
    }


def _git_head(cwd: str) -> str:
    try:
        out = subprocess.check_output(
            ["git", "rev-parse", "--short", "HEAD"],
            cwd=cwd,
            stderr=subprocess.DEVNULL,
            timeout=5,
        )
        return out.decode("utf-8", errors="replace").strip()
    except Exception:
        return ""


def _measure_gui_first_window(
    exe: str, cwd: str, env: dict, timeout: float, repeat: int
) -> dict:
    """Optional GUI first-window measurement via PowerShell MainWindowHandle.

    Approximate: `MainWindowHandle` becomes non-zero once the top-level window
    exists, before the first frame is necessarily painted. The elapsed value
    is computed from the process start time to the first non-zero handle.
    """
    if os.name != "nt":
        return {"enabled": True, "error": "GUI measurement requires Windows"}
    runs = []
    for _ in range(max(1, repeat)):
        try:
            proc = subprocess.Popen(
                [exe],
                cwd=cwd,
                env=env,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
        except OSError as e:
            return {"enabled": True, "error": str(e)}
        script = (
            f"$p = Get-Process -Id {proc.pid} -ErrorAction SilentlyContinue; "
            f"$sw = [Diagnostics.Stopwatch]::StartNew(); "
            f"while ($sw.ElapsedMilliseconds -lt {int(timeout * 1000)}) {{ "
            f"$p = Get-Process -Id {proc.pid} -ErrorAction SilentlyContinue; "
            f"if ($null -eq $p) {{ break }}; "
            f"if ($p.MainWindowHandle -ne 0) {{ "
            f"$ms = [int]((Get-Date) - $p.StartTime).TotalMilliseconds; "
            f"Write-Output $ms; exit 0 }}; "
            f"Start-Sleep -Milliseconds 10 }}; "
            f"Write-Output -1; exit 1"
        )
        start = time.perf_counter()
        try:
            res = subprocess.run(
                ["powershell", "-NoProfile", "-NonInteractive", "-Command", script],
                capture_output=True,
                text=True,
                timeout=timeout + 15,
            )
            wall_ms = (time.perf_counter() - start) * 1000.0
            text = (res.stdout or "").strip().splitlines()
            detected_ms = int(text[-1]) if text and text[-1].lstrip("-").isdigit() else -1
            peak = _peak_working_set(proc)
            runs.append(
                {
                    "detected": detected_ms >= 0,
                    "first_window_ms": detected_ms if detected_ms >= 0 else None,
                    "wall_ms": round(wall_ms, 2),
                    "peak_working_set_bytes": peak,
                }
            )
        except Exception as e:
            runs.append({"detected": False, "error": str(e)})
        finally:
            try:
                proc.kill()
                proc.wait(timeout=5)
            except Exception:
                pass
    detected = [r["first_window_ms"] for r in runs if r.get("detected")]
    return {
        "enabled": True,
        "note": (
            "Approximate: MainWindowHandle != 0 means the top-level window "
            "exists; it does not prove the first frame is painted/interactive."
        ),
        "runs": runs,
        "median_first_window_ms": (
            round(statistics.median(detected), 2) if detected else None
        ),
    }


def main() -> int:
    _reconfigure_stdio()
    ap = argparse.ArgumentParser(
        description="Digital-RS NFR benchmarks (release exe CLI + optional GUI first-window)"
    )
    ap.add_argument("--exe", default=DEFAULT_EXE, help="release digital-rs executable")
    ap.add_argument("--examples", default=DEFAULT_EXAMPLES, help="v0.31 examples root")
    ap.add_argument("--lib", default=DEFAULT_LIB, help="bundled lib root (DIGITAL_RS_LIB)")
    ap.add_argument("--out", default=DEFAULT_OUT, help="JSON output path")
    ap.add_argument("--repeat", type=int, default=5, help="timed repetitions per command")
    ap.add_argument("--warmup", type=int, default=1, help="unmeasured warm-up runs")
    ap.add_argument("--timeout", type=float, default=120.0, help="per-run timeout (s)")
    ap.add_argument(
        "--gui",
        action="store_true",
        help="also measure GUI first-window time (PowerShell MainWindowHandle; off by default)",
    )
    ap.add_argument("--gui-timeout", type=float, default=20.0, help="GUI poll timeout (s)")
    ap.add_argument("--gui-repeat", type=int, default=1, help="GUI measurement repetitions")
    args = ap.parse_args()

    exe = str(Path(args.exe))
    if not Path(exe).is_file():
        print(f"nfr_bench: executable not found: {exe}", file=sys.stderr)
        return 2
    examples = Path(args.examples)
    if not examples.is_dir():
        print(f"nfr_bench: examples directory not found: {examples}", file=sys.stderr)
        return 2
    conway_path = examples / CONWAY_REL
    if not conway_path.is_file():
        print(f"nfr_bench: Conway.dig not found: {conway_path}", file=sys.stderr)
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
        "git_head": _git_head(str(Path(__file__).resolve().parent.parent)),
        "lib": args.lib if Path(args.lib).is_dir() else "",
        "repeat": args.repeat,
        "warmup": args.warmup,
        "environment": {
            "platform": platform.platform(),
            "python": platform.python_version(),
            "cpu_count": os.cpu_count(),
        },
        "results": {},
        "targets": {},
        "java_baseline_ms": JAVA_BASELINE_MS,
    }

    # 1. Headless CLI startup (no subcommand -> help text, exit 100).
    report["results"]["cli_startup"] = _single_command(
        exe, ["CLI"], str(examples), env, args.repeat, args.timeout, args.warmup
    )

    # 2. FullAdder test (SUP-01 <= 150 ms).
    report["results"]["full_adder_test"] = _single_command(
        exe,
        ["CLI", "test", "-circ", FULL_ADDER_REL],
        str(examples),
        env,
        args.repeat,
        args.timeout,
        args.warmup,
    )

    # 3. Conway SVG export (large circuit; temp output cleaned up).
    svg_dir = Path(tempfile.mkdtemp(prefix="digital_rs_nfr_svg_"))
    try:
        svg_path = svg_dir / "Conway.svg"
        svg = _single_command(
            exe,
            ["CLI", "svg", "-dig", CONWAY_REL, "-svg", str(svg_path)],
            str(examples),
            env,
            args.repeat,
            args.timeout,
            args.warmup,
        )
        svg["output_bytes"] = svg_path.stat().st_size if svg_path.is_file() else None
        report["results"]["conway_svg"] = svg
    finally:
        shutil.rmtree(svg_dir, ignore_errors=True)

    # 4. Conway stats (SUP-01 <= 500 ms).
    report["results"]["conway_stats"] = _single_command(
        exe,
        ["CLI", "stats", "-dig", CONWAY_REL],
        str(examples),
        env,
        args.repeat,
        args.timeout,
        args.warmup,
    )

    # Target verdicts.
    fa = report["results"]["full_adder_test"]
    cs = report["results"]["conway_stats"]
    report["targets"]["full_adder_test"] = _verdict(
        fa["median_ms"], TARGETS["full_adder_test"]["target_ms"],
        TARGETS["full_adder_test"]["source"], fa["exit_code"],
    )
    report["targets"]["conway_stats"] = _verdict(
        cs["median_ms"], TARGETS["conway_stats"]["target_ms"],
        TARGETS["conway_stats"]["source"], cs["exit_code"],
    )
    report["all_targets_met"] = all(t["met"] for t in report["targets"].values())

    # Optional GUI first-window measurement (never run by default).
    if args.gui:
        report["gui"] = _measure_gui_first_window(
            exe, str(examples), env, args.gui_timeout, args.gui_repeat
        )
    else:
        report["gui"] = {
            "enabled": False,
            "note": "GUI measurement skipped (pass --gui to enable; off by default).",
        }

    text = json.dumps(report, ensure_ascii=False, indent=2)
    print(text)
    out_path = Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(text + "\n", encoding="utf-8", newline="\n")

    # Human-readable summary on stderr.
    def _mb(value: int | None) -> str:
        return f"{value / 1048576:.1f} MB" if value else "n/a"

    print("\n=== Digital-RS NFR benchmark summary ===", file=sys.stderr)
    print(
        f"exe: {exe} ({exe_stat.st_size / 1048576:.1f} MB, {report['exe_modified']}, "
        f"git {report['git_head'] or '?'})",
        file=sys.stderr,
    )
    for key in ("cli_startup", "full_adder_test", "conway_svg", "conway_stats"):
        r = report["results"][key]
        extra = ""
        if key == "conway_svg" and r.get("output_bytes"):
            extra = f", output {r['output_bytes'] / 1048576:.2f} MB"
        verdict = ""
        if key in report["targets"]:
            t = report["targets"][key]
            verdict = (
                f" target <= {t['target_ms']} ms [{'PASS' if t['met'] else 'MISS'}]"
            )
        print(
            f"{key:16s}: median {r['median_ms']:8.1f} ms "
            f"(p95 {r['p95_ms']:8.1f}, exit {r['exit_code']}, "
            f"peak {_mb(r.get('peak_working_set_bytes'))}{extra}){verdict}",
            file=sys.stderr,
        )
    if args.gui:
        gui = report["gui"]
        print(
            f"gui first window: median {gui.get('median_first_window_ms')} ms "
            f"(approximate MainWindowHandle detection)",
            file=sys.stderr,
        )
    print(f"JSON written to {out_path}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
