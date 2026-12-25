#!/usr/bin/env python3
"""SUP-07/08 crash-injection and corrupt-config verification.

For each iteration the script starts a child process that repeatedly saves a
document (SUP-07, `SchematicDocument::save_as`) or a config file (SUP-08,
`digital_ui::config::save_to`) through the production atomic-write path, kills
it mid-write with `TerminateProcess` (`Popen.kill()`), and verifies that the
target file is byte-identical to either the old or the new complete version
(never a partial file). It also runs the 20+ corrupt-config sample test.

Usage:
    python scripts/sup_kill_test.py                      # 200 kills per mode
    python scripts/sup_kill_test.py --iterations 1000    # full SUP target
    python scripts/sup_kill_test.py --mode doc --iterations 50
    python scripts/sup_kill_test.py --skip-config-tests
"""

from __future__ import annotations

import argparse
import json
import os
import random
import shutil
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def cargo_env(target_dir: str | None) -> dict[str, str]:
    env = os.environ.copy()
    cargo_bin = Path.home() / ".cargo" / "bin"
    env["PATH"] = str(cargo_bin) + os.pathsep + env.get("PATH", "")
    if target_dir:
        env["CARGO_TARGET_DIR"] = target_dir
    return env


def find_test_exe(args: argparse.Namespace, env: dict[str, str]) -> Path:
    if args.exe:
        exe = Path(args.exe)
        if not exe.is_file():
            raise SystemExit(f"test executable not found: {exe}")
        return exe
    cmd = [
        "cargo",
        "test",
        "-p",
        "digital-rs",
        "--test",
        "sup_bench",
        "--no-run",
        "--message-format=json",
    ]
    proc = subprocess.run(
        cmd,
        cwd=ROOT,
        env=env,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if proc.returncode != 0:
        sys.stderr.write(proc.stderr)
        raise SystemExit("failed to build the sup_bench test binary")
    exe = None
    for line in proc.stdout.splitlines():
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            msg = json.loads(line)
        except json.JSONDecodeError:
            continue
        if (
            msg.get("reason") == "compiler-artifact"
            and msg.get("target", {}).get("name") == "sup_bench"
            and msg.get("executable")
        ):
            exe = msg["executable"]
    if not exe:
        raise SystemExit("could not locate the sup_bench test executable")
    return Path(exe)


def cleanup_work_files(work_dir: Path, mode: str) -> int:
    """Removes crash leftovers for `mode` and returns how many were found."""
    leftovers = 0
    prefix = f"{mode}."
    for path in work_dir.iterdir():
        if (
            path.is_file()
            and path.name.startswith(prefix)
            and ".tmp" in path.name
        ):
            leftovers += 1
            try:
                path.unlink()
            except OSError:
                pass
    for name in (
        f"{mode}.dat",
        f"{mode}.a",
        f"{mode}.b",
        f"{mode}.ready",
    ):
        try:
            (work_dir / name).unlink()
        except FileNotFoundError:
            pass
    return leftovers


def wait_for_ready(proc: subprocess.Popen, ready: Path, timeout: float = 15.0) -> bool:
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if ready.exists():
            return True
        if proc.poll() is not None:
            return False
        time.sleep(0.002)
    return ready.exists()


def validate_target(mode: str, data: bytes) -> str | None:
    """Independent well-formedness check; returns an error string or None."""
    try:
        if mode == "doc":
            ET.fromstring(data)
        else:
            json.loads(data.decode("utf-8"))
    except Exception as exc:  # noqa: BLE001 - report any parse failure
        return f"{type(exc).__name__}: {exc}"
    return None


def run_iteration(
    exe: Path,
    mode: str,
    work_dir: Path,
    rng: random.Random,
    max_delay: float,
    iteration: int,
) -> dict:
    cleanup_work_files(work_dir, mode)
    target = work_dir / f"{mode}.dat"
    expected_a = work_dir / f"{mode}.a"
    expected_b = work_dir / f"{mode}.b"
    ready = work_dir / f"{mode}.ready"

    env = os.environ.copy()
    env["DIGITAL_RS_KILL_MODE"] = mode
    env["DIGITAL_RS_KILL_TARGET"] = str(target)
    env["DIGITAL_RS_KILL_EXPECTED_A"] = str(expected_a)
    env["DIGITAL_RS_KILL_EXPECTED_B"] = str(expected_b)
    env["DIGITAL_RS_KILL_READY"] = str(ready)

    proc = subprocess.Popen(
        [str(exe), "--exact", "kill_writer_child", "--nocapture"],
        cwd=str(work_dir),
        env=env,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    try:
        if not wait_for_ready(proc, ready):
            code = proc.poll()
            raise RuntimeError(
                f"writer did not become ready (exit code {code})"
            )
        delay = rng.uniform(0.0, max_delay)
        time.sleep(delay)
        proc.kill()
        try:
            proc.wait(timeout=10)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait(timeout=10)
    finally:
        if proc.poll() is None:
            proc.kill()
            proc.wait(timeout=10)

    data = target.read_bytes()
    a = expected_a.read_bytes()
    b = expected_b.read_bytes()
    if data == a:
        outcome = "old"
    elif data == b:
        outcome = "new"
    else:
        outcome = "corrupt"
        corrupt_copy = work_dir / f"corrupt-{mode}-{iteration}.dat"
        corrupt_copy.write_bytes(data)
        first_diff = next(
            (i for i, (x, y) in enumerate(zip(data, a)) if x != y),
            min(len(data), len(a)),
        )
        return {
            "outcome": outcome,
            "delay_ms": delay * 1000.0,
            "size": len(data),
            "expected_sizes": [len(a), len(b)],
            "first_diff": first_diff,
            "parse_error": validate_target(mode, data),
            "corrupt_copy": str(corrupt_copy),
        }

    parse_error = validate_target(mode, data)
    if parse_error is not None:
        outcome = "corrupt"
    return {
        "outcome": outcome,
        "delay_ms": delay * 1000.0,
        "size": len(data),
        "expected_sizes": [len(a), len(b)],
        "parse_error": parse_error,
    }


def run_config_sample_test(exe: Path, env: dict[str, str]) -> tuple[bool, str]:
    proc = subprocess.run(
        [
            str(exe),
            "--exact",
            "corrupt_config_samples_do_not_panic_and_report",
            "--nocapture",
        ],
        cwd=ROOT,
        env=env,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    output = (proc.stdout + proc.stderr).strip()
    summary = ""
    for line in output.splitlines():
        if "SUP-08 corrupt config samples" in line:
            summary = line.strip()
    return proc.returncode == 0, summary or output[-400:]


def run_ui_config_tests(env: dict[str, str]) -> tuple[bool, str]:
    proc = subprocess.run(
        ["cargo", "test", "-p", "digital-ui", "config::tests"],
        cwd=ROOT,
        env=env,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    output = (proc.stdout + proc.stderr).strip()
    summary = ""
    for line in output.splitlines():
        if line.startswith("test result:"):
            summary = line.strip()
    return proc.returncode == 0, summary or output[-400:]


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--iterations",
        type=int,
        default=200,
        help="kill iterations per mode (default 200; use 1000 for the SUP target)",
    )
    parser.add_argument(
        "--mode",
        choices=("both", "doc", "config"),
        default="both",
        help="which atomic writer to kill (default both)",
    )
    parser.add_argument("--exe", help="path to the sup_bench test executable")
    parser.add_argument(
        "--target-dir",
        default=os.environ.get("CARGO_TARGET_DIR", "E:/digital-rs-target"),
        help="CARGO_TARGET_DIR used when building the test binary",
    )
    parser.add_argument("--work-dir", help="directory for target/expected files")
    parser.add_argument(
        "--max-delay",
        type=float,
        default=0.05,
        help="maximum random delay in seconds before killing the writer",
    )
    parser.add_argument("--seed", type=int, default=0, help="RNG seed")
    parser.add_argument(
        "--skip-config-tests",
        action="store_true",
        help="skip the 20+ corrupt config sample test",
    )
    parser.add_argument(
        "--skip-ui-config-tests",
        action="store_true",
        help="skip `cargo test -p digital-ui config::tests`",
    )
    parser.add_argument(
        "--keep",
        action="store_true",
        help="keep the temporary work directory",
    )
    args = parser.parse_args()

    env = cargo_env(args.target_dir)
    exe = find_test_exe(args, env)
    print(f"sup_bench test executable: {exe}")

    if args.work_dir:
        work_dir = Path(args.work_dir)
        work_dir.mkdir(parents=True, exist_ok=True)
        cleanup = False
    else:
        work_dir = Path(tempfile.mkdtemp(prefix="digital-rs-sup-kill-"))
        cleanup = not args.keep

    modes = ["doc", "config"] if args.mode == "both" else [args.mode]
    rng = random.Random(args.seed)
    results: dict[str, dict] = {}
    total_corrupt = 0
    total_leftovers = 0
    started = time.monotonic()
    try:
        for mode in modes:
            counts = {"old": 0, "new": 0, "corrupt": 0}
            corrupt_details: list[dict] = []
            leftovers = 0
            mode_start = time.monotonic()
            for i in range(args.iterations):
                try:
                    res = run_iteration(
                        exe, mode, work_dir, rng, args.max_delay, i
                    )
                except Exception as exc:  # noqa: BLE001
                    counts["corrupt"] += 1
                    corrupt_details.append({"iteration": i, "error": str(exc)})
                    print(f"[{mode}] iteration {i}: ERROR {exc}", flush=True)
                    continue
                counts[res["outcome"]] += 1
                if res["outcome"] == "corrupt":
                    corrupt_details.append({"iteration": i, **res})
                    print(
                        f"[{mode}] iteration {i}: CORRUPT size={res['size']} "
                        f"expected={res['expected_sizes']} "
                        f"parse_error={res.get('parse_error')}",
                        flush=True,
                    )
                leftovers += cleanup_work_files(work_dir, mode)
                if (i + 1) % 25 == 0:
                    print(
                        f"[{mode}] {i + 1}/{args.iterations}: "
                        f"old={counts['old']} new={counts['new']} "
                        f"corrupt={counts['corrupt']}",
                        flush=True,
                    )
            elapsed = time.monotonic() - mode_start
            total_corrupt += counts["corrupt"]
            total_leftovers += leftovers
            results[mode] = {
                "iterations": args.iterations,
                "old": counts["old"],
                "new": counts["new"],
                "corrupt": counts["corrupt"],
                "temp_leftovers": leftovers,
                "elapsed_s": round(elapsed, 3),
                "corrupt_details": corrupt_details,
            }
            print(
                f"[{mode}] done: {args.iterations} kills, old={counts['old']} "
                f"new={counts['new']} corrupt={counts['corrupt']} "
                f"temp_leftovers={leftovers} in {elapsed:.1f}s",
                flush=True,
            )

        config_results: dict[str, dict] = {}
        if not args.skip_config_tests:
            ok, summary = run_config_sample_test(exe, env)
            config_results["corrupt_samples"] = {"ok": ok, "summary": summary}
            print(f"corrupt config samples: {'PASS' if ok else 'FAIL'} - {summary}")
        if not args.skip_ui_config_tests:
            ok, summary = run_ui_config_tests(env)
            config_results["ui_config_tests"] = {"ok": ok, "summary": summary}
            print(f"digital-ui config::tests: {'PASS' if ok else 'FAIL'} - {summary}")
    finally:
        if cleanup:
            shutil.rmtree(work_dir, ignore_errors=True)

    elapsed = time.monotonic() - started
    config_ok = all(item["ok"] for item in config_results.values())
    summary = {
        "iterations_per_mode": args.iterations,
        "modes": modes,
        "results": results,
        "total_corrupt": total_corrupt,
        "total_temp_leftovers": total_leftovers,
        "config_tests": config_results,
        "elapsed_s": round(elapsed, 3),
        "pass": total_corrupt == 0 and config_ok,
    }
    print(json.dumps(summary, ensure_ascii=False, indent=2))
    return 0 if summary["pass"] else 1


if __name__ == "__main__":
    sys.exit(main())
