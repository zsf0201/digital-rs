#!/usr/bin/env python3
"""Validate the Digital-RS i18n tables (SUP-13 gate).

Checks:
- the new-UI `STRINGS` table in `crates/digital-ui/src/i18n.rs`: every entry
  has non-empty zh and en strings, no duplicate keys, placeholder parity;
- the migrated 7-language table `crates/digital-ui/src/i18n_data/lang.bin`
  via `check_lang.py` (en baseline 1634 keys, zh 100% coverage per D-01,
  placeholder parity across all 7 languages);
- every `t(Language::Zh|En, "key")`, `t_lang(LangCode::…, "key")` and
  `t_lang_fmt(LangCode::…, "key", …)` call site in `crates/app` references a
  defined key (new-UI `STRINGS` or the 7-language table);
- no raw CJK string literals in view code outside the i18n table (best effort:
  `crates/app/src` must not contain CJK text except comments/tests);
- the offline help data (`help_data/help.json`) is complete: 241 component
  entries, non-empty en/zh titles and bodies, 302 pin descriptions, and the
  precomputed inverted index (`help_data/help_index.bin`) has a valid header.
"""
from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
I18N = ROOT / "crates" / "digital-ui" / "src" / "i18n.rs"
LANG_DATA = ROOT / "crates" / "digital-ui" / "src" / "i18n_data" / "lang.bin"
HELP_DATA = ROOT / "crates" / "digital-ui" / "src" / "help_data" / "help.json"
HELP_INDEX = ROOT / "crates" / "digital-ui" / "src" / "help_data" / "help_index.bin"
APP_SRC = ROOT / "crates" / "app" / "src"
LEGACY_FILES: set[str] = set()

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_lang  # noqa: E402

TUPLE = re.compile(
    r'\(\s*"((?:[^"\\]|\\.)*)"\s*,\s*"((?:[^"\\]|\\.)*)"\s*,\s*"((?:[^"\\]|\\.)*)"\s*,?\s*\)',
    re.S,
)
T_CALL = re.compile(r'\bt\(\s*Language::(?:Zh|En)\s*,\s*"((?:[^"\\]|\\.)*)"\s*\)')
T_LANG_CALL = re.compile(
    r'\bt_lang(?:_fmt)?\(\s*LangCode::(?:En|De|Es|Fr|It|Pt|Zh)\s*,\s*"((?:[^"\\]|\\.)*)"'
)
CJK = re.compile(r"[\u4e00-\u9fff]")
PLACEHOLDER = re.compile(r"\{(\d+)\}")


def placeholders(text: str) -> set[str]:
    return set(PLACEHOLDER.findall(text))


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
        if placeholders(zh) != placeholders(en):
            errors.append(
                f"placeholder mismatch in STRINGS/{key}: zh={sorted(placeholders(zh))} en={sorted(placeholders(en))}"
            )

    # Migrated 7-language table (en 1634 keys, zh 100% coverage, placeholders).
    try:
        table = check_lang.parse_dril(LANG_DATA.read_bytes())
    except (OSError, ValueError) as exc:
        errors.append(f"lang.bin: {exc}")
        table = None
    if table is not None:
        lang_errors, _notes = check_lang.validate(table)
        errors.extend(f"lang.bin: {e}" for e in lang_errors)
        lang_keys = set(table.keys)
    else:
        lang_keys = set()

    known = keys | lang_keys

    # Validate t()/t_lang() call sites in the app.
    for path in sorted(APP_SRC.rglob("*.rs")):
        src = path.read_text(encoding="utf-8")
        for key in T_CALL.findall(src):
            if key not in known:
                errors.append(f"{path.relative_to(ROOT)}: unknown i18n key `{key}`")
        for key in T_LANG_CALL.findall(src):
            if key not in known:
                errors.append(f"{path.relative_to(ROOT)}: unknown lang key `{key}`")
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

    # Offline help data completeness (SUP-12 / COMP-14).
    if HELP_DATA.exists():
        try:
            help_data = json.loads(HELP_DATA.read_text(encoding="utf-8"))
        except (OSError, ValueError) as exc:
            errors.append(f"help.json: {exc}")
            help_data = None
        if help_data is not None:
            components = [
                e for e in help_data.get("entries", []) if e.get("kind") == "component"
            ]
            if len(components) != 241:
                errors.append(f"help.json: {len(components)} component entries != 241")
            pins = 0
            for e in help_data.get("entries", []):
                eid = e.get("id", "?")
                for field in ("title_en", "title_zh", "body_en", "body_zh"):
                    if not str(e.get(field, "")).strip():
                        errors.append(f"help.json: empty {field} in {eid}")
                pins += len(e.get("pins", []))
            if pins != 302:
                errors.append(f"help.json: {pins} pin descriptions != 302")
    else:
        errors.append(f"missing help data: {HELP_DATA.relative_to(ROOT)}")
    if HELP_INDEX.exists():
        blob = HELP_INDEX.read_bytes()
        if len(blob) < 12 or blob[:4] != b"DRHI" or int.from_bytes(blob[4:8], "little") != 1:
            errors.append("help_index.bin: invalid DRHI v1 header")
    else:
        errors.append(f"missing help index: {HELP_INDEX.relative_to(ROOT)}")

    if errors:
        for e in errors:
            print("check_i18n:", e)
        return 1
    print(
        f"check_i18n: ok ({len(entries)} new-UI keys, {len(lang_keys)} lang keys, "
        f"zh/en parity, call sites valid)"
    )
    return 0


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    raise SystemExit(main())
