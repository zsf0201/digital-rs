#!/usr/bin/env python3
"""Read-only scanner for Digital .dig example/test corpora.

Extracts embedded <Testcase> elements (label, enabled flag, testdata text) from
XStream XML .dig files and summarises test-data language features.

Usage:
  python test_scan_corpus.py <root-dir> [--json out.json]
"""
import argparse
import json
import os
import re
import sys
import xml.etree.ElementTree as ET
from collections import Counter

KEYWORDS = [
    "end", "loop", "repeat", "bits", "let", "resetRandom", "while",
    "declare", "program", "init", "memory",
]
FUNCTIONS = ["signExt", "random", "ite"]


def parse_dig(path):
    """Return list of testcase dicts found in a .dig file.

    XStream emits:
      <visualElement>
        <elementName>Testcase</elementName>
        <elementAttributes>
          <entry><string>Label</string><string>...</string></entry>
          <entry><string>Testdata</string><testData><dataString>...</dataString></testData></entry>
          <entry><string>Enabled</string><boolean>false</boolean></entry>
        </elementAttributes>
        ...
    """
    tests = []
    try:
        tree = ET.parse(path)
    except ET.ParseError as e:
        return None, f"xml-parse-error: {e}"
    root = tree.getroot()
    for ve in root.iter("visualElement"):
        name = ve.findtext("elementName")
        if name != "Testcase":
            continue
        label = ""
        enabled = True
        data = None
        attrs = ve.find("elementAttributes")
        if attrs is not None:
            for entry in attrs.findall("entry"):
                k = entry.findtext("string")
                if k == "Label":
                    # value is the second <string> child
                    strs = entry.findall("string")
                    if len(strs) >= 2:
                        label = strs[1].text or ""
                elif k == "Testdata":
                    td = entry.find("testData")
                    if td is not None:
                        ds = td.find("dataString")
                        if ds is not None and ds.text is not None:
                            data = ds.text
                        else:
                            data = ""
                elif k is not None and k.lower() == "enabled":
                    b = entry.findtext("boolean")
                    if b is not None:
                        enabled = b.strip().lower() == "true"
        tests.append({
            "label": label,
            "enabled": enabled,
            "data": data if data is not None else "",
        })
    return tests, None


def features(data):
    """Detect test-data language features in a test data string."""
    found = set()
    if data is None:
        return found
    # strip comments
    lines = []
    for line in data.splitlines():
        p = line.find("#")
        if p >= 0:
            line = line[:p]
        lines.append(line)
    text = "\n".join(lines)
    # header is first non-empty line
    header = ""
    for line in lines:
        if line.strip():
            header = line.strip()
            break
    body_lines = []
    seen_header = False
    for line in lines:
        if not seen_header:
            if line.strip():
                seen_header = True
            continue
        body_lines.append(line)
    body = "\n".join(body_lines)
    tokens = re.findall(r"[A-Za-z_][A-Za-z0-9_]*", body)
    tok_set = set(tokens)
    for kw in KEYWORDS:
        if kw in tok_set:
            found.add(kw)
    for fn in FUNCTIONS:
        if re.search(r"\b" + fn + r"\s*\(", body):
            found.add("fn:" + fn)
    # row-level tokens: C / X / Z / numbers / expressions
    for line in body_lines:
        s = line.strip()
        if not s:
            continue
        # only inspect words in row for C/X/Z
        words = re.findall(r"[A-Za-z_][A-Za-z0-9_]*", s)
        for w in words:
            if w in ("C", "c") and w == "C":
                found.add("val:C")
            if w == "X":
                found.add("val:X")
            if w == "Z":
                found.add("val:Z")
        for sym in ("&", "|", "^", "<<", ">>", "==", "!=", "<=", ">=", "~", "!"):
            if sym in s and not s.startswith("#"):
                # crude: skip header-like words; expressions in parens
                pass
    if re.search(r"\([^)]*[&|^~!<>+\-*/%]", body):
        found.add("expr")
    if re.search(r"0[xX][0-9a-fA-F]+", body):
        found.add("num:hex")
    if re.search(r"0[bB][01]+", body):
        found.add("num:bin")
    # clock column: header name refers to a Clock label; C value is the marker
    if "val:C" in found:
        found.add("clock-col(C)")
    # bits() count
    if "bits" in found:
        found.add("bits()")
    return found


def scan(root):
    files = []
    for dirpath, dirnames, filenames in os.walk(root):
        dirnames.sort(key=str.lower)
        for fn in sorted(filenames, key=str.lower):
            if fn.lower().endswith(".dig"):
                files.append(os.path.join(dirpath, fn))
    entries = []
    for f in files:
        tests, err = parse_dig(f)
        rel = os.path.relpath(f, root).replace("\\", "/")
        if tests is None:
            entries.append({
                "path": rel, "has_test": False, "test_cases": 0,
                "enabled_test_cases": 0, "error": err, "tests": [],
            })
            continue
        enabled = [t for t in tests if t["enabled"] and t["data"].strip()]
        allfeat = set()
        for t in enabled:
            allfeat |= features(t["data"])
        entries.append({
            "path": rel,
            "has_test": len(enabled) > 0,
            "test_cases": len(tests),
            "enabled_test_cases": len(enabled),
            "tests": [
                {
                    "label": t["label"],
                    "enabled": t["enabled"],
                    "data": t["data"],
                    "lines": len([l for l in t["data"].splitlines() if l.strip()]),
                    "features": sorted(features(t["data"])),
                }
                for t in tests
            ],
            "features": sorted(allfeat),
        })
    return entries


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("root")
    ap.add_argument("--json")
    args = ap.parse_args()
    entries = scan(args.root)
    if args.json:
        with open(args.json, "w", encoding="utf-8") as f:
            json.dump(entries, f, indent=1, ensure_ascii=False)
    total = len(entries)
    with_test = sum(1 for e in entries if e["has_test"])
    tc_total = sum(e["test_cases"] for e in entries)
    tc_enabled = sum(e["enabled_test_cases"] for e in entries)
    print(f"files={total} files_with_enabled_tests={with_test} "
          f"testcases_total={tc_total} testcases_enabled_nonempty={tc_enabled}")
    feat = Counter()
    for e in entries:
        for ft in e.get("features", []):
            feat[ft] += 1
    print("features (file counts):", dict(sorted(feat.items())))
    failing = [(e["path"], t["label"]) for e in entries for t in e.get("tests", [])
               if "Failing" in t["label"]]
    if failing:
        print("Failing-labelled test cases:", failing)


if __name__ == "__main__":
    main()
