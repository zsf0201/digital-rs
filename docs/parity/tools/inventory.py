#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Read-only inventory scanner for hneemann Digital (master d4f2825).
Scans Java sources for ElementTypeDescription definitions, ElementLibrary tree,
lang_en / lang_zh translations, and .dig files for <elementName> usage.
Writes JSON to tools/inventory.json and prints summary.
"""
import os, re, json, sys, io
from collections import Counter, defaultdict
import xml.etree.ElementTree as ET

SRC = r"D:\digital-ref\Digital\src\main"
JAVA = os.path.join(SRC, "java")
LANG = os.path.join(SRC, "resources", "lang")
DIG = os.path.join(SRC, "dig")
TESTRES = r"D:\digital-ref\Digital\src\test\resources"
V31 = r"D:\digital-ref\Digital-v0.31\Digital"
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "inventory.json")

def read(p):
    with io.open(p, "r", encoding="utf-8", errors="replace") as f:
        return f.read()

def load_lang(name):
    p = os.path.join(LANG, name)
    root = ET.parse(p).getroot()
    d = {}
    for s in root.findall("string"):
        n = s.get("name")
        d[n] = s.text if s.text is not None else ""
    return d

lang_en = load_lang("lang_en.xml")
lang_zh = load_lang("lang_zh.xml")

# ---------- 1. ElementTypeDescription declarations ----------
# capture "public static final ElementTypeDescription NAME = <expr>;" up to the ';'
decl_re = re.compile(r"ElementTypeDescription\s+(\w+)\s*=\s*(.*?);", re.S)
ctor_re = re.compile(r"new\s+(\w+)\s*\((.*)", re.S)

elements = []  # list of dicts
for dp, dn, fn in os.walk(JAVA):
    for f in fn:
        if not f.endswith(".java"):
            continue
        p = os.path.join(dp, f)
        txt = read(p)
        if "ElementTypeDescription" not in txt:
            continue
        rel = os.path.relpath(p, JAVA).replace("\\", "/")
        pkg = os.path.dirname(rel).replace("/", ".")
        cls = f[:-5]
        for m in decl_re.finditer(txt):
            field, expr = m.group(1), m.group(2).strip()
            if "new " not in expr:
                continue
            cm = ctor_re.search(expr)
            if not cm:
                continue
            ctor, args = cm.group(1), cm.group(2)
            if ctor in ("ElementTypeDescription", "ElementTypeDescriptionCustom"):
                # determine name & target class
                a = args.strip()
                sm = re.match(r'"([^"]+)"', a)
                if sm:
                    name = sm.group(1)
                    # find class: either X.class later or lambda new X(
                    rest = a[sm.end():]
                else:
                    name = None
                    rest = a
                km = re.search(r"([A-Z]\w*)\.class", rest)
                if km:
                    target = km.group(1)
                    if name is None:
                        name = target
                else:
                    lm = re.search(r"new\s+(\w+)\s*\(", rest)
                    target = lm.group(1) if lm else cls
                    if name is None:
                        name = target
                if ctor == "ElementTypeDescriptionCustom":
                    continue
            elif ctor in ("FanInDescription", "SplitterTypeDescription", "SevenSegTypeDescription"):
                km = re.search(r"([A-Z]\w*)\.class", args)
                target = km.group(1) if km else cls
                name = target
                if ctor == "SevenSegTypeDescription":
                    name = "Seven-Seg"
                    target = "Out"
            else:
                continue
            elements.append(dict(name=name, field=field, java_class=target, declaring_class=cls,
                                 package=pkg, file=rel, ctor=ctor, lang_key="elem_" + name))

# dedupe (same name may be declared twice? keep all)
# lang lookups
for e in elements:
    k = e["lang_key"]
    e["en"] = lang_en.get(k, "")
    e["zh"] = lang_zh.get(k, "")
    e["en_short"] = lang_en.get(k + "_short", "")
    e["zh_short"] = lang_zh.get(k + "_short", "")
    e["en_tt"] = lang_en.get(k + "_tt", "")
    e["zh_tt"] = lang_zh.get(k + "_tt", "")

# ---------- 2. ElementLibrary tree ----------
lib_src = read(os.path.join(JAVA, "de/neemann/digital/draw/library/ElementLibrary.java"))
start = lib_src.index("root = new LibraryNode")
end = lib_src.index("addExternalJarComponents(jarFile);", start)
expr = lib_src[start:end]
# strip // comments (line based) but keep strings intact
expr = "\n".join(re.sub(r"//.*$", "", ln) for ln in expr.split("\n"))
# tokenizer simple recursive parser for: new LibraryNode(Lang.get("key")) .add( ... ) ...
class P:
    def __init__(self, s):
        self.s = s; self.i = 0
    def ws(self):
        while self.i < len(self.s) and self.s[self.i] in " \t\r\n": self.i += 1
    def peek(self, t):
        self.ws(); return self.s.startswith(t, self.i)
    def eat(self, t):
        self.ws()
        if self.s.startswith(t, self.i):
            self.i += len(t); return True
        return False
    def node(self):
        # parse 'new LibraryNode(...)' possibly chained with .add(...)
        self.ws()
        assert self.s.startswith("new LibraryNode(", self.i), self.s[self.i:self.i+40]
        self.i += len("new LibraryNode(")
        # read label expr until matching ')'
        depth = 1; st = self.i
        while depth:
            c = self.s[self.i]
            if c == '(': depth += 1
            elif c == ')': depth -= 1
            self.i += 1
        label_expr = self.s[st:self.i-1]
        lk = re.search(r'Lang\.get\("([^"]+)"\)', label_expr)
        label = lk.group(1) if lk else label_expr
        node = {"label": label, "label_en": lang_en.get(label, ""), "label_zh": lang_zh.get(label, ""), "items": []}
        # chained .add(...) / .setLibrary(this)
        while True:
            self.ws()
            if self.s.startswith(".add(", self.i):
                self.i += 5
                if self.s.startswith("new LibraryNode(", self.i):
                    child = self.node()
                    self.eat(")")
                    node["items"].append(child)
                else:
                    # read until matching ')'
                    depth = 1; st = self.i
                    while depth:
                        c = self.s[self.i]
                        if c == '(': depth += 1
                        elif c == ')': depth -= 1
                        self.i += 1
                    ref = self.s[st:self.i-1].strip()
                    # skip commented-out
                    node["items"].append({"ref": ref})
            elif self.s.startswith(".setLibrary(", self.i):
                depth = 1; self.i += len(".setLibrary(")
                while depth:
                    c = self.s[self.i]
                    if c == '(': depth += 1
                    elif c == ')': depth -= 1
                    self.i += 1
            else:
                break
        return node

parser = P(expr)
parser.i = expr.index("new LibraryNode")
tree = parser.node()

# Build map: declaring class.field -> element
by_field = {}
for e in elements:
    by_field[(e["declaring_class"], e["field"])] = e
    by_field[(e["java_class"], e["field"])] = e

def flatten(node, path):
    out = []
    for it in node["items"]:
        if "ref" in it:
            ref = it["ref"]
            # forms: X.DESCRIPTION or X.YDESCRIPTION
            mm = re.match(r"(\w+)\.(\w+)$", ref)
            if mm:
                e = by_field.get((mm.group(1), mm.group(2)))
                if e:
                    e2 = dict(e)
                    e2["lib_path"] = " / ".join(path + [node["label_en"] or node["label"]])
                    e2["lib_path_en"] = " / ".join(path + [node["label_en"] or node["label"]])
                    out.append(e2)
                else:
                    out.append({"ref": ref, "unresolved": True, "lib_path": " / ".join(path + [node["label_en"] or node["label"]])})
            else:
                out.append({"ref": ref, "unresolved": True, "lib_path": " / ".join(path + [node["label_en"] or node["label"]])})
        else:
            out.extend(flatten(it, path + [node["label_en"] or node["label"]]))
    return out

lib_elements = flatten(tree, [])

# ---------- 3. scan .dig files for elementName ----------
name_re = re.compile(r"<elementName>(.*?)</elementName>")
def scan_digs(root, subdir=""):
    c = Counter()
    files = 0
    base = os.path.join(root, subdir) if subdir else root
    for dp, dn, fn in os.walk(base):
        for f in fn:
            if f.lower().endswith(".dig"):
                files += 1
                txt = read(os.path.join(dp, f))
                for n in name_re.findall(txt):
                    c[n] += 1
    return c, files

main_dig_counts, main_dig_files = scan_digs(DIG)
testres_counts, testres_files = scan_digs(TESTRES)
v31_ex_counts, v31_ex_files = scan_digs(os.path.join(V31, "examples"))
v31_lib_counts, v31_lib_files = scan_digs(os.path.join(V31, "lib"))

# library .dig basenames (master src/main/dig/lib)
lib_dig_files = []
for dp, dn, fn in os.walk(os.path.join(DIG, "lib")):
    for f in fn:
        if f.lower().endswith(".dig"):
            lib_dig_files.append(os.path.relpath(os.path.join(dp, f), os.path.join(DIG, "lib")).replace("\\", "/"))

# old/new consistency check: v0.31 vs master lib folders
v31_lib_basenames = set()
for dp, dn, fn in os.walk(os.path.join(V31, "lib")):
    for f in fn:
        if f.lower().endswith(".dig"):
            v31_lib_basenames.add(f[:-4])
master_lib_basenames = set(os.path.basename(f)[:-4] for f in lib_dig_files)

data = {
    "lang_counts": {"en": len(lang_en), "zh": len(lang_zh)},
    "elements": elements,
    "lib_tree": tree,
    "lib_elements": lib_elements,
    "dig_counts": {
        "master_main": dict(main_dig_counts.most_common()),
        "master_testres": dict(testres_counts.most_common()),
        "v31_examples": dict(v31_ex_counts.most_common()),
        "v31_lib": dict(v31_lib_counts.most_common()),
        "files": {"master_main": main_dig_files, "master_testres": testres_files,
                  "v31_examples": v31_ex_files, "v31_lib": v31_lib_files},
    },
    "lib_dig_files": sorted(lib_dig_files),
    "lib_diff": {"only_v31": sorted(v31_lib_basenames - master_lib_basenames),
                 "only_master": sorted(master_lib_basenames - v31_lib_basenames)},
}
with io.open(OUT, "w", encoding="utf-8") as f:
    json.dump(data, f, ensure_ascii=False, indent=1)

print("elements declared:", len(elements))
print("lib elements resolved:", len([e for e in lib_elements if not e.get('unresolved')]),
      "unresolved:", [e['ref'] for e in lib_elements if e.get('unresolved')])
print("lib dig files:", len(lib_dig_files), "diff v31/master:", data["lib_diff"])
print("dig files:", data["dig_counts"]["files"])
print("lang keys en/zh:", len(lang_en), len(lang_zh))
for e in lib_elements:
    if not e.get("unresolved"):
        print("%-24s %-28s %-40s | %s / %s" % (e["name"], e["java_class"], e["lib_path_en"], e["en"], e["zh"]))
