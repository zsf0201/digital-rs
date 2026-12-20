# -*- coding: utf-8 -*-
import re, io, sys
p = r'D:\digital-ref\Digital\src\main\java\de\neemann\digital\core\element\Keys.java'
t = io.open(p, encoding='utf-8').read()
parts = re.split(r'(?=public static final Key)', t)
out = []
for part in parts[1:]:
    head = part.split(';')[0]
    m = re.search(r'Key<([^>]*)>\s+(\w+)\s*=\s*(.*)', head, re.S)
    if not m:
        continue
    typ, name, expr = m.groups()
    expr = ' '.join(expr.split())
    out.append((name, typ, expr))
w = io.open(r'C:\digital-rs\docs\parity\tools\keys.tsv', 'w', encoding='utf-8')
for name, typ, expr in out:
    w.write(f"{name}\t{typ}\t{expr}\n")
w.close()
print(len(out), 'keys')
for name, typ, expr in out:
    if name.startswith('SETTINGS_'):
        print(f"{name}\t{typ}\t{expr[:140]}")
