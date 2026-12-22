#!/usr/bin/env python3
"""Lightweight integrity checks for the repository's Markdown documentation.

Checks, for every tracked Markdown file under docs/ (and README.md):
  1. Markdown tables: every row in a table has the same number of unescaped `|`.
  2. Relative links: local targets exist (anchors and http(s) links are skipped).
  3. Feature IDs: IDs of the form <DOMAIN>-<n> used in docs/parity/*.md are defined
     in docs/parity/feature-audit.md (only known domains are checked).

Usage:  python scripts/check_docs.py
Exit code 0 if clean, 1 otherwise.
"""
import io
import re
import sys
from pathlib import Path

sys.stdout = io.TextIOWrapper(sys.stdout.buffer, encoding="utf-8", errors="replace")

ROOT = Path(__file__).resolve().parent.parent
DOMAINS = ["FILE", "EDIT", "SIM", "COMP", "PERIPH", "TEST", "ANALYSE", "FSM",
           "HDL", "EXT", "CLI", "GUI", "I18N", "PLAT"]
ID_RE = re.compile(r"\b(" + "|".join(DOMAINS) + r")-(\d+[a-z]?)\b")
LINK_RE = re.compile(r"!?\[[^\]]*\]\(([^)\s]+)(?:\s+\"[^\"]*\")?\)")
INLINE_CODE_RE = re.compile(r"`[^`]*`")


def md_files():
    files = [ROOT / "README.md"]
    files += sorted((ROOT / "docs").rglob("*.md"))
    return [p for p in files if p.exists()]


def strip_code_fences(text):
    out, in_code = [], False
    for line in text.splitlines():
        if line.startswith("```"):
            in_code = not in_code
            out.append("")
            continue
        out.append("" if in_code else line)
    return out


def check_tables(path, lines, errors):
    cols = None
    for i, line in enumerate(lines, 1):
        if line.startswith("|"):
            n = len(re.findall(r"(?<!\\)\|", line)) - 1
            if re.fullmatch(r"\|[\s:\-\\|]+\|", line):
                if cols is None:
                    cols = n
                elif n != cols:
                    errors.append(f"{path}:{i}: table separator has {n} columns, expected {cols}")
                continue
            if cols is None:
                cols = n
            if n != cols:
                errors.append(f"{path}:{i}: table row has {n} columns, expected {cols}")
        else:
            cols = None


def check_links(path, lines, errors):
    for i, line in enumerate(lines, 1):
        line_nocode = INLINE_CODE_RE.sub("", line)
        for target in LINK_RE.findall(line_nocode):
            if target.startswith(("http://", "https://", "mailto:", "#")):
                continue
            target_path = target.split("#", 1)[0]
            if not target_path:
                continue
            # Resolve against the repository root so the check is cwd-independent.
            if not ((ROOT / path).parent / target_path).exists():
                errors.append(f"{path}:{i}: broken link target '{target}'")


def check_ids(path, lines, known, errors):
    for i, line in enumerate(lines, 1):
        for m in ID_RE.finditer(line):
            ident = m.group(0)
            # Sub-IDs (e.g. TEST-01a) are valid when their base ID is defined.
            base = ident[:-1] if ident[-1].isalpha() else ident
            if ident not in known and base not in known:
                errors.append(f"{path}:{i}: ID '{ident}' not defined in feature-audit.md")


def main():
    errors = []
    files = md_files()
    audit = ROOT / "docs" / "parity" / "feature-audit.md"
    # feature-audit defines IDs at the start of table rows ("| FILE-01 |").
    known = set()
    for line in audit.read_text(encoding="utf-8").splitlines():
        m = re.match(r"^\|\s*((?:" + "|".join(DOMAINS) + r")-\d+[a-z]?)\s*\|", line)
        if m:
            known.add(m.group(1))

    count = 0
    for path in files:
        text = path.read_text(encoding="utf-8")
        lines = strip_code_fences(text)
        rel = path.relative_to(ROOT)
        before = len(errors)
        check_tables(rel, lines, errors)
        check_links(rel, lines, errors)
        if path.parent.name == "parity":
            check_ids(rel, lines, known, errors)
        if len(errors) == before:
            count += 1
        else:
            print(f"[FAIL] {rel}")
    print(f"checked {len(files)} markdown files, {len(known)} feature IDs; clean: {count}; errors: {len(errors)}")
    for e in errors:
        print("  " + e)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
