# -*- coding: utf-8 -*-
import os, io, re
JAVA = r"D:\digital-ref\Digital\src\main\java"
# Lines containing shortcut definitions
pat = re.compile(r'setAccelerator|KeyStroke\.getKeyStroke|VK_[A-Z0-9_]+|setAcceleratorCTRLplus|enableAcceleratorIn|"menu_[a-z_]+"|"msg_[a-z_]+"')
out = []
for dp, dn, fn in os.walk(JAVA):
    for f in sorted(fn):
        if not f.endswith(".java"):
            continue
        p = os.path.join(dp, f)
        rel = os.path.relpath(p, JAVA).replace("\\", "/")
        txt = io.open(p, encoding="utf-8", errors="replace").read().splitlines()
        for i, ln in enumerate(txt):
            if re.search(r'setAccelerator|KeyStroke\.getKeyStroke|setAcceleratorCTRLplus', ln):
                ctx = " ".join(x.strip() for x in txt[max(0, i-4):i+1])
                out.append(f"{rel}:{i+1}: {ctx[-260:]}")
io.open(r"C:\digital-rs\docs\parity\tools\shortcut_scan.txt", "w", encoding="utf-8").write("\n".join(out))
print(len(out), "lines")
