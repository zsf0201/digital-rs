# -*- coding: utf-8 -*-
import os, io, re
JAVA = r"D:\digital-ref\Digital\src\main\java"
PKGS = ["de/neemann/digital/analyse", "de/neemann/digital/builder", "de/neemann/digital/fsm", "de/neemann/digital/hdl",
        "de/neemann/digital/testing", "de/neemann/digital/toolchain", "de/neemann/digital/core/extern",
        "de/neemann/digital/draw/library", "de/neemann/digital/undo", "de/neemann/digital/data",
        "de/neemann/digital/core/pld", "de/neemann/digital/core/io", "de/neemann/digital/core/wiring",
        "de/neemann/digital/core/memory", "de/neemann/digital/core/flipflops", "de/neemann/digital/gui/components/table",
        "de/neemann/digital/draw/gif", "de/neemann/digital/gui/release", "de/neemann/digital/cli"]
SIG = re.compile(r'^\s*(?:public|protected)\s+(?:static\s+|final\s+|abstract\s+|synchronized\s+)*(?:<[^>]+>\s+)?(?:[\w<>\[\]., ?]+\s+)?(\w+)\s*\(([^)]*)\)')
out = []
for sub in PKGS:
    base = os.path.join(JAVA, sub)
    for dp, dn, fn in os.walk(base):
        for f in sorted(fn):
            if not f.endswith(".java"):
                continue
            p = os.path.join(dp, f)
            rel = os.path.relpath(p, JAVA).replace("\\", "/")
            t = io.open(p, encoding="utf-8", errors="replace").read()
            jd = re.search(r'/\*\*(.*?)\*/\s*(?:@\w+[^\n]*\n\s*)*public\s+(?:abstract\s+|final\s+)?(?:class|interface|enum)\s+(\w+)', t, re.S)
            doc = ''
            if jd:
                doc = ' '.join(x.strip(' *\t') for x in jd.group(1).splitlines() if x.strip(' *\t') and not x.strip().startswith('@'))
            out.append(f"## {rel} :: {doc[:200]}")
            for ln in t.splitlines():
                s = ln.strip()
                if s.startswith("public ") and "(" in s and " class " not in s and " interface " not in s and " enum " not in s and not s.startswith("public static final"):
                    out.append("   " + s[:190])
io.open(r"C:\digital-rs\docs\parity\tools\api_dump.txt", "w", encoding="utf-8").write("\n".join(out))
print(len(out), "lines")
