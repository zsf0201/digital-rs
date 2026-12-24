#!/usr/bin/env python3
"""Validate the Digital-RS i18n table (SUP-13 gate).

Checks:
- every entry has non-empty zh and en strings;
- no duplicate keys;
- every `t(Language::Zh|En, "key")` used in crates/app references a defined key;
- no raw CJK string literals in view code outside the i18n table (best effort:
  crates/app/src must not contain CJK text except comments).
"""
from __future__ import annotations

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
I18N = ROOT / "crates" / "digital-ui" / "src" / "i18n.rs"
APP_SRC = ROOT / "crates" / "app" / "src"
# The GPUI spike (being replaced by the M1 shell) still contains legacy
# hard-coded Chinese labels; it is removed when crates/app is rewritten.
LEGACY_FILES = {"main.rs", "text_input.rs"}

TUPLE = re.compile(
    r'\(\s*"((?:[^"\\]|\\.)*)"\s*,\s*"((?:[^"\\]|\\.)*)"\s*,\s*"((?:[^"\\]|\\.)*)"\s*,?\s*\)',
    re.S,
)
T_CALL = re.compile(r'\bt\(\s*Language::(?:Zh|En)\s*,\s*"((?:[^"\\]|\\.)*)"\s*\)')
CJK = re.compile(r"[\u4e00-\u9fff]")


def main() -> int:
    text = I18N.read_text(encoding="utf-8")
    start = text.find("pub const STRINGS")
    end = text.find("];", start)
    if start < 0 or end < 0:
        print("check_i18n: cannot find STRINGS table")
        return 1
    block = text[start:end]
    entries = TUPLE.findall(block)
    errors: list[str] = []
    keys: set[str] = set()
    for key, zh, en in entries:
        if key in keys:
            errors.append(f"duplicate key: {key}")
        keys.add(key)
        if not zh.strip():
            errors.append(f"empty zh: {key}")
        if not en.strip():
            errors.append(f"empty en: {key}")

    # Validate t() call sites in the app.
    for path in sorted(APP_SRC.rglob("*.rs")):
        src = path.read_text(encoding="utf-8")
        for key in T_CALL.findall(src):
            if key not in keys:
                errors.append(f"{path.relative_to(ROOT)}: unknown i18n key `{key}`")
        # Strip line comments and check for raw CJK outside comments/strings
        # belonging to tests.
        in_test = path.name in LEGACY_FILES
        for lineno, line in enumerate(src.splitlines(), 1):
            if "#[cfg(test)]" in line:
                in_test = True
            if in_test:
                continue
            code = line.split("//", 1)[0]
            if CJK.search(code):
                errors.append(
                    f"{path.relative_to(ROOT)}:{lineno}: raw CJK text outside i18n table"
                )

    if errors:
        for e in errors:
            print("check_i18n:", e)
        return 1
    print(f"check_i18n: ok ({len(entries)} keys, zh/en parity)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
