# -*- coding: utf-8 -*-
"""Dump every Key constant from Keys.java (name, generic type, xml name, initializer)."""
import io, os, re

SRC = "D:/digital-ref/Digital/src/main/java/de/neemann/digital/core/element/Keys.java"
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "keys_full.tsv")
s = io.open(SRC, encoding="utf-8").read()
# strip block comments and line comments
s2 = re.sub(r"/\*.*?\*/", "", s, flags=re.S)
s2 = re.sub(r"//[^\n]*", "", s2)

decl = re.compile(r"public\s+static\s+final\s+(Key(?:\.Key\w+)?(?:<[^;=]*?>)?)\s+(\w+)\s*=\s*(.*?);", re.S)
rows = []
for m in decl.finditer(s2):
    typ, name, init = m.group(1), m.group(2), " ".join(m.group(3).split())
    if "new " not in init and name != "SETTINGS_USE_EQUALS_KEY":
        # declared without initializer, assigned in static block
        mm = re.search(r"\b" + re.escape(name) + r"\s*=\s*(.*?);", s2)
        init = " ".join(mm.group(1).split()) if mm else init
    nm = re.search(r'new\s+(?:Key(?:\.Key\w+)?\s*(?:<[^>]*>)?|\w+)\s*\(\s*"([^"]+)"', init)
    xml_name = nm.group(1) if nm else ""
    rows.append((name, typ.replace(" ", ""), xml_name, init))

with io.open(OUT, "w", encoding="utf-8") as f:
    f.write("const\ttype\txml_name\tinitializer\n")
    for r in rows:
        f.write("\t".join(r) + "\n")
print("keys:", len(rows), "without xml name:", [r[0] for r in rows if not r[2]])
# check duplicates
from collections import Counter
c = Counter(r[2] for r in rows if r[2])
print("dup xml names:", [k for k, v in c.items() if v > 1])
