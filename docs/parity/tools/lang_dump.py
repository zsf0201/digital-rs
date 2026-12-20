# -*- coding: utf-8 -*-
import os, io, re, json
JAVA = r"D:\digital-ref\Digital\src\main\java"
LANG = r"D:\digital-ref\Digital\src\main\resources\lang"
import xml.etree.ElementTree as ET
def load(n):
    r = ET.parse(os.path.join(LANG, n)).getroot()
    return {s.get("name"): (s.text or "") for s in r.findall("string")}
en = load("lang_en.xml"); zh = load("lang_zh.xml")
keys = sorted(set(en) | set(zh))
out = []
for k in keys:
    out.append(f"{k}\t{en.get(k,'')}\t{zh.get(k,'')}")
io.open(r"C:\digital-rs\docs\parity\tools\lang_flat.tsv", "w", encoding="utf-8").write("\n".join(out))
# menu keys
menu = [l for l in out if l.startswith("menu_")]
io.open(r"C:\digital-rs\docs\parity\tools\lang_menu.tsv", "w", encoding="utf-8").write("\n".join(menu))
print(len(keys), "keys;", len(menu), "menu keys; en-only:", len(set(en)-set(zh)), "zh-only:", len(set(zh)-set(en)))
# usage of lang keys in source
used = {}
pat = re.compile(r'Lang\.get\("([^"]+)"')
for dp, dn, fn in os.walk(JAVA):
    for f in fn:
        if f.endswith(".java"):
            p = os.path.join(dp, f)
            t = io.open(p, encoding="utf-8", errors="replace").read()
            for m in pat.finditer(t):
                used.setdefault(m.group(1), 0)
                used[m.group(1)] += 1
unused = [k for k in en if k not in used]
dynamic = [k for k in used if k not in en]
print("used keys:", len(used), "unused en keys:", len(unused), "dynamic/unknown:", len(dynamic))
io.open(r"C:\digital-rs\docs\parity\tools\lang_missing.tsv", "w", encoding="utf-8").write("\n".join(sorted(set(unused))) + "\n--- dynamic ---\n" + "\n".join(sorted(set(dynamic))))
