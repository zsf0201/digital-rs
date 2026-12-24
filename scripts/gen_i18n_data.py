#!/usr/bin/env python3
"""Generate the embedded 7-language table for `digital-ui` (I18N-01/02/03).

Reads the reference `lang_*.xml` resources (master d4f2825), fills the 19
keys that are missing in `lang_zh.xml` (D-01, approved), and writes a compact
binary blob (`crates/digital-ui/src/i18n_data/lang.bin`) that `i18n.rs`
embeds with `include_bytes!`.

Binary format (DRIL v1, little endian):
  header:
    0..4   magic "DRIL"
    4..8   version = 1
    8..12  lang_count = 7
    12..16 key_count = N
    16..20 keys_off        offset of the key offset table
    20..24 key_blob_off    offset of the concatenated key bytes
    24..28 lang_off_off    offset of the language table offset array
    28..32 reserved = 0
  lang_off_off:  [u32; 7] offsets of the per-language tables
  keys_off:      [u32; N+1] offsets into key_blob (keys sorted by UTF-8 bytes)
  key_blob:      concatenated UTF-8 keys
  per language table (in order en, de, es, fr, it, pt, zh):
    [u32; N+1] offsets into the string blob
    string blob (UTF-8; empty string = missing translation, falls back to en)

Usage:
  python scripts/gen_i18n_data.py [--lang-dir DIR] [--out FILE]
"""
from __future__ import annotations

import argparse
import os
import re
import struct
import sys
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DEFAULT_LANG_DIR = Path(r"D:\digital-ref\Digital\src\main\resources\lang")
DEFAULT_OUT = ROOT / "crates" / "digital-ui" / "src" / "i18n_data" / "lang.bin"

# Fixed table order; must match `TABLE_ORDER` in crates/digital-ui/src/i18n.rs.
LANGS = ["en", "de", "es", "fr", "it", "pt", "zh"]

# D-01: the 19 keys present in lang_en.xml but missing in lang_zh.xml.
# `msg_testExp_N0_found_N1` deliberately keeps the language-neutral
# "E: {0} / F: {1}" marker so the Chinese CLI value table stays byte-identical
# to the v0.31 oracle (see docs/parity/cli.md §2).
ZH_OVERRIDES: dict[str, str] = {
    "cli_errorRunningCircuit": "运行电路时出错！",
    "cli_help_run": "无界面运行电路。",
    "cli_help_run_dig": "电路文件名。",
    "cli_run_noClock": "电路中没有正在运行的时钟！",
    "elem_RegisterFile": "寄存器堆",
    "err_pinMap_noEqualsfound": "未找到 = ！",
    "key_atf1502Fitter": "ATF15xx 适配器",
    "key_recoverFromOscillation": "发生振荡时，使用随机值继续运行。",
    "key_recoverFromOscillation_tt": "如果设置此选项，发生振荡时仿真行为将变得不可预测且极其缓慢！",
    "key_renameLabels": "复制时递增标识符中的编号。",
    "key_renameLabels_tt": "如果设置，标签以数字结尾的元件在复制时该数字将递增。",
    "key_shapeType_MINIMIZED": "缩小电路",
    "menu_fsm_oneBitPerState": "每个状态一位",
    "menu_fsm_oneBitPerState_tt": "每个状态由单个位或触发器表示",
    "msg_and_N_More": "以及另外 {0} 项。",
    "msg_expressionHelp": (
        "\n        <p>定义表达式时可以使用大多数常见记法：</p>\n"
        "        <p>\n"
        "        与：&quot;&amp;&quot;, &quot;&amp;&amp;&quot;, &quot;*&quot;, &quot;∧&quot;<br/>\n"
        "        或：&quot;|&quot;, &quot;||&quot;, &quot;+&quot;, &quot;∨&quot;, &quot;#&quot;<br/>\n"
        "        异或：&quot;^&quot;, &quot;⊻&quot;<br/>\n"
        "        非：&quot;!&quot;, &quot;~&quot;, &quot;¬&quot;\n"
        "        </p>\n"
        "        <p>与通常一样，与运算优先于或运算和异或运算。</p>\n"
        "        <p>多个表达式可以用 &quot;,&quot; 或 &quot;;&quot; 分隔。\n"
        "        如果要为表达式命名，可以使用 let 命令：&quot;let U=A+B, let V=A*B&quot;。</p>\n"
        "    "
    ),
    "msg_fsmHelp": (
        "\n<html><head></head>\n<body>\n"
        "  <h3>鼠标操作</h3>\n"
        "  <dl>\n"
        "    <dt>创建状态：</dt>\n"
        "    <dd>在空白区域右键单击。</dd>\n"
        "    <dt>创建迁移：</dt>\n"
        "    <dd>在起始状态上按住鼠标右键并拖动到目标状态。</dd>\n"
        "    <dt>删除状态或迁移：</dt>\n"
        "    <dd>将鼠标移到对象上并按 [Del] 键。</dd>\n"
        "    <dt>移动状态或迁移：</dt>\n"
        "    <dd>按住鼠标左键并拖动。</dd>\n"
        "    <dt>编辑状态或迁移：</dt>\n"
        "    <dd>在状态或迁移上右键单击。</dd>\n"
        "  </dl>\n"
        "  <h3>布局辅助功能</h3>\n"
        "  <dl>\n"
        "    <dt>不移动：</dt>\n"
        "    <dd>禁用布局辅助功能。</dd>\n"
        "    <dt>迁移：</dt>\n"
        "    <dd>布局辅助功能会移动迁移箭头以避免重叠。</dd>\n"
        "    <dt>迁移+状态：</dt>\n"
        "    <dd>布局辅助功能会同时移动状态和迁移，以帮助形成均衡的布局。</dd>\n"
        "  </dl>\n"
        "  <h3>迁移的语义</h3>\n"
        "  为简化确定性自动机的生成，无条件迁移会以特殊方式处理：\n"
        "  只有当没有其他迁移满足迁移条件时，才会执行无条件迁移。\n"
        "  因此，同一个状态可以同时拥有无条件迁移和条件迁移。\n"
        "  无条件迁移决定了当没有其他迁移条件满足时，状态机将转移到哪个状态。\n"
        "  如果某个状态没有无条件迁移，那么当没有其他迁移条件满足时，状态机将停留在该状态。\n"
        "</body></html>"
    ),
    "msg_testExp_N0_found_N1": "E: {0} / F: {1}",
    "msg_testVectorHelp": (
        "<html>\n"
        "    <head><style>pre { background-color: #E0E0E0;}</style></head>\n"
        "    <body>\n"
        "<h3>概述</h3>\n"
        "<p>第一行必须包含输入和输出的名称。\n"
        "后续各行包含期望值。\n"
        "'X' 表示无关项，'Z' 表示高阻值。\n"
        "如果使用 'C'，则首先设置所有其他值，然后执行一个时钟周期，再比较\n"
        "各值。因此测试时序逻辑会更加容易。\n"
        "以井号（'#'）开头的行是注释。</p>\n"
        "\n"
        "<p>因此，一个 2 位计数器的测试可以写成这样：</p>\n"
        "\n"
        "<pre>\n"
        "C Q1 Q0\n"
        "0 0  0\n"
        "C 0  1\n"
        "C 1  0\n"
        "C 1  1\n"
        "C 0  0\n"
        "</pre>\n"
        "\n"
        "<p>测试通过 运行->运行测试 执行。</p>\n"
        "<p>\n"
        "为了更方便地创建大量测试向量，提供了 'repeat([n])' 语句：\n"
        "如果一行以 'repeat([n])' 开头，则会生成 [n] 行测试行。\n"
        "变量 'n' 可用于生成测试数据。使用 'repeat(16)' 会创建\n"
        "16 行，其中 n 从 0 到 15。如果有多个位输入，\n"
        "并且需要将它们一起设置为一个二进制值，可以使用\n"
        "'bits([bits], [value])' 语句。它用于生成 [value] 的 [bits] 位。</p>\n"
        "\n"
        "<p>下面的示例测试一个 4 位加法器：</p>\n"
        "\n"
        "<pre>\n"
        "           C_i-1  A_3 A_2 A_1 A_0  B_3 B_2 B_1 B_0  C_i S_3 S_2 S_1 S_0\n"
        "repeat(256)  0    bits(4,n>>4)     bits(4,n)        bits(5,(n>>4)+(n&15))\n"
        "repeat(256)  1    bits(4,n>>4)     bits(4,n)        bits(5,(n>>4)+(n&15)+1)\n"
        "</pre>\n"
        "\n"
        "<p>输入信号是进位输入（C_i-1）以及八个输入位 A_3-A_0 和 B_3-B_0。\n"
        "4 个输入位由 'bits' 指令生成。结果（C_i, S_3-S_0）同样由\n"
        "'bits' 指令生成。\n"
        "第一行中 C_i-1 = 0，下一行中 C_i-1 = 1。\n"
        "这样会生成 512 行测试行，覆盖所有可能的输入组合。</p>\n"
        "<p>如果需要重复多行，或者需要嵌套循环，可以使用 loop\n"
        "语句。上面的示例也可以写成如下形式：</p>\n"
        "\n"
        "<pre>\n"
        "           C_i-1  A_3 A_2 A_1 A_0  B_3 B_2 B_1 B_0  C_i S_3 S_2 S_1 S_0\n"
        "loop(a,16)\n"
        "  loop(b,16)\n"
        "             0    bits(4,a)        bits(4,b)        bits(5,a+b)\n"
        "             1    bits(4,a)        bits(4,b)        bits(5,a+b+1)\n"
        "  end loop\n"
        "end loop\n"
        "</pre>\n"
        "\n"
        "<p>在某些情况下，可能需要根据电路的初始状态做出反应。\n"
        "因此可以在测试用例中使用电路中提供的信号。例如，如果要测试一个\n"
        "从不确定状态开始的计数器，可以将其时钟驱动到确定状态：</p>\n"
        "\n"
        "<pre>C Q_3 Q_2 Q_1 Q_0\n"
        "\n"
        "# clock counter to 1111\n"
        "while(!(Q_3 & Q_2 & Q_1 & Q_0))\n"
        "C x x x x\n"
        "end while\n"
        "\n"
        "# start the test execution\n"
        "repeat(16) C bits(4,n)\n"
        "</pre>\n"
        "\n"
        "<p>在测试用例中生成随机数可能会很有帮助。\n"
        "可以使用函数 'random([n])' 创建随机数。生成的数大于\n"
        "等于零且小于 [n]。以 16 位乘法器为例，\n"
        "无法执行完整测试，因为它有 2^32 种输入组合。\n"
        "一个对 100000 个随机数进行乘法的回归测试可以写成：</p>\n"
        "\n"
        "<pre>\n"
        "   A    B      Y\n"
        "loop(i,100000)\n"
        "  let a = random(1&lt;&lt;16);\n"
        "  let b = random(1&lt;&lt;16);\n"
        "  (a)  (b)   (a*b)\n"
        "end loop\n"
        "</pre>\n"
        "\n"
        "<p>允许高阻态作为值的输入也可以用作测试输出。\n"
        "在这种情况下，可以使用信号名加上后缀 \"_out\" 来读回并检查当前值。\n"
        "为此，相应的输入必须设置为高阻态（'Z'）。</p>\n"
        "\n"
        "<pre>OE CLK D D_out\n"
        "0   0  0 0\n"
        "0   C  1 1\n"
        "1   0  z 1\n"
        "0   C  0 0\n"
        "1   0  z 0\n"
        "</pre>\n"
        "\n"
        "<p>该测试对应的电路只有一个输入 'D'，但它可以处于高阻态。\n"
        "因此在这种情况下也可以使用信号 'D_out' 来检查该值。</p>\n"
        "\n"
        "<p>在特殊情况下，可能希望使用电路提供的信号来派生一个新信号，\n"
        "然后对其进行测试。例如，一个多位的总线信号，只希望测试其中\n"
        "某一位，而其余位对测试没有影响。在这种情况下，可以在测试中\n"
        "生成一个新信号，其中只包含这一位，从而为该位定义测试。</p>\n"
        "<p>这通过 'declare' 语句完成：</p>\n"
        "<pre>A B Bit\n"
        "\n"
        "declare Bit = (Bus>>3)&1;\n"
        "\n"
        "0 0  0\n"
        "0 1  0\n"
        "1 0  1\n"
        "1 1  0\n"
        "</pre>\n"
        "<p>在此示例中，第 3 位从 'Bus' 信号中分离出来，并作为\n"
        "'Bit' 信号提供给测试使用。电路本身并不包含输出 'Bit'。</p>\n"
        "<h3>函数</h3>\n"
        "<p>可用的函数有：\n"
        "<dl>\n"
        "<dt>signExt([bits],[value])</dt>\n"
        "<dd>在保持符号的同时将值 [value] 扩展到 [bits] 位。</dd>\n"
        "<dt>random([max])</dt>\n"
        "<dd>返回一个整数随机数。最大值由 [max] 指定。</dd>\n"
        "<dt>ite([cond],[then],[else])</dt>\n"
        "<dd>如果条件 [cond] 为真，则返回值 [then]，否则返回值 [else]。</dd>\n"
        "</dl>\n"
        "</p>\n"
        "\n"
        "<h3>处理器</h3>\n"
        "<p>如果要测试处理器，通常需要对处理器进行初始化。\n"
        "可以在测试用例内部执行该初始化。\n"
        "这样，一个电路中可以包含多个测试，每个测试都可以使用自己的初始化。\n"
        "有三条指令可用于执行初始化：</p>\n"
        "<ul>\n"
        "<li>'program' 语句可用于覆盖处理器的程序存储器。\n"
        "指令 <pre>program(0x8000,0x2d11,0x8000,0x2f21)</pre> 将四个字写入\n"
        "程序存储器的开头。所有其他字都被设置为零。</li>.\n"
        "<li>'memory' 指令可用于写入 RAM 元件：\n"
        "<pre>memory mem(3)=7;</pre>\n"
        "此示例将 7 写入标签为 'mem' 的存储器地址 3 处。</li>\n"
        "<li> 带标签的寄存器可以用 'init' 语句覆盖。\n"
        "<pre>init R0=22;</pre>\n"
        "此指令将标签为 'R0' 的寄存器覆盖为值 22。</li>\n"
        "</ul>\n"
        "<p>需要注意的是，所有使用的初始化只在测试执行前应用一次。\n"
        "这些语句在测试用例中的位置无关紧要。\n"
        "但是，它们不能出现在列出信号名称的表头行之前。</p>.\n"
        "</body></html>"
    ),
}

PLACEHOLDER = re.compile(r"\{(\d+)\}")


def load_xml(path: Path) -> dict[str, str]:
    root = ET.parse(path).getroot()
    out: dict[str, str] = {}
    for e in root.findall("string"):
        name = e.get("name")
        if name is None:
            continue
        if name in out:
            raise SystemExit(f"duplicate key {name!r} in {path}")
        out[name] = e.text or ""
    return out


def placeholders(text: str) -> set[str]:
    return set(PLACEHOLDER.findall(text))


def build(lang_dir: Path) -> bytes:
    tables: dict[str, dict[str, str]] = {}
    for lang in LANGS:
        path = lang_dir / f"lang_{lang}.xml"
        if not path.exists():
            raise SystemExit(f"missing language file: {path}")
        tables[lang] = load_xml(path)

    en = tables["en"]
    keys = sorted(en.keys(), key=lambda k: k.encode("utf-8"))
    if len(keys) != len(set(keys)):
        raise SystemExit("duplicate keys in lang_en.xml")

    # D-01: fill the 19 missing zh keys; refuse to overwrite existing ones.
    zh = tables["zh"]
    for key, value in ZH_OVERRIDES.items():
        if key not in en:
            raise SystemExit(f"zh override {key!r} is not an en key")
        if key in zh and zh[key].strip():
            raise SystemExit(f"zh override {key!r} already exists in lang_zh.xml")
        zh[key] = value

    # Validate: en complete, zh complete (D-01), placeholders match en for
    # every non-empty translation, no empty en/zh strings.
    errors: list[str] = []
    for key in keys:
        if not en[key].strip():
            errors.append(f"empty en: {key}")
        if not zh.get(key, "").strip():
            errors.append(f"empty zh: {key}")
        en_ph = placeholders(en[key])
        for lang in LANGS:
            value = tables[lang].get(key, "")
            if not value.strip():
                continue
            ph = placeholders(value)
            if ph != en_ph:
                errors.append(
                    f"placeholder mismatch {lang}/{key}: en={sorted(en_ph)} {lang}={sorted(ph)}"
                )
    if errors:
        raise SystemExit("\n".join(errors))

    key_blob = b"".join(k.encode("utf-8") for k in keys)
    key_offsets = [0]
    for k in keys:
        key_offsets.append(key_offsets[-1] + len(k.encode("utf-8")))

    lang_blobs: list[bytes] = []
    lang_offsets: list[list[int]] = []
    for lang in LANGS:
        blob = bytearray()
        offs = [0]
        for key in keys:
            s = tables[lang].get(key, "")
            blob.extend(s.encode("utf-8"))
            offs.append(len(blob))
        lang_blobs.append(bytes(blob))
        lang_offsets.append(offs)

    n = len(keys)
    lang_count = len(LANGS)
    header_size = 32
    lang_off_off = header_size
    keys_off = lang_off_off + 4 * lang_count
    key_blob_off = keys_off + 4 * (n + 1)
    cursor = key_blob_off + len(key_blob)
    # align to 4 bytes
    cursor = (cursor + 3) & ~3
    lang_table_offsets: list[int] = []
    for blob in lang_blobs:
        lang_table_offsets.append(cursor)
        cursor += 4 * (n + 1) + len(blob)
        cursor = (cursor + 3) & ~3

    out = bytearray(cursor)
    out[0:4] = b"DRIL"
    struct.pack_into(
        "<IIIIIII",
        out,
        4,
        1,
        lang_count,
        n,
        keys_off,
        key_blob_off,
        lang_off_off,
        0,
    )
    struct.pack_into(f"<{lang_count}I", out, lang_off_off, *lang_table_offsets)
    struct.pack_into(f"<{n + 1}I", out, keys_off, *key_offsets)
    out[key_blob_off : key_blob_off + len(key_blob)] = key_blob
    for i, blob in enumerate(lang_blobs):
        base = lang_table_offsets[i]
        struct.pack_into(f"<{n + 1}I", out, base, *lang_offsets[i])
        out[base + 4 * (n + 1) : base + 4 * (n + 1) + len(blob)] = blob
    return bytes(out)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--lang-dir", type=Path, default=DEFAULT_LANG_DIR)
    ap.add_argument("--out", type=Path, default=DEFAULT_OUT)
    args = ap.parse_args()
    data = build(args.lang_dir)
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_bytes(data)
    print(f"wrote {args.out} ({len(data)} bytes)")
    return 0


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    raise SystemExit(main())
