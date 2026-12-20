# -*- coding: utf-8 -*-
import os, io, re
JAVA = r"D:\digital-ref\Digital\src\main\java"
out = []
for dp, dn, fn in os.walk(JAVA):
    for f in sorted(fn):
        if not f.endswith(".java"):
            continue
        p = os.path.join(dp, f)
        rel = os.path.relpath(p, JAVA).replace("\\", "/")
        t = io.open(p, encoding="utf-8", errors="replace").read()
        m = re.search(r'public\s+(?:abstract\s+|final\s+)?class\s+(\w+)\s+extends\s+([\w<>., ]+?)\s*(?:implements\s+([\w<>., ]+?))?\s*\{', t)
        if not m:
            continue
        base = m.group(2).strip()
        if re.search(r'JFrame|JDialog|JPanel|JComponent|JPopupMenu|AbstractAction|ToolTipAction|TransferHandler|DefaultTreeCellRenderer|ListCellRenderer|TableCellRenderer|TableModel|AbstractTableModel|TreeModel|ComboBoxModel|ListModel|Icon\b|JInternalFrame|BasicCommand|Application|Observer|ButtonGroup|UndoableEdit|FileFilter|FileNameExtensionFilter', base) or 'extends JDialog' in t or 'extends JFrame' in t:
            # javadoc first sentence
            jd = re.search(r'/\*\*(.*?)\*/\s*(?:@\w+[^\n]*\n\s*)*public\s+(?:abstract\s+|final\s+)?class', t, re.S)
            doc = ''
            if jd:
                doc = ' '.join(x.strip(' *\t') for x in jd.group(1).splitlines() if x.strip(' *\t') and not x.strip().startswith('@'))
            out.append(f"{rel}\t{m.group(1)}\textends {base}\t{doc[:160]}")
io.open(r"C:\digital-rs\docs\parity\tools\gui_classes.tsv", "w", encoding="utf-8").write("\n".join(out))
print(len(out), "classes")
