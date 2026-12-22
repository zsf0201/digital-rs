# -*- coding: utf-8 -*-
"""Compare master Java source class list with v0.31 Digital.jar classes (top-level only)."""
import os, zipfile, collections, io, json

JAVA = "D:/digital-ref/Digital/src/main/java"
JAR = "D:/digital-ref/Digital-v0.31/Digital/Digital.jar"
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "v031_diff.txt")

master = {}
for dp, dn, fn in os.walk(JAVA):
    for f in fn:
        if f.endswith(".java"):
            rel = os.path.relpath(os.path.join(dp, f), JAVA).replace("\\", "/")
            master[rel[:-5]] = os.path.join(dp, f)

z = zipfile.ZipFile(JAR)
v31 = set()
for n in z.namelist():
    if n.endswith(".class") and n.startswith("de/neemann/"):
        base = n[:-6]
        if "$" in base:
            continue
        v31.add(base)

only_master = sorted(set(master) - v31)
only_v31 = sorted(v31 - set(master))
lines = []
lines.append("master top-level classes: %d, v0.31 jar top-level classes: %d" % (len(master), len(v31)))
lines.append("only in master (%d):" % len(only_master))
for x in only_master:
    lines.append("  + " + x)
lines.append("only in v0.31 (%d):" % len(only_v31))
for x in only_v31:
    lines.append("  - " + x)
with io.open(OUT, "w", encoding="utf-8") as f:
    f.write("\n".join(lines) + "\n")
print(lines[0], "only_master", len(only_master), "only_v31", len(only_v31))
