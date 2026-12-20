# -*- coding: utf-8 -*-
import os, io, json
from collections import defaultdict
JAVA = r"D:\digital-ref\Digital\src\main\java"
pkgs = defaultdict(list)
for dp, dn, fn in os.walk(JAVA):
    for f in fn:
        if f.endswith(".java"):
            rel = os.path.relpath(os.path.join(dp, f), JAVA).replace("\\", "/")
            pkg = os.path.dirname(rel).replace("/", ".")
            pkgs[pkg].append(f[:-5])
lines = []
for pkg in sorted(pkgs):
    files = sorted(pkgs[pkg])
    lines.append(f"[{len(files)}] {pkg}")
    lines.append("    " + ", ".join(files))
io.open(r"C:\digital-rs\docs\parity\tools\pkg_tree.txt", "w", encoding="utf-8").write("\n".join(lines))
print(len(pkgs), "packages", sum(len(v) for v in pkgs.values()), "files")
