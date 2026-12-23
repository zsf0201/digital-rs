"""Differential probe for the CLI sub-commands `svg`, `stats` and `run`.

Runs the Rust binary and the Java v0.31 oracle side by side and compares
argv/exit codes/stdout/artefacts.  Produces a JSON snapshot used by the
parity docs.

Usage:
  python scripts/check_cli_commands.py \
      --exe E:/digital-rs-target/debug/digital-rs.exe \
      --jar D:/digital-ref/Digital-v0.31/Digital/Digital.jar \
      --examples D:/digital-ref/Digital-v0.31/Digital/examples \
      --lib D:/digital-ref/Digital-v0.31/Digital/lib \
      --out docs/parity/tools/m1_cli_commands_progress.json
"""
import argparse
import collections
import concurrent.futures
import difflib
import glob
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time

ZH_HEADER = "组件,输入,位,地址位,数量"
EN_HEADER = "Component,Inputs,Bits,Addr. Bits,Number"

ERROR_ZH_TO_EN = {
    "运行电路时出错！": "Error running the circuit!",
    "电路中没有运行的时钟！": "No running clock found in circuit!",
    "仅允许存在一个高频时钟组件。": "Only one clock component with high frequency is allowed.",
    "创建 SVG 文件遇到错误！": "Error while creating the SVG file!",
    "创建统计文件时出错！": "Error while creating the stats file!",
    "读取电路时出错！": "Error while reading the circuit!",
    "写文件 ": "Error writing file ",
    " 时发生错误。": ".",
    "文件不存在: ": "File not found: ",
}


def run_proc(cmd, cwd=None, env=None, timeout=60.0):
    t0 = time.time()
    try:
        p = subprocess.run(
            cmd, cwd=cwd, env=env, capture_output=True, timeout=timeout
        )
        return {
            "status": "exit",
            "code": p.returncode,
            "stdout": p.stdout.decode("utf-8", errors="replace"),
            "stderr": p.stderr.decode("utf-8", errors="replace"),
            "elapsed": round(time.time() - t0, 3),
        }
    except subprocess.TimeoutExpired as e:
        return {
            "status": "timeout",
            "code": None,
            "stdout": (e.stdout or b"").decode("utf-8", errors="replace"),
            "stderr": (e.stderr or b"").decode("utf-8", errors="replace"),
            "elapsed": round(time.time() - t0, 3),
        }


def java_env():
    env = os.environ.copy()
    env["JAVA_TOOL_OPTIONS"] = "-Dstdout.encoding=UTF-8 -Dstderr.encoding=UTF-8"
    return env


def rust_env(lib):
    env = os.environ.copy()
    if lib:
        env["DIGITAL_RS_LIB"] = lib
    return env


def norm_svg(text):
    lines = [
        l.rstrip("\r")
        for l in text.splitlines()
        if not l.startswith("<!-- created")
    ]
    try:
        start = lines.index('<g stroke-linecap="square">') + 1
        end = start
        while end < len(lines) and not lines[end].startswith("<g"):
            end += 1
        # Java's GraphicLineCollector iterates a HashMap<Style,...> keyed by
        # identity hashes, so merged line paths appear in a JVM-dependent order.
        lines[start:end] = sorted(lines[start:end])
    except ValueError:
        pass
    return lines


def first_diff_lines(a, b, limit=3):
    diffs = []
    for line in difflib.unified_diff(a, b, lineterm="", n=0):
        if line.startswith(("---", "+++", "@@")):
            continue
        diffs.append(line[:220])
        if len(diffs) >= limit:
            break
    return diffs


def norm_stats(text):
    lines = [l.rstrip("\r") for l in text.replace("\r\n", "\n").replace("\r", "\n").strip().split("\n")]
    if lines and lines[0] in (ZH_HEADER, EN_HEADER):
        lines[0] = "HDR"
    return lines


def norm_error(text):
    lines = []
    for l in text.replace("\r\n", "\n").replace("\r", "\n").split("\n"):
        s = l.strip()
        if not s:
            continue
        for zh, en in ERROR_ZH_TO_EN.items():
            s = s.replace(zh, en)
        s = s.replace("(系统找不到指定的文件。)", "(FILE_NOT_FOUND)")
        s = s.replace("(The system cannot find the file specified)", "(FILE_NOT_FOUND)")
        lines.append(s)
        if len(lines) >= 2:
            break
    return lines


def make_circuit(body):
    return (
        '<?xml version="1.0" encoding="utf-8"?>\n'
        "<circuit><version>1</version><attributes/>"
        f"<visualElements>{body}</visualElements><wires/></circuit>\n"
    )


def clock_xml(real_time, freq):
    attrs = ""
    if real_time:
        attrs += "<entry><string>runRealTime</string><boolean>true</boolean></entry>"
    attrs += f"<entry><string>Frequency</string><int>{freq}</int></entry>"
    return (
        "<visualElement><elementName>Clock</elementName>"
        f"<elementAttributes>{attrs}</elementAttributes>"
        '<pos x="0" y="0"/></visualElement>'
    )


def check_svg(args, workdir):
    cases = []
    ex_root = args.examples
    corpus = sorted(glob.glob(os.path.join(ex_root, "combinatorial", "*.dig")))
    svg_dir = os.path.join(workdir, "svg")
    os.makedirs(svg_dir, exist_ok=True)

    def one(rel, flags, tag):
        src = os.path.join(ex_root, rel)
        jout = os.path.join(svg_dir, f"{tag}_j.svg")
        rout = os.path.join(svg_dir, f"{tag}_r.svg")
        for p in (jout, rout):
            if os.path.exists(p):
                os.remove(p)
        jcmd = ["java", "-cp", args.jar, "CLI", "svg", "-dig", src, "-svg", jout] + flags
        rcmd = [args.exe, "CLI", "svg", "-dig", src, "-svg", rout] + flags
        j = run_proc(jcmd, env=java_env(), timeout=args.timeout)
        r = run_proc(rcmd, env=rust_env(args.lib), timeout=args.timeout)
        jtxt = open(jout, encoding="utf-8").read() if os.path.exists(jout) else None
        rtxt = open(rout, encoding="utf-8").read() if os.path.exists(rout) else None
        ok = (
            j["code"] == r["code"]
            and jtxt is not None
            and rtxt is not None
            and norm_svg(jtxt) == norm_svg(rtxt)
        )
        row = {
            "path": rel,
            "flags": flags,
            "java_exit": j["code"],
            "rust_exit": r["code"],
            "match": bool(ok),
        }
        if not ok:
            if jtxt is None or rtxt is None:
                row["first_diff"] = [
                    f"missing artefact: java={jtxt is not None} rust={rtxt is not None}"
                ]
            else:
                row["first_diff"] = first_diff_lines(norm_svg(jtxt), norm_svg(rtxt))
        return row

    for i, src in enumerate(corpus):
        rel = os.path.relpath(src, ex_root).replace("\\", "/")
        cases.append(one(rel, [], f"default_{i}"))

    flag_cases = []
    flag_files = [
        "combinatorial/FullAdder.dig",
        "combinatorial/Adder8bit.dig",
        "combinatorial/CompRC.dig",
    ]
    flags = [
        "-ieee",
        "-LaTeX",
        "-pinsInMathMode",
        "-highContrast",
        "-monochrome",
        "-noShapeFilling",
        "-smallIO",
        "-noPinMarker",
        "-thinnerLines",
        "-hideTest",
    ]
    for fi, flag in enumerate(flags):
        for rel in flag_files:
            row = one(rel, [flag], f"flag{fi}_{os.path.basename(rel)}")
            row["flag"] = flag
            flag_cases.append(row)

    # Default output name: `-svg` omitted -> `<dig>.svg`.
    default_cases = []
    def_dir = os.path.join(workdir, "svg_default")
    os.makedirs(def_dir, exist_ok=True)
    src = os.path.join(ex_root, "combinatorial", "FullAdder.dig")
    for side in ("j", "r"):
        d = os.path.join(def_dir, side)
        os.makedirs(d, exist_ok=True)
        shutil.copyfile(src, os.path.join(d, "FullAdder.dig"))
        cmd = (
            ["java", "-cp", args.jar, "CLI", "svg", "-dig", "FullAdder.dig"]
            if side == "j"
            else [args.exe, "CLI", "svg", "-dig", "FullAdder.dig"]
        )
        res = run_proc(cmd, cwd=d, env=java_env() if side == "j" else rust_env(args.lib),
                       timeout=args.timeout)
        out_path = os.path.join(d, "FullAdder.dig.svg")
        txt = open(out_path, encoding="utf-8").read() if os.path.exists(out_path) else None
        default_cases.append((res, txt))
    (jres, jtxt), (rres, rtxt) = default_cases
    default_ok = (
        jres["code"] == rres["code"]
        and jtxt is not None
        and rtxt is not None
        and norm_svg(jtxt) == norm_svg(rtxt)
    )
    default_case = {
        "case": "default_output_name",
        "expected_file": "FullAdder.dig.svg",
        "java_exit": jres["code"],
        "rust_exit": rres["code"],
        "match": bool(default_ok),
    }
    if not default_ok and jtxt is not None and rtxt is not None:
        default_case["first_diff"] = first_diff_lines(norm_svg(jtxt), norm_svg(rtxt))

    # Error case: output path is an existing directory.
    # Java deletes the target directory when writing fails, so give both
    # sides their own existing directory as output path.
    err_dir_j = os.path.join(workdir, "svg_err_j")
    err_dir_r = os.path.join(workdir, "svg_err_r")
    os.makedirs(err_dir_j, exist_ok=True)
    os.makedirs(err_dir_r, exist_ok=True)
    jerr = run_proc(
        ["java", "-cp", args.jar, "CLI", "svg", "-dig", src, "-svg", err_dir_j],
        env=java_env(), timeout=args.timeout,
    )
    rerr = run_proc(
        [args.exe, "CLI", "svg", "-dig", src, "-svg", err_dir_r],
        env=rust_env(args.lib), timeout=args.timeout,
    )
    jmsg, rmsg = norm_error(jerr["stdout"]), norm_error(rerr["stdout"])
    # Normalize the differing output directory paths in the message.
    jmsg = [m.replace(err_dir_j, "<OUT>") for m in jmsg]
    rmsg = [m.replace(err_dir_r, "<OUT>") for m in rmsg]
    err_case = {
        "case": "write_error",
        "java_exit": jerr["code"],
        "rust_exit": rerr["code"],
        "match": bool(jerr["code"] == rerr["code"] and jmsg == rmsg),
        "java_message": jmsg,
        "rust_message": rmsg,
    }

    all_cases = cases + flag_cases + [default_case, err_case]
    summary = {
        "default_total": len(cases),
        "default_exact": sum(1 for c in cases if c["match"]),
        "default_diffs": [c["path"] for c in cases if not c["match"]],
        "flags_total": len(flag_cases),
        "flags_exact": sum(1 for c in flag_cases if c["match"]),
        "default_output_match": bool(default_ok),
        "write_error_match": bool(err_case["match"]),
    }
    return {"summary": summary, "cases": all_cases}


def check_stats(args, workdir):
    ex_root = args.examples
    files = sorted(glob.glob(os.path.join(ex_root, "**", "*.dig"), recursive=True))
    jenv, renv = java_env(), rust_env(args.lib)

    def one(src):
        rel = os.path.relpath(src, ex_root).replace("\\", "/")
        j = run_proc(
            ["java", "-cp", args.jar, "CLI", "stats", "-dig", src],
            env=jenv, timeout=args.timeout,
        )
        r = run_proc(
            [args.exe, "CLI", "stats", "-dig", src],
            env=renv, timeout=args.timeout,
        )
        row = {
            "path": rel,
            "java_exit": j["code"],
            "rust_exit": r["code"],
        }
        if j["code"] == 0 and r["code"] == 0:
            a, b = norm_stats(j["stdout"]), norm_stats(r["stdout"])
            if a == b:
                row["status"] = "exact"
            else:
                row["status"] = "diff"
                row["first_diff"] = first_diff_lines(a, b)
        elif j["code"] == 0 and r["code"] != 0:
            row["status"] = "unsupported"
            row["first_line"] = (r["stdout"].splitlines() or [""])[0][:160]
        elif j["code"] != 0 and r["code"] != 0:
            row["status"] = "both_error" if j["code"] == r["code"] else "error_mismatch"
            row["java_first_line"] = (j["stdout"].splitlines() or [""])[0][:160]
            row["rust_first_line"] = (r["stdout"].splitlines() or [""])[0][:160]
        else:
            row["status"] = "error_mismatch"
        return row

    rows = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=args.jobs) as ex:
        for row in ex.map(one, files):
            rows.append(row)

    # `-csv` artefact parity on two representative circuits.
    csv_rows = []
    for rel in ("combinatorial/FullAdder.dig", "combinatorial/CompRC.dig"):
        src = os.path.join(ex_root, rel)
        jcsv = os.path.join(workdir, "stats_j.csv")
        rcsv = os.path.join(workdir, "stats_r.csv")
        for p in (jcsv, rcsv):
            if os.path.exists(p):
                os.remove(p)
        j = run_proc(
            ["java", "-cp", args.jar, "CLI", "stats", "-dig", src, "-csv", jcsv],
            env=jenv, timeout=args.timeout,
        )
        r = run_proc(
            [args.exe, "CLI", "stats", "-dig", src, "-csv", rcsv],
            env=renv, timeout=args.timeout,
        )
        jtxt = open(jcsv, encoding="utf-8").read() if os.path.exists(jcsv) else None
        rtxt = open(rcsv, encoding="utf-8").read() if os.path.exists(rcsv) else None
        ok = (
            j["code"] == r["code"]
            and jtxt is not None
            and rtxt is not None
            and norm_stats(jtxt) == norm_stats(rtxt)
        )
        row = {
            "path": rel,
            "java_exit": j["code"],
            "rust_exit": r["code"],
            "match": bool(ok),
        }
        if not ok and jtxt is not None and rtxt is not None:
            row["first_diff"] = first_diff_lines(norm_stats(jtxt), norm_stats(rtxt))
        csv_rows.append(row)

    counts = collections.Counter(r["status"] for r in rows)
    summary = {
        "total": len(rows),
        "exact": counts.get("exact", 0),
        "diff": counts.get("diff", 0),
        "unsupported": counts.get("unsupported", 0),
        "both_error": counts.get("both_error", 0),
        "error_mismatch": counts.get("error_mismatch", 0),
        "unsupported_files": [r["path"] for r in rows if r["status"] == "unsupported"],
        "diff_files": [r["path"] for r in rows if r["status"] == "diff"],
        "csv_total": len(csv_rows),
        "csv_exact": sum(1 for r in csv_rows if r["match"]),
    }
    return {
        "summary": summary,
        "cases": rows,
        "csv_cases": csv_rows,
    }


def check_run(args, workdir):
    fixture_dir = os.path.join(workdir, "run_fixtures")
    os.makedirs(fixture_dir, exist_ok=True)
    fixtures = {
        "noclock.dig": make_circuit(""),
        "clock_nort.dig": make_circuit(clock_xml(False, 20)),
        "clock_two_fast.dig": make_circuit(clock_xml(True, 1000000) + clock_xml(True, 2000000)),
        "clock_fast.dig": make_circuit(clock_xml(True, 1000000)),
        "clock_rt.dig": make_circuit(clock_xml(True, 20)),
    }
    for name, txt in fixtures.items():
        open(os.path.join(fixture_dir, name), "w", encoding="utf-8", newline="\n").write(txt)

    jenv, renv = java_env(), rust_env(args.lib)
    rows = []

    def error_case(name):
        src = os.path.join(fixture_dir, name)
        j = run_proc(["java", "-cp", args.jar, "CLI", "run", "-dig", src], env=jenv,
                     timeout=args.timeout)
        r = run_proc([args.exe, "CLI", "run", "-dig", src], env=renv, timeout=args.timeout)
        jmsg, rmsg = norm_error(j["stdout"]), norm_error(r["stdout"])
        return {
            "case": name,
            "java_exit": j["code"],
            "rust_exit": r["code"],
            "match": bool(j["code"] == r["code"] and jmsg == rmsg),
            "java_message": jmsg,
            "rust_message": rmsg,
        }

    for name in ("noclock.dig", "clock_nort.dig", "clock_two_fast.dig"):
        rows.append(error_case(name))

    # Missing input file.
    missing = os.path.join(fixture_dir, "does_not_exist.dig")
    j = run_proc(["java", "-cp", args.jar, "CLI", "run", "-dig", missing], env=jenv,
                 timeout=args.timeout)
    r = run_proc([args.exe, "CLI", "run", "-dig", missing], env=renv,
                 timeout=args.timeout)
    jmsg, rmsg = norm_error(j["stdout"]), norm_error(r["stdout"])
    rows.append({
        "case": "missing_file",
        "java_exit": j["code"],
        "rust_exit": r["code"],
        "match": bool(j["code"] == r["code"] and jmsg == rmsg),
        "java_message": jmsg,
        "rust_message": rmsg,
    })

    # Long-running circuits: both sides must still be running after the timeout
    # and must not have written anything to stdout.
    for name in ("clock_fast.dig", "clock_rt.dig"):
        src = os.path.join(fixture_dir, name)
        j = run_proc(["java", "-cp", args.jar, "CLI", "run", "-dig", src], env=jenv,
                     timeout=1.2)
        r = run_proc([args.exe, "CLI", "run", "-dig", src], env=renv, timeout=1.2)
        ok = (
            j["status"] == "timeout"
            and r["status"] == "timeout"
            and j["stdout"] == r["stdout"]
        )
        rows.append({
            "case": name,
            "java_status": j["status"],
            "rust_status": r["status"],
            "java_stdout": j["stdout"][:120],
            "rust_stdout": r["stdout"][:120],
            "match": bool(ok),
        })

    summary = {
        "total": len(rows),
        "exact": sum(1 for r in rows if r["match"]),
        "diffs": [r["case"] for r in rows if not r["match"]],
    }
    return {"summary": summary, "cases": rows}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--exe", required=True)
    ap.add_argument("--jar", required=True)
    ap.add_argument("--examples", required=True)
    ap.add_argument("--lib", default="")
    ap.add_argument("--out", default="")
    ap.add_argument("--timeout", type=float, default=60.0)
    ap.add_argument("--jobs", type=int, default=6)
    ap.add_argument("--workdir", default="")
    ap.add_argument("--keep-workdir", action="store_true")
    args = ap.parse_args()

    workdir = args.workdir or tempfile.mkdtemp(prefix="digital-rs-cli-cmds-")
    os.makedirs(workdir, exist_ok=True)
    try:
        svg = check_svg(args, workdir)
        stats = check_stats(args, workdir)
        run = check_run(args, workdir)
    finally:
        if not args.keep_workdir and not args.workdir:
            shutil.rmtree(workdir, ignore_errors=True)

    snapshot = {
        "oracle": "Digital v0.31",
        "generated_by": "scripts/check_cli_commands.py",
        "summary": {
            "svg": svg["summary"],
            "stats": stats["summary"],
            "run": run["summary"],
        },
        "svg": svg,
        "stats": stats,
        "run": run,
    }
    print(
        "svg default: {default_exact}/{default_total} exact; flags: {flags_exact}/{flags_total}; "
        "default-output: {default_output_match}; write-error: {write_error_match}".format(
            **svg["summary"]
        )
    )
    print(
        "stats: {exact}/{total} exact; unsupported: {unsupported}; diff: {diff}; "
        "both_error: {both_error}; error_mismatch: {error_mismatch}; csv: {csv_exact}/{csv_total}".format(
            **stats["summary"]
        )
    )
    print("run: {exact}/{total} exact".format(**run["summary"]))
    if args.out:
        os.makedirs(os.path.dirname(args.out) or ".", exist_ok=True)
        with open(args.out, "w", encoding="utf-8", newline="\n") as f:
            json.dump(snapshot, f, ensure_ascii=False, indent=2)
            f.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
