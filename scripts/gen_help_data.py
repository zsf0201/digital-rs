#!/usr/bin/env python3
"""Generate the offline help centre data (SUP-12 / COMP-14).

Inputs (all in-repo except the reference lang XMLs, which are read through the
already-generated `lang.bin`):
  - docs/parity/components.csv            241 components (names/help/category)
  - crates/digital-ui/src/i18n_data/lang.bin  pin descriptions (`elem_*_pin_*`),
                                           `msg_testVectorHelp`, `msg_fsmHelp`,
                                           `msg_expressionHelp`, `cli_help_*`,
                                           `err_*` / `cli_*` messages (en + zh)
  - docs/parity/shortcuts.md              shortcuts & mouse interactions
  - docs/parity/cli.md                    CLI subcommands, arguments, exit codes
  - docs/parity/test-corpus.md            test vector language & corpus
  - D:\\digital-ref\\Digital-v0.31\\Digital\\examples  (optional) example links

Output:
  crates/digital-ui/src/help_data/help.json
  crates/digital-ui/src/help_data/help_index.bin  (precomputed inverted index)

Usage:
  python scripts/gen_help_data.py [--examples-dir DIR] [--out FILE] [--index-out FILE]
"""
from __future__ import annotations

import argparse
import csv
import html
import json
import re
import struct
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_lang  # noqa: E402

DEFAULT_LANG_DATA = ROOT / "crates" / "digital-ui" / "src" / "i18n_data" / "lang.bin"
DEFAULT_OUT = ROOT / "crates" / "digital-ui" / "src" / "help_data" / "help.json"
DEFAULT_EXAMPLES = Path(r"D:\digital-ref\Digital-v0.31\Digital\examples")

# ---------------------------------------------------------------------------
# Chinese translations for the 132 library circuits / include fragments
# (components.csv only carries the English Description attribute).
# ---------------------------------------------------------------------------
LIB_ZH: dict[str, str] = {
    "74147": "10线-4线优先编码器",
    "74148": "8线-3线优先编码器",
    "74181": "4位算术逻辑单元",
    "74182": "先行进位发生器",
    "74198": "8位移位寄存器",
    "74280": "9位奇偶校验生成/校验器",
    "74283": "4位二进制全加器（另一种引脚排列）",
    "74381": "4位算术逻辑单元（高速扩展）",
    "74382": "4位算术逻辑单元（带行波进位输出）",
    "74682": "8位数字比较器",
    "74688": "8位恒等比较器",
    "7480": "带互补输入和互补和输出的门控全加器",
    "7482": "2位二进制全加器",
    "7483": "4位二进制全加器",
    "7483Real": "4位二进制全加器（真实门级实现）",
    "7485": "4位比较器",
    "7400": "四路2输入与非门",
    "7401": "四路2输入与非门（集电极开路输出）",
    "7402": "四路2输入或非门",
    "7403": "四路2输入与非门（集电极开路输出，引脚排列与7401不同）",
    "7404": "六路反相器",
    "7405": "六路反相器（集电极开路输出）",
    "7408": "四路2输入与门",
    "7409": "四路2输入与门（集电极开路输出）",
    "7410": "三路3输入与非门",
    "7411": "三路3输入与门",
    "7412": "三路3输入与非门（集电极开路输出）",
    "7413": "双路4输入与非门（施密特触发）",
    "74133": "13输入与非门",
    "7414": "六路反相器（施密特触发）",
    "7415": "三路3输入与门（集电极开路输出）",
    "7420": "双路4输入与非门",
    "7421": "双路4输入与门",
    "7425": "双路4输入或非门（带选通）",
    "74260": "双路5输入或非门",
    "74266": "四路2输入同或门（集电极开路输出）",
    "7427": "三路3输入或非门",
    "7428": "四路2输入或非缓冲器",
    "7430": "8输入与非门",
    "7432": "四路2输入或门",
    "7434": "六路缓冲器",
    "7440": "双路4输入与非缓冲器",
    "744002": "双路4输入或非门",
    "744075": "三路3输入或门",
    "7451": "2输入/3输入与或非门",
    "7454": "2-3-2-3线与或非门",
    "7455": "双路4输入与或非门",
    "7458": "双路与或门",
    "747266": "四路2输入同或门",
    "74804": "六路2输入与非门",
    "74805": "六路2输入或非门",
    "74808": "六路2输入与门",
    "74832": "六路2输入或门",
    "7486": "四路2输入异或门",
    "74160": "十进制同步计数器（异步清零）",
    "74161": "十六进制同步计数器（异步清零）",
    "74162": "十进制同步计数器",
    "74162Real": "十进制同步计数器（真实门级实现）",
    "74163": "十六进制同步计数器",
    "74190": "可预置同步4位BCD加/减计数器",
    "74191": "可预置同步4位二进制加/减计数器",
    "74193": "同步4位加/减二进制计数器（双时钟）",
    "744017": "约翰逊十进制计数器（10个译码输出）",
    "74590": "8位二进制计数器（带三态输出寄存器）",
    "74779-inc": "74779 的触发器部分",
    "74779": "8位双向二进制计数器（三态输出）",
    "7490": "异步二-五-十进制加法计数器",
    "7493": "4位二进制计数器。将 QA 连接到 CKB 并在 CKA 输入时钟可构成完整4位计数器；将 QB 连接到 R1、QD 连接到 R2 可构成 BCD 计数器。",
    "74247": "BCD 到 7 段译码器（低电平有效，6 和 9 带尾）",
    "74248": "BCD 到 7 段译码器（高电平有效，6 和 9 带尾）",
    "7447": "BCD 到 7 段译码器（低电平有效）",
    "7448": "BCD 到 7 段译码器（高电平有效）",
    "7406": "六路反相缓冲器（集电极开路输出）",
    "7407": "六路缓冲器（集电极开路输出）",
    "74125": "四路总线缓冲门（三态输出，低电平有效输出使能）",
    "74126": "四路总线缓冲门（三态输出，高电平有效输出使能）",
    "7416": "六路反相缓冲器（集电极开路输出，与7406相同）",
    "7417": "六路缓冲器（集电极开路输出，与7407相同）",
    "74244": "八路三态缓冲器/线驱动器/线接收器",
    "74245": "八路总线收发器（三态输出）",
    "74540": "八路缓冲器/线驱动器（反相）",
    "74541": "八路缓冲器/线驱动器",
    "74107": "双路 J-K 触发器（带清零）",
    "74109": "双路 J-非K 触发器（带置位和复位，上升沿触发）",
    "74112": "双路 J-K 下降沿触发触发器（带清零和预置）",
    "74116": "双路4位 D 型锁存器",
    "74173": "四路三态 D 触发器（公共时钟和复位）",
    "74174": "六路 D 触发器",
    "74175": "四路 D 触发器",
    "74273": "八路 D 型触发器（带清零）",
    "74373-D-inc": "透明 D 锁存器",
    "74373": "八路透明锁存器",
    "74374": "八路上升沿触发触发器",
    "74377": "八路 D 触发器（带使能）",
    "74573": "八路透明锁存器（引脚排列与74373不同）",
    "74574": "八路上升沿触发触发器（引脚排列与74374不同）",
    "7474": "双路 D 触发器",
    "7476": "双路 J-K 触发器（带预置和清零）",
    "74189": "64位随机存取存储器（三态输出）",
    "7440105": "4位×16字 FIFO 寄存器",
    "74670-D-inc": "无时钟4位 D 锁存器",
    "74670": "三态4×4寄存器堆",
    "7489": "64位 RAM",
    "74138": "3线-8线译码器/解复用器（反相输出）",
    "74139": "双路2线-4线译码器/解复用器",
    "74150": "4线-16线数据选择器/多路复用器",
    "74151": "3线-8线数据选择器/多路复用器",
    "74153": "双路4线-1线数据选择器/多路复用器",
    "74154": "4线-16线译码器/解复用器",
    "74157": "四路2线-1线数据选择器/多路复用器",
    "74238": "3线-8线译码器/解复用器",
    "74253": "双路三态4线-1线数据选择器/多路复用器",
    "74257": "四路2线-1线数据选择器/多路复用器（三态输出）",
    "7442": "4线 BCD 到 10线十进制译码器",
    "74164": "8位并行输出串行移位寄存器（异步清零）",
    "74165": "并行加载8位移位寄存器",
    "74166": "8位并行输入/串行输出移位寄存器",
    "74194": "4位双向通用移位寄存器",
    "74194real": "4位双向通用移位寄存器（数据手册实现）",
    "74299": "8输入通用移位/存储寄存器（公共并行 I/O 引脚）",
    "74595": "8位移位寄存器（带三态输出寄存器）",
    "27c801": "8 Mbit（1Mb×8）UV EPROM",
    "28c010": "1 Mbit（128K×8）分页并行 EEPROM；未实现写结束检测的数据轮询！",
    "28c16": "16K（2K×8）并行 EEPROM；未实现写结束检测的数据轮询！",
    "28c256": "256K（32K×8）分页并行 EEPROM；未实现写结束检测的数据轮询！",
    "28c512": "512K位（64K×8）CMOS 并行 EEPROM；未实现写结束检测的数据轮询！",
    "28c64": "64K（8K×8）并行 EEPROM；未实现写结束检测的数据轮询！",
    "A623308A": "8K×8 位 CMOS SRAM",
    "RAM32Bit": "32位存储器，支持字节访问，可处理非对齐内存地址。",
    "outDataGen-inc": "将输出字节循环移位到正确顺序。",
    "strDataGen-inc": "将字节循环移位以匹配正确的 RAM 元件。",
    "strGen-inc": "生成四个存储使能信号。",
}

CAT_ZH = {
    "Arithmetic": "算术",
    "Flip-Flops": "触发器",
    "IO": "输入输出",
    "IO / Displays": "输入输出 / 显示",
    "IO / Mechanical": "输入输出 / 机械",
    "IO / Peripherals": "输入输出 / 外设",
    "Logic": "逻辑",
    "Memory": "存储器",
    "Memory / EEPROM": "存储器 / EEPROM",
    "Memory / RAM": "存储器 / RAM",
    "Misc.": "其他",
    "Misc. / Decoration": "其他 / 装饰",
    "Misc. / Generic": "其他 / 通用",
    "Misc. / VHDL / Verilog": "其他 / VHDL / Verilog",
    "Plexers": "复用器",
    "Switches": "开关",
    "Wires": "导线",
    "": "其他",
}

LIB_SUB = {
    "arithmetic": ("Arithmetic", "算术"),
    "basic": ("Basic Gates", "基础门"),
    "counter": ("Counter", "计数器"),
    "display": ("Display", "显示"),
    "driver": ("Driver", "驱动器"),
    "flipflops": ("Flip-Flops", "触发器"),
    "memory": ("Memory", "存储器"),
    "plexers": ("Plexers", "复用器"),
    "shift register": ("Shift Register", "移位寄存器"),
}

# Common search aliases for built-in components (English + Chinese).  The
# parity CSV only carries the canonical name/title, so users searching for
# "flip flop", "and gate" or "多路复用器" would otherwise rank a library
# circuit above the canonical element.
EXTRA_ALIASES: dict[str, list[str]] = {
    "Add": ["adder", "full adder", "加法器", "全加器"],
    "Sub": ["subtractor", "减法器"],
    "Mul": ["multiplier", "乘法器"],
    "Div": ["divider", "除法器"],
    "Neg": ["negator", "negation", "取反", "求补"],
    "And": ["and gate", "与门"],
    "NAnd": ["nand gate", "与非门"],
    "NOr": ["nor gate", "或非门"],
    "Not": ["not gate", "inverter", "非门", "反相器"],
    "Or": ["or gate", "或门"],
    "XNOr": ["xnor gate", "同或门"],
    "XOr": ["xor gate", "异或门"],
    "D_FF": ["flip flop", "flip-flop", "d flip flop", "d flip-flop", "触发器", "d 触发器"],
    "D_FF_AS": ["flip flop", "flip-flop", "d flip flop", "触发器"],
    "JK_FF": ["flip flop", "flip-flop", "jk flip flop", "触发器"],
    "JK_FF_AS": ["flip flop", "flip-flop", "jk flip flop", "触发器"],
    "RS_FF": ["flip flop", "flip-flop", "sr flip flop", "rs flip flop", "触发器"],
    "RS_FF_AS": ["flip flop", "flip-flop", "sr flip flop", "触发器"],
    "T_FF": ["flip flop", "flip-flop", "t flip flop", "触发器"],
    "Register": ["register", "寄存器"],
    "RegisterFile": ["register file", "寄存器堆", "寄存器文件"],
    "Counter": ["counter", "计数器"],
    "CounterPreset": ["counter", "preset counter", "计数器"],
    "Clock": ["clock", "时钟"],
    "Tunnel": ["tunnel", "隧道"],
    "Splitter": ["splitter", "分线器"],
    "BusSplitter": ["bus splitter", "总线分线器"],
    "Multiplexer": ["multiplexer", "mux", "多路复用器", "多路选择器"],
    "Demultiplexer": ["demultiplexer", "demux", "解复用器", "数据分配器"],
    "Decoder": ["decoder", "译码器"],
    "PriorityEncoder": ["priority encoder", "优先编码器"],
    "Comparator": ["comparator", "比较器"],
    "LookUpTable": ["lookup table", "lut", "查找表"],
    "ROM": ["rom", "read only memory", "只读存储器"],
    "RAMSinglePort": ["ram", "memory", "随机存储器", "内存"],
    "RAMDualPort": ["ram", "memory", "随机存储器", "内存"],
    "EEPROM": ["eeprom", "电可擦除可编程只读存储器"],
    "Seven-Seg": ["seven segment", "7 segment", "七段数码管", "7段数码管"],
    "Seven-Seg-Hex": ["seven segment", "7 segment", "七段数码管", "7段数码管"],
    "SixteenSeg": ["sixteen segment", "16 segment", "十六段数码管"],
    "LED": ["led", "light emitting diode", "发光二极管"],
    "RGBLED": ["rgb led", "rgb led", "彩色发光二极管"],
    "LightBulb": ["light bulb", "lamp", "灯泡"],
    "Probe": ["probe", "探针"],
    "Button": ["button", "push button", "按钮"],
    "DipSwitch": ["dip switch", "switch", "拨码开关", "开关"],
    "Switch": ["switch", "开关"],
    "Ground": ["ground", "gnd", "地"],
    "VDD": ["vdd", "power", "supply", "电源"],
    "PowerSupply": ["power supply", "电源"],
    "Const": ["constant", "常量"],
    "In": ["input", "输入"],
    "Out": ["output", "输出"],
    "Testcase": ["testcase", "test case", "测试用例"],
    "Data": ["data", "数据"],
    "ScopeTrigger": ["scope trigger", "oscilloscope trigger", "示波器触发"],
    "External": ["external", "vhdl", "verilog", "外部"],
    "Diode": ["diode", "二极管"],
    "Fuse": ["fuse", "保险丝"],
    "Relay": ["relay", "继电器"],
    "BitCount": ["bit count", "popcount", "位计数"],
    "BitExtender": ["bit extender", "sign extender", "位扩展器"],
    "BarrelShifter": ["barrel shifter", "桶形移位器"],
    "BitSelector": ["bit selector", "位选择器"],
    "Delay": ["delay", "延迟"],
    "Reset": ["reset", "复位"],
    "Stop": ["stop", "停止"],
    "Break": ["break", "中断"],
    "Terminal": ["terminal", "终端"],
    "Keyboard": ["keyboard", "键盘"],
    "VGA": ["vga", "显示"],
    "GenericCode": ["generic code", "通用代码"],
    "GenericInitCode": ["generic init code", "通用初始化代码"],
}

# ---------------------------------------------------------------------------
# English translations for the Chinese parity docs (shortcuts/cli/test-corpus)
# ---------------------------------------------------------------------------
SHORTCUT_EN: dict[tuple[int, str], tuple[str, str]] = {
    (1, "Ctrl+N"): ("New circuit", "Any focus in the window; asks to confirm when unsaved."),
    (1, "Ctrl+O"): ("Open file", "Open dialog accepts .dig / .fsm / .tru (v0.31)."),
    (1, "Ctrl+S"): ("Save", "Falls back to Save As when no file name is set."),
    (1, "Ctrl+Z"): ("Undo", 'Canvas focus; no-op when greyed out; tooltip shows "Undo: <action>".'),
    (1, "Ctrl+Y"): ("Redo", "Canvas focus."),
    (1, "Ctrl+F"): ("Find", "Focuses the search field and highlights matching elements."),
    (1, "Ctrl+A"): ("Select all", "Canvas focus, unlocked."),
    (1, "Ctrl+X"): ("Cut", "Selection present, unlocked, not running."),
    (1, "Ctrl+C"): ("Copy", "Selection present, unlocked, not running."),
    (1, "Ctrl+V"): ("Paste", "Clipboard text parses as circuit elements; enters insert-copy mode."),
    (1, "Ctrl+D"): ("Duplicate", "Does not touch the system clipboard; enters duplicate placement mode."),
    (1, "Del / Backspace"): ("Delete selection", "Canvas focus, unlocked; same in FSM editor and truth table."),
    (1, "F1"): ("Fit to window / maximize canvas", "Canvas focus; recomputes zoom so the whole circuit is visible."),
    (1, "Ctrl++"): ("Zoom in", "Each step ×1/0.9; Ctrl+= also works when SETTINGS_USE_EQUALS_KEY is set."),
    (1, "Ctrl+-"): ("Zoom out", "Each step ×0.9."),
    (1, "F4"): ("Toggle presentation mode", "Hides toolbar/component tree/status bar; leaves only the canvas."),
    (1, "F5"): ("Show/hide component tree", "Synchronized with the toolbar checkbox."),
    (1, "Space"): ("Start/stop simulation", "Bound on the canvas InputMap (canvas focus); starts when model == null, otherwise stops."),
    (1, "F8"): ("Run tests of current circuit", "Requires test vectors; disabled while running."),
    (1, "F11"): ("Run all tests in directory", "Requires a saved file (uses its directory)."),
    (1, "F6"): ("Data table", "Available after run/step."),
    (1, "F9"): ("Analyse (truth table)", "Stopped state."),
    (1, "L"): ("Repeat last insertion", "Canvas focus, not running; no-op without history."),
    (1, "C"): ("Single clock step", "Canvas focus, real-time clock not running; only valid with exactly one clock; semantics differ slightly in running/microstep/stopped states."),
    (2, "R"): ("Rotate", "Rotates the element being placed (90°), the selected/hovered element, or toggles wire direction; active on the hovered element in MouseControllerNormal."),
    (2, "F"): ("Flip wire", "Only toggles the corner direction in rectangular wire mode (MouseControllerWireRect) when a corner exists."),
    (2, "S"): ("Split wire", "Inserts a node on the hovered wire at a grid point and splits it into two segments (MouseControllerWireSplit); also works in wire mode."),
    (2, "D"): ("Toggle wire mode", "Rectangular (rect, default) ↔ diagonal (diag)."),
    (2, "Esc"): ("Cancel / back to normal mode", "Leaves placement, wire, marquee, move and all other temporary controllers; returns to MouseControllerNormal."),
    (2, "T"): ("Place tunnel", "Creates a Tunnel and enters placement mode; after clicking, asks for a name or auto-names as in the original."),
    (2, "Q"): ("Pipette copy", "Copies the hovered element into placement mode without modifying the original."),
    (2, "Ctrl+Q"): ("Pipette replace", "Replaces the hovered element with a default-attribute copy of the same type (position/wiring semantics follow MouseControllerPipette); new in v0.30."),
    (2, "P"): ("Program / blow", "Toggles BLOWN on programmable elements (Diode/FGNFET/FGPFET) and CLOSED on Switch; still works in locked circuits."),
    (2, "+ / -"): ("Adjust input count / constant value", "Changes the input count of hovered elements with INPUT_COUNT (And/Or/XOr/NAnd/NOr…, within min/max); for Const, ±1 modulo bit width."),
    (2, "Del / Backspace"): ("Delete selection", "Same as above."),
    (2, "0–9"): ("Restore view slot n", "No modifier; restores zoom/pan saved with Ctrl+n (TransformHolder)."),
    (2, "Ctrl+0–Ctrl+9"): ("Save view slot n", "Writes circuit attribute TransformHolder as an undoable modification."),
    (2, "Ctrl+Z / Ctrl+Y"): ("Undo / redo", "See §1."),
    (2, "Ctrl+A"): ("Select all", "Selects all movable elements (wires + elements)."),
    (2, "Ctrl+D"): ("Duplicate", "See §1."),
    (2, "Ctrl+X/C/V"): ("Cut / copy / paste", "See §1."),
    (4, "Space"): ("Start / stop", "Canvas focus. Start: builds the model, runs CHECKBURN, enters running state (starts clock threads for real-time clocks). Stop: model.close(), back to edit state."),
    (4, "V"): ("Step / microstep", "Running/microstep/step state and doMicroStep available. model.doMicroStep(false): advances to a new stable state (may span several gate delays)."),
    (4, "B"): ("Run to break (microstep granularity)", "Same state requirements. model.runToBreakMicro(...): executes microsteps until a Break element or timeout (RUN_TO_BREAK_TIMEOUT)."),
    (4, "G"): ("Run microstep", "Stopped state. Starts the simulation in microstep mode (runModelMicroState); V/B become available afterwards."),
    (4, "F7"): ("Fast-forward to break", "Running state. model.runToBreak(...): propagates quickly to Break or stability."),
    (4, "C"): ("Single clock step", "Canvas focus, real-time clock not running. Toggles the only clock and propagates (see §1)."),
    (4, "F6"): ("Data table", "After running. Opens ValueTableDialog according to the current event type (STEP or MICROSTEP)."),
    (4, "F8"): ("Run tests", "Stopped state. Executes all Testcase elements and opens ValueTableDialog."),
    (4, "F9"): ("Analyse", "Stopped state. ModelAnalyser → TableDialog."),
    (4, "F4 / F5"): ("Presentation mode / component tree", "Any state; see §1."),
    (5, "Ctrl+N"): ("New FSM", "FSMFrame.java:199"),
    (5, "Ctrl+O"): ("Open .fsm", "FSMFrame.java:211"),
    (5, "Ctrl+S"): ("Save", "FSMFrame.java:233"),
    (5, "F1"): ("Fit to window", "fitFSM (FSMFrame.java:355)"),
    (5, "Ctrl++"): ("Zoom in", "÷0.9 (FSMFrame.java:361–364)"),
    (5, "Ctrl+-"): ("Zoom out", "×0.9 (FSMFrame.java:372–374)"),
    (5, "Del / Backspace"): ("Delete hovered state or transition", "FSMComponent.java:167–168"),
}

LIBRARY_EN = [
    ("Click/expand tree node", "Shows subdirectories; the tree combines the lib/ filesystem with the built-in Components tree."),
    ("Double-click element", "Inserts it into the canvas (same as InsertAction, enters placement mode)."),
    ("Search box input", "Incrementally filters the component tree (TextSearchFilter) by name/keyword/description."),
    ("Tree context menu/tools", 'Original tree options such as "sort alphabetically" (gui/components/tree/*).'),
    ("defaultTreeSelect setting", "Controls the default selection strategy of the component tree (default element for first insertion)."),
    ("L", "Repeat last insertion (canvas focus); unrelated to the tree."),
]

FSM_MOUSE_EN = [
    ("Right-click empty area", "Creates a new state (msg_fsmNewState, default name S<n>, placed at the click position)."),
    ("Right-drag from start state to target state", "Creates a transition (msg_fsmTransition)."),
    ("Hover state/transition and press Del/Backspace", "Deletes the state or transition."),
    ("Left-drag state or transition", "Moves it (affected by the current layout-help mode)."),
    ("Right-click state or transition", "Edits attributes (state: name/output values/initial/radius; transition: condition expression/waypoints)."),
    ("Layout help menu (3 choices)", "fsm_noMove: no movement; fsm_moveTrans: move transitions to avoid overlaps; fsm_moveStates: arrange states and transitions together."),
    ("Transition semantics", "An unconditional transition executes only when no other conditional transition is satisfied; if no unconditional transition exists and no condition matches, the machine stays in the current state."),
]

DIALOG_EN = {
    "AttributeDialog": ("Attribute dialog", "Enter = default button OK; Esc = cancel; F1 moves focus between text components (EditorFactory.addF1Traversal)."),
    "SingleValueDialog": ("Single value dialog", "Shift+Enter = apply without closing; Esc = close."),
    "ItemPicker": ("Item picker", "Esc closes; Enter selects and closes; Up/Down move the list selection."),
    "TableDialog": ("Truth table dialog", "Table focus: 0/1/X set the current cell (bulk for multi-selection); F1 opens the Karnaugh map; F2 generates a circuit with the current expression modifiers; Ctrl+Z/Ctrl+Y undo/redo (separate table undo stack); other menu actions have no shortcut."),
    "KarnaughMapDialog": ("Karnaugh map dialog", "Click a cell to toggle its truth value and sync back to the table; drag to reorder variables/cells (v0.25/0.26); close to return."),
    "GraphDialog": ("Data graph / oscilloscope dialog", "F1 fits data; Ctrl++ zooms in (1.25× around graph width center); Ctrl+- zooms out (0.8×)."),
    "TerminalDialog": ("Terminal dialog", "Ctrl+C copies terminal text to the clipboard."),
    "DataEditor": ("Data editor (ROM/RAM)", "Ctrl+C copies the selection as text; Ctrl+V pastes from text (format errors show msg_errorPastingData); edits are undoable."),
    "ExpressionDialog": ("Expression dialog", "Enter confirms, Esc cancels (standard dialog default buttons)."),
    "TestAllDialog": ("Test all dialog", "Modal progress window, can be cancelled while running; double-click a result row or press Space to open the corresponding circuit."),
    "ValueTableDialog": ("Value table dialog", "Click a result row to restore the circuit to that test row's state (v0.26); Esc closes."),
    "ProbeDialog": ("Probe dialog", "Edit/confirm the probe target value; Esc closes."),
    "OptimizerDialog": ("Optimizer dialog", "Cancel aborts the optimization search."),
    "ATFDialog": ("ATF dialog", "Select device/package/generation mode and run the fitter."),
    "NumberingWizard": ("Numbering wizard", "Wizard-style pin numbering (next/previous/finish)."),
    "ErrorMessage": ("Error message box", "Esc/Enter closes; exception details can be copied."),
}

MOUSE_EN = [
    ("Hover — move mouse", "Highlights the hovered element (pins highlighted, tooltip shown); SETTINGS_WIRETOOLTIP/SHOW_WIRE_BITS control wire width tooltips."),
    ("Normal mode — primary click on element", "Left press-drag selects and moves the element (MoveElement); on release it merges into the circuit snapped to the grid."),
    ("Normal mode — primary click on pin", "Left click on an element pin: if no modifier is pressed and not locked, enters rectangular wire mode starting from that pin."),
    ("Normal mode — primary click on empty space", "Left click empty space enters wire mode (WireRect); with isClickModifier (Ctrl by default; Shift in macMouse mode) on a wire enters move-wire mode."),
    ("Wire — click point by point", "Each click adds a segment; clicking an existing wire or pin ends and connects; clicking empty space continues; right click cancels back to normal mode."),
    ("Wire — modifier click on wire", "Ctrl (or Shift in macMouse mode) click on a wire selects and moves it (MoveWire)."),
    ("Marquee select", "Left-drag from empty space enters MouseControllerSelect; on release: primary click confirms and returns to normal mode; right click edits the group (editGroup, bulk attributes); primary drag moves the selection (MoveSelected); Ctrl (or Shift) drag clones the selection."),
    ("Marquee select (rectangle element)", "Drag an existing Rectangle (DummyElement.RECTDESCRIPTION) to resize it (ResizeRect)."),
    ("Pan canvas", "Right-drag / middle-drag pans the circuit in the outer scroll panel (CircuitScrollPanel) when the controller's dragged() returns false."),
    ("Zoom", "Mouse wheel zooms anchored at the pointer by 0.9^rotation (±10% per notch); no Ctrl needed (unlike most drawing apps, the original zooms directly with the wheel)."),
    ("Right-click element", 'Opens the element\'s AttributeDialog (editAttributes); custom circuits add an "Open circuit" button (attr_openCircuitLabel) that opens the source .dig in a restricted window.'),
    ("Edit group", "Right-click after marquee selection edits attributes of all elements in the selection (editGroup)."),
    ("Placement mode — move mouse", "Element/copy follows the mouse snapped to the grid; R rotates; left click places and keeps or exits placement depending on Ctrl (MouseControllerInsertElement/InsertCopied; since v0.30 Ctrl+click keeps insert mode for continuous placement)."),
    ("Placement mode — right click / Esc", "Cancels placement."),
    ("Running state — left press/drag/release/click", "MouseControllerRun forwards events to the first interactive element under the cursor (elementPressed/Dragged/Released/Clicked), e.g. Button, Switch, DipSwitch, RotEncoder, Keyboard; dragging over non-interactive areas still pans the canvas."),
    ("Locked circuit — all edit gestures", "Ignored (selection/viewing, simulation and P programming remain available)."),
    ("Colours", "Selection, hover and wire-level colours come from theme tokens (see design brief)."),
]

NEW_SHORTCUT_EN = [
    ("Command palette", "Command palette (elements/commands/recent files, design brief §9); core navigation of the new UI; no original Ctrl+K binding."),
    ("Open settings dialog", "Settings dialog (appearance/simulation/editor/language/plugins/about); common desktop convention; no original binding (menu_editSettings was menu-only)."),
    ("Save as", "Common convention; no original binding (Ctrl+S falls back to Save As)."),
    ("Close current tab/window", "Common convention; must not conflict with the original Ctrl+W (none)."),
    ("Rename selected label/tunnel", "Optional enhancement; must avoid F2 already used by the truth table window; decide after review whether to include in M1."),
]

CLI_EN = {
    "overview": (
        "CLI overview",
        "digital-rs CLI <subcommand> … is argument-, output- and exit-code-compatible with java -cp Digital.jar CLI <subcommand> ….\n\n"
        "Entry points:\n"
        "- digital-rs CLI <args…>: headless CLI (no window/GPU).\n"
        "- digital-rs [file.dig / .fsm / .tru]: GUI when no CLI subcommand is given.\n"
        "- digital-rs --help / --version: new convenience entry points (not in the original).\n\n"
        "Language priority: --lang <code> > DIGITAL_LANG > config language > OS locale; supports en/de/es/fr/it/pt/zh, missing keys fall back to English.\n"
        "All CLI messages (including errors) go to stdout; stderr carries no protocol content.",
    ),
    "arguments": (
        "CLI argument syntax",
        "1. argv[0] is the subcommand; no arguments → exit 100 (cli_notEnoughArgumentsGiven), prints error + blank line + root help.\n"
        "2. Unknown subcommand (including -h) → exit 101 (cli_command_N_hasNoSubCommand_N), prints help.\n"
        "3. Arguments starting with '-' match by name (case-sensitive). Boolean arguments are toggles: each occurrence flips them and consumes no value. Non-boolean arguments consume the next argv (even if it starts with '-'); missing value → exit 100. Unknown option → exit 104 (cli_noArgument_N_available).\n"
        "4. Positional arguments fill the next non-optional parameter in declaration order; extra positional arguments → exit 105 (cli_toMuchArguments); positional arguments overwrite earlier -name values without moving the cursor (original quirk). Missing non-optional argument → exit 105 (cli_nonOptionalArgumentMissing_N).\n"
        "5. Value types: String as-is; Boolean accepts yes/1/true/no/0/false (case-insensitive), otherwise 106 (cli_notABool_N); Integer parse failure → CLIException wrapper, exit 200; other types → 203 (cli_invalidType_N).\n"
        "6. CLIException prints getMessage() to stdout, then recursively prints causes; if showHelp() is true, prints a blank line and the root help; exits with the exit code.\n"
        "7. Help layout: root line 'digital-rs CLI' followed by indented subcommands; subcommand line '<name> <params…>:' followed by cli_help_<cmd> and 'Options:'; each option line '-name [String(def: <current value>)]' (boolean '-flag(def: false)') followed by the indented description. Note: (def: …) shows the current value, including values overwritten earlier on the command line (original behaviour).",
    ),
    "test": (
        "CLI test — run test vectors",
        "Usage: digital-rs CLI test -circ <file.dig> [-tests <file.dig>] [-allowMissingInputs] [-verbose]\n\n"
        "Options:\n"
        "- -circ <file>: circuit to test (required, positional 0).\n"
        "- -tests <file>: second .dig file; only its Testcase elements are used as test vectors (the circuit is still -circ).\n"
        "- -allowMissingInputs: allow inputs defined in the test vectors to be missing in the circuit.\n"
        "- -verbose: print the value table when a test fails.\n\n"
        "Execution: load the circuit (IEEE symbols); collect Testcases; empty list prints 'no test cases given' and counts as one error; each Testcase runs TestExecutor with an ErrorDetector. Pass → '<label>: passed'; fail → '<label>: failed (<percent>%)' or '<label>: failed due to an error'; -verbose prints the value table (mismatching cells show 'E: <expected> / F: <found>'). Exit code = number of failed/errored test cases (0 = all passed). IO errors → exit 200 (cli_errorExecutingTests).",
    ),
    "svg": (
        "CLI svg — export SVG",
        "Usage: digital-rs CLI svg -dig <file.dig> [-svg <out.svg>] [-ieee] [-LaTeX] [-pinsInMathMode] [-hideTest] [-noShapeFilling] [-smallIO] [-noPinMarker] [-thinnerLines] [-highContrast] [-monochrome]\n\n"
        "Options:\n"
        "- -dig <file>: circuit file (required).\n"
        "- -svg <file>: output SVG file (default <dig>.svg).\n"
        "- -ieee: use IEEE symbols (otherwise DIN/German symbols).\n"
        "- -LaTeX: insert text in LaTeX notation.\n"
        "- -pinsInMathMode: use math mode for pin labels even without subscripts.\n"
        "- -hideTest: do not export test case elements.\n"
        "- -noShapeFilling: do not fill polygons.\n"
        "- -smallIO: draw inputs/outputs as small circles.\n"
        "- -noPinMarker: omit blue/red pin markers.\n"
        "- -thinnerLines: slightly thinner lines.\n"
        "- -highContrast: draw wires and pin text in black.\n"
        "- -monochrome: use only grey tones.\n\n"
        "Success prints nothing to stdout and exits 0. Empty circuit or write failure → exit 200 (cli_errorCreatingSVG). The GUI SVG export settings dialog edits the same SVG_* keys.",
    ),
    "stats": (
        "CLI stats — circuit statistics CSV",
        "Usage: digital-rs CLI stats -dig <file.dig> [-csv <out.csv>]\n\n"
        "Options:\n"
        "- -dig <file>: circuit file (required).\n"
        "- -csv <file>: CSV output file; when omitted the table is written to stdout.\n\n"
        "Builds the full model (including subcircuits) and writes a CSV with the columns Component, Inputs, Bits, Addr. Bits, Number (localized header). Rows are grouped by element type and parameters and sorted like Statistics.Index. Success exits 0; errors → exit 200 (cli_errorCreatingStats).",
    ),
    "run": (
        "CLI run — run a circuit headless",
        "Usage: digital-rs CLI run -dig <file.dig>\n\n"
        "Options:\n"
        "- -dig <file>: circuit file (required, positional 0).\n\n"
        "Loads the circuit, builds the model with real-time clock support, and starts every clock with frequency > 0. No clock (or no clock with frequency > 0) → exit 200 (cli_run_noClock). More than one high-frequency thread-driven clock → exit 200 (err_moreThanOneFastClock). If PRELOAD_PROGRAM is set, the program memory is preloaded before init. The process keeps running until terminated; no stdout protocol while running. Errors → exit 200 (cli_errorRunningCircuit).",
    ),
}

EXIT_CODES_EN = [
    ("0", "Success (test all passed / svg / stats)", "—", "—"),
    ("1..N", "test failures/errors: exit code = errorCount (1 per failed case, including 'no test cases given')", "cli_thereAreTestFailures (Tests have failed.)", "No (hideHelp())"),
    ("100", "No top-level arguments; missing value after -name", "cli_notEnoughArgumentsGiven", "Yes"),
    ("101", "Unknown subcommand (including -h)", "cli_command_N_hasNoSubCommand_N", "Yes"),
    ("104", "Unknown option name inside a subcommand", "cli_noArgument_N_available", "Yes"),
    ("105", "Missing non-optional argument; too many positional arguments", "cli_nonOptionalArgumentMissing_N / cli_toMuchArguments", "Yes"),
    ("106", "Boolean value not in {yes,no,1,0,true,false} (only Argument.fromString; not reachable with current switch options)", "cli_notABool_N", "Yes"),
    ("200", "Runtime exception (IO, model, CLI wrapper exception)", "cli_errorExecutingTests / cli_errorCreatingSVG / cli_errorCreatingStats / cli_errorRunningCircuit / cli_run_noClock / err_moreThanOneFastClock", "Yes"),
    ("203", "Unsupported parameter default type", "cli_invalidType_N", "Yes"),
]

EXIT_CODES_ZH = [
    ("0", "成功（test 全部通过 / svg、stats 成功）", "—", "—"),
    ("1..N", "test 有失败/出错用例：退出码 = errorCount（每个失败用例 1，含“no test cases given”）", "cli_thereAreTestFailures（Tests have failed.）", "否（hideHelp()）"),
    ("100", "顶层无参数；-name 后缺值", "cli_notEnoughArgumentsGiven", "是"),
    ("101", "未知子命令（含 -h）", "cli_command_N_hasNoSubCommand_N", "是"),
    ("104", "子命令内未知选项名", "cli_noArgument_N_available", "是"),
    ("105", "非可选参数缺失；位置参数过多", "cli_nonOptionalArgumentMissing_N / cli_toMuchArguments", "是"),
    ("106", "布尔值不在 {yes,no,1,0,true,false}（仅 Argument.fromString；当前子命令开关参数不触发）", "cli_notABool_N", "是"),
    ("200", "运行时异常（IO、模型、CLI 包装异常）", "cli_errorExecutingTests / cli_errorCreatingSVG / cli_errorCreatingStats / cli_errorRunningCircuit / cli_run_noClock / err_moreThanOneFastClock", "是"),
    ("203", "参数默认值类型不受支持", "cli_invalidType_N", "是"),
]


# ---------------------------------------------------------------------------
# Helpers
# ---------------------------------------------------------------------------
def strip_md(s: str) -> str:
    s = s.replace("<br>", " ")
    s = re.sub(r"\[([^\]]+)\]\(([^)]+)\)", r"\1 (\2)", s)
    s = s.replace("**", "").replace("`", "")
    s = re.sub(r"\s+", " ", s).strip()
    return s


def html_to_text(s: str) -> str:
    s = re.sub(r"(?is)<style.*?</style>", "", s)
    s = re.sub(r"(?i)<br\s*/?>", "\n", s)
    s = re.sub(r"(?i)<li>", "- ", s)
    s = re.sub(r"(?i)</(p|h[1-6]|li|dt|dd|pre|div|tr|ul|dl)>", "\n", s)
    s = re.sub(r"(?i)<dd>", " — ", s)
    s = re.sub(r"<[^>]+>", "", s)
    s = html.unescape(s)
    lines = [ln.rstrip() for ln in s.splitlines()]
    out: list[str] = []
    blank = 0
    for ln in lines:
        if not ln.strip():
            blank += 1
            if blank <= 2:
                out.append("")
        else:
            blank = 0
            out.append(ln)
    return "\n".join(out).strip()


def split_sections(text: str) -> list[tuple[int, str, str]]:
    """Splits a markdown doc into `## N. title` sections."""
    lines = text.splitlines()
    heads: list[tuple[int, int, str]] = []
    for i, line in enumerate(lines):
        m = re.match(r"^## (\d+)\.\s*(.*)$", line)
        if m:
            heads.append((i, int(m.group(1)), m.group(2).strip()))
    out: list[tuple[int, str, str]] = []
    for idx, (line_no, num, title) in enumerate(heads):
        end = heads[idx + 1][0] if idx + 1 < len(heads) else len(lines)
        out.append((num, title, "\n".join(lines[line_no + 1 : end]).strip()))
    return out


def parse_tables(text: str) -> list[tuple[str | None, str | None, list[str], list[list[str]]]]:
    """Returns (h2, h3, header, rows) for every markdown table."""
    lines = text.splitlines()
    out = []
    h2 = None
    h3 = None
    i = 0
    while i < len(lines):
        line = lines[i]
        if line.startswith("## "):
            h2, h3 = line[3:].strip(), None
        elif line.startswith("### "):
            h3 = line[4:].strip()
        elif (
            line.startswith("|")
            and i + 1 < len(lines)
            and re.match(r"^\|[\s:|-]+\|$", lines[i + 1])
        ):
            header = [c.strip() for c in line.strip("|").split("|")]
            rows = []
            j = i + 2
            while j < len(lines) and lines[j].startswith("|"):
                rows.append([c.strip() for c in lines[j].strip("|").split("|")])
                j += 1
            out.append((h2, h3, header, rows))
            i = j
            continue
        i += 1
    return out


def section_number(title: str | None) -> int:
    if not title:
        return -1
    m = re.match(r"^(\d+)\.", title)
    return int(m.group(1)) if m else -1


def entry(
    id: str,
    kind: str,
    name: str,
    title_en: str,
    title_zh: str,
    body_en: str,
    body_zh: str,
    aliases: list[str] | None = None,
    pins: list[dict] | None = None,
    category_en: str = "",
    category_zh: str = "",
    examples: list[str] | None = None,
    source: str = "",
    keys: list[str] | None = None,
) -> dict:
    return {
        "id": id,
        "kind": kind,
        "name": name,
        "title_en": title_en,
        "title_zh": title_zh,
        "body_en": body_en,
        "body_zh": body_zh,
        "aliases": aliases or [],
        "pins": pins or [],
        "category_en": category_en,
        "category_zh": category_zh,
        "examples": examples or [],
        "source": source,
        "keys": keys or [],
    }


def lib_category(cat: str) -> tuple[str, str]:
    if not cat.startswith("lib / "):
        return cat, cat
    path = cat[len("lib / ") :]
    parts = path.split("/")
    if parts[0] == "DIL Chips" and len(parts) >= 2:
        if parts[1] == "74xx" and len(parts) >= 3:
            sub = parts[2]
            en, zh = LIB_SUB.get(sub, (sub.title(), sub))
            return f"74xx / {en}", f"74xx / {zh}"
        if parts[1] == "EPROMs":
            return "EPROMs", "EPROM"
        if parts[1] == "RAMs":
            return "RAMs", "RAM"
    if parts[0] == "RAMs":
        return "RAMs", "RAM"
    return path, path


def scan_examples(examples_dir: Path) -> dict[str, list[str]]:
    found: dict[str, set[str]] = {}
    if not examples_dir.is_dir():
        return {}
    for path in sorted(examples_dir.rglob("*.dig")):
        try:
            text = path.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        rel = path.relative_to(examples_dir).as_posix()
        for name in set(re.findall(r"<elementName>([^<]+)</elementName>", text)):
            found.setdefault(name, set()).add(rel)
    return {k: sorted(v)[:5] for k, v in found.items()}


def augment_aliases(name: str, aliases: list[str]) -> list[str]:
    out: list[str] = []
    seen: set[str] = set()

    def add(value: str) -> None:
        value = value.strip()
        if not value:
            return
        key = value.lower()
        if key not in seen:
            seen.add(key)
            out.append(value)

    for alias in aliases:
        add(alias)
        normalized = alias.replace("-", " ").replace("_", " ")
        if normalized != alias:
            add(normalized)
    for alias in EXTRA_ALIASES.get(name, []):
        add(alias)
    return out


def build_components(
    csv_path: Path,
    en: dict[str, str],
    zh: dict[str, str],
    examples: dict[str, list[str]],
) -> list[dict]:
    rows = list(csv.DictReader(csv_path.open(encoding="utf-8")))
    out = []
    for row in rows:
        name = row["name"]
        kind = row["kind"]
        is_lib = kind in ("lib-circuit", "lib-include")
        catalog_en = row["catalog_en"]
        if is_lib:
            cat_en, cat_zh = lib_category(catalog_en)
            title_en = re.sub(r"\s+https?://\S+", "", row["name_en"]).strip()
            url_match = re.search(r"https?://\S+", row["name_en"])
            title_zh = LIB_ZH.get(name, "")
            if not title_zh:
                raise SystemExit(f"missing LIB_ZH translation for {name}")
            notes = row["notes"].strip()
            if url_match:
                notes = (notes + " " if notes else "") + f"Datasheet: {url_match.group(0)}"
            lib_path = row["lib_dig"]
            label_en = "Library circuit" if kind == "lib-circuit" else "Library include fragment"
            label_zh = "库电路" if kind == "lib-circuit" else "库包含片段"
            body_en = f"{label_en}: {title_en}\n\nCategory: {cat_en}\n\nFile: lib/{lib_path}"
            body_zh = f"{label_zh}：{title_zh}\n\n分类：{cat_zh}\n\n文件：lib/{lib_path}"
            if notes:
                body_en += f"\n\nNotes: {notes}"
            ex = examples.get(name, [])
            if ex:
                body_en += "\n\nExamples: " + ", ".join(ex)
                body_zh += "\n\n示例：" + ", ".join(ex)
            aliases = [name, title_en, title_zh, cat_en, cat_zh, lib_path]
            if row["family"]:
                aliases.append(row["family"])
            out.append(
                entry(
                    f"component:{name}",
                    "component",
                    name,
                    title_en,
                    title_zh,
                    body_en,
                    body_zh,
                    aliases=augment_aliases(name, aliases),
                    category_en=cat_en,
                    category_zh=cat_zh,
                    examples=ex,
                    source=f"lib/{lib_path}",
                    keys=[],
                )
            )
            continue

        title_en = row["name_en"].strip() or en.get(f"elem_{name}", name)
        title_zh = row["name_zh"].strip() or zh.get(f"elem_{name}", "") or title_en
        help_en = row["help_en"].strip() or en.get(f"elem_{name}_tt", "") or title_en
        help_zh = row["help_zh"].strip() or zh.get(f"elem_{name}_tt", "") or title_zh
        cat_en = catalog_en or "Misc."
        cat_zh = CAT_ZH.get(catalog_en, catalog_en or "其他")
        pins = []
        prefix = f"elem_{name}_pin_"
        for key in en:
            if key.startswith(prefix):
                pin_name = key[len(prefix) :]
                desc_en = en[key].strip()
                desc_zh = zh.get(key, "").strip() or desc_en
                pins.append({"name": pin_name, "desc_en": desc_en, "desc_zh": desc_zh})
        notes = row["notes"].strip()
        body_en = help_en
        if notes:
            body_en += f"\n\nNotes: {notes}"
        body_en += f"\n\nCategory: {cat_en}"
        body_zh = help_zh + f"\n\n分类：{cat_zh}"
        if pins:
            body_en += "\n\nPins:\n" + "\n".join(
                f"- {p['name']}: {p['desc_en']}" for p in pins
            )
            body_zh += "\n\n引脚：\n" + "\n".join(
                f"- {p['name']}: {p['desc_zh']}" for p in pins
            )
        ex = examples.get(name, [])
        if ex:
            body_en += "\n\nExamples: " + ", ".join(ex)
            body_zh += "\n\n示例：" + ", ".join(ex)
        aliases = [name, title_en, title_zh, cat_en, cat_zh, row["family"]]
        if row["java_class"]:
            aliases.append(row["java_class"])
        short = en.get(f"elem_{name}_short", "").strip()
        if short:
            aliases.append(short)
        keys = [k for k in (f"elem_{name}", f"elem_{name}_tt") if k in en]
        out.append(
            entry(
                f"component:{name}",
                "component",
                name,
                title_en,
                title_zh,
                body_en,
                body_zh,
                aliases=augment_aliases(name, aliases),
                pins=pins,
                category_en=cat_en,
                category_zh=cat_zh,
                examples=ex,
                source="components.csv",
                keys=keys,
            )
        )
    return out


def build_shortcuts(shortcuts_md: str, en: dict[str, str]) -> list[dict]:
    out: list[dict] = []
    tables = parse_tables(shortcuts_md)
    for h2, h3, header, rows in tables:
        sec = section_number(h2)
        for idx, row in enumerate(rows):
            cells = [strip_md(c) for c in row]
            first = cells[0] if cells else ""
            if sec in (1, 2, 4) or (sec == 5 and h3 and h3.startswith("5.1")):
                keys = first
                key_base = re.split(r"[（(]", keys)[0].strip()
                action = cells[1] if len(cells) > 1 else ""
                if sec == 1 and len(cells) > 3:
                    detail = "；".join(cells[2:-1])
                    source = cells[-1]
                elif sec == 5 and len(cells) > 2:
                    detail = "；".join(cells[2:-1])
                    source = cells[-1]
                else:
                    detail = "；".join(cells[2:])
                    source = f"shortcuts.md §{sec}"
                action_en, detail_en = SHORTCUT_EN.get((sec, key_base), (action, detail))
                title_zh = f"{keys} — {action}"
                title_en = f"{keys} — {action_en}"
                body_zh = f"{action}：{detail}" if detail else action
                body_en = detail_en
                aliases = [keys, key_base, action, action_en]
                if sec == 5:
                    aliases.append("FSM")
            elif sec == 3:
                action_en, detail_en = (
                    LIBRARY_EN[idx] if idx < len(LIBRARY_EN) else (first, "；".join(cells[1:]))
                )
                title_zh = first
                title_en = action_en
                body_zh = "；".join(cells[1:])
                body_en = detail_en
                aliases = [first, action_en]
                source = "shortcuts.md §3"
            elif sec == 5 and h3 and h3.startswith("5.2"):
                gesture = first
                action = "；".join(cells[1:])
                gesture_en, action_en = (
                    FSM_MOUSE_EN[idx] if idx < len(FSM_MOUSE_EN) else (gesture, action)
                )
                title_zh = f"{gesture} — {action}"
                title_en = f"{gesture_en} — {action_en}"
                body_zh = action
                body_en = action_en
                aliases = [gesture, gesture_en, "FSM", "状态机"]
                source = "shortcuts.md §5.2"
            elif sec == 6:
                dialog = first
                interaction = (
                    "；".join(cells[1:-1])
                    if len(cells) > 2
                    else (cells[1] if len(cells) > 1 else "")
                )
                source = cells[-1] if len(cells) > 1 else ""
                dname = re.split(r"[（(]", dialog)[0].strip()
                d_en, i_en = DIALOG_EN.get(dname, (dialog, interaction))
                if dname not in DIALOG_EN:
                    for k, v in DIALOG_EN.items():
                        if k in dialog:
                            dname, (d_en, i_en) = k, v
                            break
                title_zh = dialog
                title_en = d_en
                body_zh = interaction
                body_en = i_en
                aliases = [dialog, dname, d_en, "dialog", "对话框"]
                source = f"shortcuts.md §6; {source}"
            elif sec == 7:
                scenario = first
                gesture = cells[1] if len(cells) > 1 else ""
                behavior = "；".join(cells[2:])
                s_en, b_en = MOUSE_EN[idx] if idx < len(MOUSE_EN) else (scenario, behavior)
                title_zh = f"{scenario} — {gesture}"
                title_en = s_en
                body_zh = behavior
                body_en = b_en
                aliases = [scenario, gesture, s_en, "mouse", "鼠标"]
                source = "shortcuts.md §7"
            elif sec == 8:
                keys = first
                action = cells[1] if len(cells) > 1 else ""
                detail = "；".join(cells[2:])
                action_en, detail_en = (
                    NEW_SHORTCUT_EN[idx] if idx < len(NEW_SHORTCUT_EN) else (action, detail)
                )
                title_zh = f"{keys} — {action}"
                title_en = f"{keys} — {action_en}"
                body_zh = f"{action}：{detail}" if detail else action
                body_en = detail_en
                aliases = [keys, action, action_en, "new", "新增"]
                source = "shortcuts.md §8"
            else:
                continue
            sub = ""
            if sec == 5 and h3:
                m = re.match(r"^(5\.\d+)", h3)
                if m:
                    sub = "_" + m.group(1).replace(".", "_")
            out.append(
                entry(
                    f"shortcut:s{sec}{sub}:{idx}",
                    "shortcut",
                    first,
                    title_en,
                    title_zh,
                    body_en,
                    body_zh,
                    aliases=aliases,
                    source=source,
                )
            )

    extras = [
        (
            "shortcut:notation",
            "Shortcut notation & platform",
            "快捷键记号与平台差异",
            "Ctrl+X follows ToolTipAction.getCTRLMask(): Control on Windows/Linux, Command (⌘) on macOS. Single-letter shortcuts (R, F, S, D, T, Q, P, L, C, V, B, G) only fire while the canvas has focus; text inputs take priority. Space is bound on the canvas InputMap. macOS SETTINGS_MAC_MOUSE maps Ctrl+left click to right click and changes isClickModifier from Ctrl to Shift. The original has no Ctrl+, / Ctrl+Shift+N / Ctrl+K bindings; new shortcuts are listed in §8.",
            "快捷键记号与平台差异",
            "shortcuts.md §0",
            ["notation", "platform", "mac", "平台", "记号"],
        ),
        (
            "shortcut:fsm-integration",
            "FSM run integration & dialogs",
            "FSM 运行联动与对话框",
            "A Probe whose label ends with .fsm opens the corresponding FSM editor on double-click/run; since v0.31 the current state and transition are highlighted while running (read-only). OptimizerDialog searches state-number permutations in background threads, shows initial complexity / current best and can be cancelled (menu_fsm_optimize_state_numbers).",
            "FSM 运行联动与对话框",
            "shortcuts.md §5.3",
            ["FSM", "状态机", "OptimizerDialog", "Probe"],
        ),
        (
            "shortcut:button-key",
            "Button key binding",
            "按键绑定元件 Button",
            "If Button has a Label and mapToKey = true, the label is parsed with AWT KeyStroke.getKeyStroke(label.trim()) syntax (SPACE, UP, A, ctrl B, shift TAB, F1, ENTER) and registered as a key listener on the model signal: key down → output 1, key up → 0. While running, keys bound to a Button take priority over canvas shortcuts (or the conflict rule must be documented). The new UI exposes this in the Button attribute dialog with a parsed key preview and syntax error hint.",
            "按键绑定元件 Button",
            "shortcuts.md §9",
            ["Button", "按键绑定", "mapToKey", "KeyStroke"],
        ),
        (
            "shortcut:checklist",
            "Interaction parity checklist (M4)",
            "交互对拍清单（M4）",
            "M4 acceptance checklist: all global keys in §1 behave identically in each focus/state (including disabled conditions); all canvas keys in §2 (P in locked circuits, +/- modulo for Const, 0–9 view slots); simulation keys in §4 across the four states (stopped/running/step/real-time); FSM editor keyboard + right-click gestures + three layout-help modes; every dialog's Enter/Esc/special keys in §6; mouse state machine in §7 (wire rect/diag/split/move, marquee confirm/move/copy/edit group, pan, wheel zoom anchor, continuous placement); Button key-binding label syntax and running-state priority in §9.",
            "交互对拍清单（M4）",
            "shortcuts.md §10",
            ["checklist", "对拍", "M4", "acceptance"],
        ),
    ]
    for id_, title_en, title_zh, body_en, body_zh, source, aliases in extras:
        out.append(
            entry(
                id_,
                "topic",
                id_.split(":", 1)[1],
                title_en,
                title_zh,
                body_en,
                body_zh,
                aliases=aliases,
                source=source,
            )
        )
    return out


def build_cli(cli_md: str, en: dict[str, str], zh: dict[str, str]) -> list[dict]:
    out: list[dict] = []
    sections = {num: (title, body) for num, title, body in split_sections(cli_md)}
    title_en, body_en = CLI_EN["overview"]
    sec0 = sections.get(0, ("", ""))[1]
    sec1 = sections.get(1, ("", ""))[1]
    out.append(
        entry(
            "cli:overview",
            "cli",
            "cli",
            title_en,
            "CLI 概览",
            body_en,
            sec0 + "\n\n" + sec1,
            aliases=["CLI", "命令行", "command line", "digital-rs CLI", "入口", "entry"],
            source="cli.md §0-1",
        )
    )
    title_en, body_en = CLI_EN["arguments"]
    out.append(
        entry(
            "cli:arguments",
            "cli",
            "arguments",
            title_en,
            "CLI 参数语法",
            body_en,
            sec1,
            aliases=["arguments", "参数", "Muxer", "BasicCommand", "Argument", "选项", "options"],
            source="cli.md §1",
        )
    )
    for num, slug, name, aliases in [
        (2, "test", "test", ["test", "测试", "-circ", "-tests", "-allowMissingInputs", "-verbose", "test vectors"]),
        (3, "svg", "svg", ["svg", "-dig", "-svg", "-ieee", "-LaTeX", "-hideTest", "-monochrome", "export"]),
        (4, "stats", "stats", ["stats", "统计", "-csv", "CSV", "statistics"]),
        (5, "run", "run", ["run", "运行", "headless", "无界面", "clock", "时钟"]),
    ]:
        title_en, body_en = CLI_EN[slug]
        body_zh = sections.get(num, ("", ""))[1]
        help_keys = [k for k in en if k == f"cli_help_{slug}" or k.startswith(f"cli_help_{slug}_")]
        if help_keys:
            body_en += "\n\nLocalized CLI help strings:\n" + "\n".join(
                f"- {k}: {strip_md(en[k])}" for k in help_keys
            )
            body_zh += "\n\n本地化 CLI 帮助文案：\n" + "\n".join(
                f"- {k}: {strip_md(zh.get(k, en[k]))}" for k in help_keys
            )
        out.append(
            entry(
                f"cli:{slug}",
                "cli",
                name,
                title_en,
                f"CLI {slug} — "
                + {
                    "test": "运行测试向量",
                    "svg": "导出 SVG",
                    "stats": "电路统计 CSV",
                    "run": "无界面运行电路",
                }[slug],
                body_en,
                body_zh,
                aliases=aliases,
                source=f"cli.md §{num}",
                keys=help_keys,
            )
        )

    en_rows = ["| Exit | Trigger | Message key (en) | Prints help |", "|---|---|---|---|"]
    zh_rows = ["| 退出码 | 触发点 | 消息键（en） | 是否打印帮助 |", "|---|---|---|---|"]
    for code, trig, key, help_ in EXIT_CODES_EN:
        en_rows.append(f"| {code} | {trig} | {key} | {help_} |")
    for code, trig, key, help_ in EXIT_CODES_ZH:
        zh_rows.append(f"| {code} | {trig} | {key} | {help_} |")
    out.append(
        entry(
            "cli:exit-codes",
            "cli",
            "exit codes",
            "CLI exit codes",
            "CLI 退出码",
            "\n".join(en_rows),
            "\n".join(zh_rows),
            aliases=["exit code", "退出码", "return code", "100", "101", "104", "105", "200", "203"],
            source="cli.md §6",
        )
    )
    return out


def build_test_vectors(
    corpus_md: str, en: dict[str, str], zh: dict[str, str]
) -> list[dict]:
    out: list[dict] = []
    tv_en = html_to_text(en.get("msg_testVectorHelp", ""))
    tv_zh = html_to_text(zh.get("msg_testVectorHelp", ""))
    out.append(
        entry(
            "test-vector:language",
            "test_vector",
            "test vector language",
            "Test vector language",
            "测试向量语言",
            tv_en,
            tv_zh,
            aliases=[
                "test vector", "test vectors", "测试向量", "Testcase", "repeat",
                "loop", "while", "bits", "let", "declare", "resetRandom", "random",
                "signExt", "ite", "program", "memory", "init", "X", "Z", "C",
            ],
            source="test-corpus.md §4; msg_testVectorHelp",
            keys=["msg_testVectorHelp"],
        )
    )
    out.append(
        entry(
            "test-vector:syntax",
            "test_vector",
            "syntax",
            "Test vector syntax & statements",
            "测试向量语法与语句",
            "Header: the first non-empty line lists signal names (any non-whitespace string; # comments stripped). Rows contain values: numbers (0x/0b/0/float/fixed), X (don't care), Z (high-Z), C (clock), bits(n, expr), (expr).\n"
            "Statements: init name = value; memory name(addr) = value; program(n0, n1, …); declare name = expr; let name = expr; resetRandom; repeat(n) <one row>; loop(var, n) … end loop; while(expr) … end while.\n"
            "repeat/loop counts > 2^24 → err_toManyIterations. Each generated row must have exactly as many values as header columns (err_testDataExpected_N0_found_N1_numbersInLine_N2). init/memory/program run once before model.init() in source order and may appear anywhere after the header. Keywords are case-sensitive lowercase.",
            "表头：第一个非空行列出信号名（任意不含空白的字符串；会剥离 # 注释）。数据行包含值：数字（0x/0b/0/浮点/定点）、X（无关项）、Z（高阻）、C（时钟）、bits(n, expr)、(expr)。\n"
            "语句：init name = value; memory name(addr) = value; program(n0, n1, …); declare name = expr; let name = expr; resetRandom; repeat(n) <一行>; loop(var, n) … end loop; while(expr) … end while。\n"
            "repeat/loop 次数 > 2^24 → err_toManyIterations。每个生成行的值个数必须等于表头列数（err_testDataExpected_N0_found_N1_numbersInLine_N2）。init/memory/program 在 model.init() 前按出现顺序执行一次，可出现在表头之后的任意位置。关键字区分大小写且必须全小写。",
            aliases=["syntax", "语法", "statement", "语句"],
            source="test-corpus.md §4.2-4.4",
        )
    )
    out.append(
        entry(
            "test-vector:expressions",
            "test_vector",
            "expressions",
            "Test vector expressions & functions",
            "测试向量表达式与函数",
            "Operators (low → high precedence, left-associative): | ; ^ ; & ; == != ; > >= < <= ; << >> ; + - ; * / % ; unary - ~ !.\n"
            "Functions (case-sensitive): signExt(bits, value) extends value to bits preserving sign (0 ≤ bits ≤ 63); random(max) returns an unsigned remainder of Java Random.nextLong(); ite(cond, then, else) is lazy.\n"
            "Variables resolve in the current context (let / loop variables), then in current test outputs (not inputs). Division by zero raises an execution error (err_whileExecutingTests_N0).",
            "运算符（优先级从低到高，左结合）：| ；^ ；& ；== != ；> >= < <= ；<< >> ；+ - ；* / % ；一元 - ~ !。\n"
            "函数（区分大小写）：signExt(bits, value) 在保持符号的同时把值扩展到 bits 位（0 ≤ bits ≤ 63）；random(max) 返回 Java Random.nextLong() 的无符号余数；ite(cond, then, else) 惰性求值。\n"
            "变量先查当前上下文（let / 循环变量），再查当前测试输出（不是输入）。除零会引发执行期错误（err_whileExecutingTests_N0）。",
            aliases=["expression", "表达式", "operator", "运算符", "signExt", "random", "ite", "precedence", "优先级"],
            source="test-corpus.md §4.5",
        )
    )
    out.append(
        entry(
            "test-vector:execution",
            "test_vector",
            "execution",
            "Test vector execution & comparison",
            "测试向量执行与比较",
            "For each generated row: write non-clock inputs (HIGHZ → setToHighZ, else setValue); if any input column is C, run model.doStep(), record a clock row, set the clock high, doStep() again, record a clock row, restore the clock to low, then doStep() once more (3 doStep calls with C, 1 without).\n"
            "Compare outputs with MatchedValue: mask = (1 << bits) - 1 (64-bit quirk: mask = 0 → exact 64-bit compare); expected high bits beyond the output width are ignored; X always passes; type mismatch fails; both HIGHZ passes. Mismatch shows 'E: <expected> / F: <found>'.\n"
            "Input X wildcards expand into 2^k combinations (row description gets ;X=n). Passed rows are capped at 1024, error rows at 2048 for display only. allPassed() = !errorOccurred && failedCount == 0 && passedCount > 0. Failure percent = 100 when passedCount == 0, else floor(100*failed/(failed+passed)), min 1 when failed > 0.",
            "对每个生成行：写入非时钟输入（HIGHZ → setToHighZ，否则 setValue）；若任一输入列为 C，先 model.doStep() 并记录时钟中间行，再把时钟拉高并 doStep()、记录时钟中间行，然后把时钟恢复为低，最后再 doStep() 一次（有 C 共 3 次 doStep，无 C 共 1 次）。\n"
            "用 MatchedValue 比较输出：mask = (1 << bits) - 1（64 位怪癖：mask = 0 → 按完整 64 位精确比较）；期望值超出输出位宽的高位被忽略；X 恒通过；类型不同失败；双方 HIGHZ 通过。不匹配显示 'E: <期望> / F: <实际>'。\n"
            "输入 X 通配展开为 2^k 种组合（行描述追加 ;X=n）。通过行最多保留 1024 行、出错行最多 2048 行（仅影响显示）。allPassed() = !errorOccurred && failedCount == 0 && passedCount > 0。失败百分比：passedCount == 0 时为 100，否则 floor(100*failed/(failed+passed))，failed > 0 且结果为 0 时取 1。",
            aliases=["execution", "执行", "comparison", "比较", "clock", "时钟", "X wildcard", "通配", "MatchedValue", "ValueTable"],
            source="test-corpus.md §4.6",
        )
    )
    err_rows_en = ["| Key | English message | Trigger |", "|---|---|---|"]
    err_rows_zh = ["| 消息键 | 中文文案 | 触发点 |", "|---|---|---|"]
    err_keys = [
        "err_nameUsedTwice_N", "err_unexpectedToken_N0_inLine_N1", "err_notANumber_N0_inLine_N1",
        "err_virtualSignal_N_DeclaredTwiceInLine_N", "err_function_N0_notFoundInLine_N1",
        "err_wrongNumOfArgsIn_N0_InLine_N1_found_N2_expected_N3", "err_variable_N0_notFound",
        "err_toManyIterations", "err_testDataExpected_N0_found_N1_numbersInLine_N2",
        "err_testSignal_N_notFound", "err_noTestInputSignalsDefined", "err_noTestOutputSignalsDefined",
        "err_noRomFound", "err_multipleRomsFound", "err_noMemoryFound", "err_multipleMemoriesFound",
        "err_whileExecutingTests_N0", "err_errorParsingTestdata", "err_invalidValue_N0_inFunction_N1",
        "msg_testExp_N0_found_N1",
    ]
    for key in err_keys:
        err_rows_en.append(f"| {key} | {strip_md(en.get(key, ''))} | see test-corpus.md §4.7 |")
        err_rows_zh.append(f"| {key} | {strip_md(zh.get(key, en.get(key, '')))} | 见 test-corpus.md §4.7 |")
    out.append(
        entry(
            "test-vector:errors",
            "test_vector",
            "errors",
            "Test vector error messages",
            "测试向量错误消息",
            "\n".join(err_rows_en),
            "\n".join(err_rows_zh),
            aliases=["error", "错误", "err_", "message", "消息", "parse error", "解析错误"],
            source="test-corpus.md §4.7",
            keys=err_keys,
        )
    )
    out.append(
        entry(
            "test-vector:corpus",
            "test_vector",
            "corpus",
            "Test corpus & baselines",
            "测试语料与基线",
            "v0.31 examples: 189 .dig files, 98 with tests, 414 test cases, all pass (baseline 79.6 s serial).\n"
            "master dig/test: 216 .dig files, 180 with tests, 201 test cases; 176 pass + 4 expected failures (fet/burn_Error.dig exit 1, switch/burn2Error.dig exit 2, switch/burnError.dig exit 2, transp/crossTestError.dig exit 1).\n"
            "master src/main/dig: 330 .dig (incl. 132 lib), 522 enabled test cases; lib circuits must have lockedMode = true.\n"
            "JUnit TestExamples semantics: *Error.dig files must fail; labels containing 'Failing' must fail; ErrorDetector checks node/pin/net errors; generic circuits are resolved and cleaned up.",
            "v0.31 examples：189 个 .dig 文件，98 个带测试，414 个用例，全部通过（串行基线 79.6 s）。\n"
            "master dig/test：216 个 .dig 文件，180 个带测试，201 个用例；176 通过 + 4 个预期失败（fet/burn_Error.dig exit 1、switch/burn2Error.dig exit 2、switch/burnError.dig exit 2、transp/crossTestError.dig exit 1）。\n"
            "master src/main/dig：330 个 .dig（含 132 个 lib），522 个启用用例；库电路必须 lockedMode = true。\n"
            "JUnit TestExamples 语义：*Error.dig 必须失败；标签含 'Failing' 的用例必须失败；ErrorDetector 检查节点/引脚/网络错误；泛型电路需解析并清理。",
            aliases=["corpus", "语料", "baseline", "基线", "TestExamples", "examples", "dig/test", "414", "201"],
            source="test-corpus.md §1-3",
        )
    )
    out.append(
        entry(
            "test-vector:examples",
            "test_vector",
            "examples",
            "Test vector examples",
            "测试向量示例",
            "2-bit counter:\nC Q1 Q0\n0 0  0\nC 0  1\nC 1  0\nC 1  1\nC 0  0\n\n"
            "Exhaustive 4-bit adder:\n           C_i-1  A_3 A_2 A_1 A_0  B_3 B_2 B_1 B_0  C_i S_3 S_2 S_1 S_0\n"
            "repeat(256)  0    bits(4,n>>4)     bits(4,n)        bits(5,(n>>4)+(n&15))\n"
            "repeat(256)  1    bits(4,n>>4)     bits(4,n)        bits(5,(n>>4)+(n&15)+1)\n\n"
            "Nested loop + let + random:\nloop(a,256)\nlet d = random(256);\n1 (a) (d) (d)\nend loop\nresetRandom;\n\n"
            "declare virtual signal:\nA P S1 S2 Y\ndeclare S1=(Y>>1)&1;\ndeclare S2=(~(Y>>1))&1;\nloop (n,20)\n1 0 0 1 x\n0 1 1 0 x\nend loop\n\n"
            "program/memory/init:\nprogram(1,2,3,4)\nmemory mem(3)=7;\ninit R0=22;",
            "2 位计数器：\nC Q1 Q0\n0 0  0\nC 0  1\nC 1  0\nC 1  1\nC 0  0\n\n"
            "穷举 4 位加法器：\n           C_i-1  A_3 A_2 A_1 A_0  B_3 B_2 B_1 B_0  C_i S_3 S_2 S_1 S_0\n"
            "repeat(256)  0    bits(4,n>>4)     bits(4,n)        bits(5,(n>>4)+(n&15))\n"
            "repeat(256)  1    bits(4,n>>4)     bits(4,n)        bits(5,(n>>4)+(n&15)+1)\n\n"
            "嵌套 loop + let + random：\nloop(a,256)\nlet d = random(256);\n1 (a) (d) (d)\nend loop\nresetRandom;\n\n"
            "declare 虚拟信号：\nA P S1 S2 Y\ndeclare S1=(Y>>1)&1;\ndeclare S2=(~(Y>>1))&1;\nloop (n,20)\n1 0 0 1 x\n0 1 1 0 x\nend loop\n\n"
            "program/memory/init：\nprogram(1,2,3,4)\nmemory mem(3)=7;\ninit R0=22;",
            aliases=["example", "示例", "counter", "计数器", "adder", "加法器"],
            source="test-corpus.md §4.8",
        )
    )
    return out


def build_errors_and_topics(en: dict[str, str], zh: dict[str, str]) -> list[dict]:
    out: list[dict] = []
    for key in sorted(en):
        if not (key.startswith("err_") or key.startswith("cli_")):
            continue
        if key.endswith("_tt"):
            continue
        en_text = strip_md(en[key])
        zh_text = strip_md(zh.get(key, en_text))
        if not en_text:
            continue
        short_en = en_text.splitlines()[0][:80]
        short_zh = zh_text.splitlines()[0][:80]
        out.append(
            entry(
                f"error:{key}",
                "error",
                key,
                f"{key} — {short_en}",
                f"{key} — {short_zh}",
                en_text,
                zh_text,
                aliases=[key, en_text, zh_text],
                source="lang_en.xml / lang_zh.xml",
                keys=[key],
            )
        )
    topics = [
        (
            "topic:shortcuts",
            "shortcuts",
            "Keyboard shortcuts",
            "快捷键",
            "All original Digital shortcuts and mouse gestures are available; the new design only adds non-conflicting shortcuts (Ctrl+K command palette, Ctrl+, settings, Ctrl+Shift+S Save As, Ctrl+W close). Single-letter shortcuts work only while the canvas has focus; text inputs take priority. Use the shortcut entries in this help centre to search by key (e.g. Ctrl+N, F1, R, Space) or action.",
            "原版 Digital 的全部快捷键与鼠标手势均可用；新设计只增补不冲突的快捷键（Ctrl+K 命令面板、Ctrl+, 设置、Ctrl+Shift+S 另存为、Ctrl+W 关闭）。单字母快捷键只在画布获得焦点时生效，文本输入框优先。可在帮助中心按按键（如 Ctrl+N、F1、R、Space）或动作搜索对应条目。",
            ["shortcuts", "快捷键", "keyboard", "键盘", "keys", "F1", "help", "帮助"],
            "shortcuts.md",
        ),
        (
            "topic:settings",
            "settings",
            "Settings",
            "设置",
            "The unified settings dialog (Ctrl+,) covers Appearance, Simulation, Editor, Language, Plugins and About. Appearance offers the four classic themes (Inkline, Graphite, Blueprint, Phosphor) and the modern themes (Clear Dawn/Night, Frost Light/Dark), plus Follow System, canvas pattern, grid and reduce motion. Language switches immediately without restart and applies to menus, dialogs and help. Simulation settings include step limits, oscillation recovery and clock options; Editor settings include grid, wire tooltips and label behaviour.",
            "统一设置对话框（Ctrl+,）包含外观、仿真、编辑器、语言、插件和关于。外观提供四套经典主题（墨线、石墨、蓝图、荧光）与现代主题（清透·晨/夜、毛玻璃·昼/夜），以及跟随系统、画布底纹、网格和减少动效。语言切换立即生效、无需重启，并作用于菜单、对话框和帮助。仿真设置包括步数上限、振荡恢复与时钟选项；编辑器设置包括网格、导线提示与标签行为。",
            ["settings", "设置", "preferences", "首选项", "theme", "主题", "language", "语言", "Ctrl+,", "appearance", "外观"],
            "shortcuts.md §6; design brief",
        ),
        (
            "topic:command-palette",
            "command palette",
            "Command palette",
            "命令面板",
            "Press Ctrl+K to open the command palette. Type to filter commands, components and recent files; arrow keys select, Enter runs, Esc closes. The palette is additive (the original has no Ctrl+K binding) and works when focus is not in a text input.",
            "按 Ctrl+K 打开命令面板。输入可过滤命令、元件和最近文件；方向键选择，Enter 执行，Esc 关闭。命令面板为新增功能（原版无 Ctrl+K 绑定），在非文本输入焦点时生效。",
            ["command palette", "命令面板", "Ctrl+K", "palette", "commands", "命令"],
            "shortcuts.md §8; design brief §9",
        ),
        (
            "topic:about",
            "about",
            "About Digital-RS",
            "关于 Digital-RS",
            "Digital-RS is a native Rust + GPUI rewrite of Helmut Neemann's Digital logic circuit designer and simulator, licensed under GPL-3.0. It preserves the original .dig/.fsm/.tru formats, test vector language, CLI protocol and shortcuts while adding a redesigned UI, offline help search and modern themes.",
            "Digital-RS 是 Helmut Neemann 的 Digital 逻辑电路设计与仿真器的 Rust + GPUI 原生重写，采用 GPL-3.0 许可。它保留原版 .dig/.fsm/.tru 格式、测试向量语言、CLI 协议与快捷键，并新增重设计的界面、离线帮助搜索与现代主题。",
            ["about", "关于", "version", "版本", "license", "许可", "GPL"],
            "design brief",
        ),
        (
            "topic:canvas",
            "canvas",
            "Canvas & schematic editor",
            "画布与原理图编辑器",
            "Canvas controls: click to select, drag to move, marquee select from empty space, right/middle drag to pan, mouse wheel to zoom anchored at the pointer (no Ctrl needed). Wire mode: click pins or grid points to route; D toggles rectangular/diagonal; F flips a corner; S splits a wire; R rotates; T places a tunnel; Q copies (pipette); Ctrl+Q replaces; P programs; +/- adjusts input count or constant; Esc cancels. Right-click an element to open its attribute dialog.",
            "画布操作：单击选择、拖动移动、从空白处框选、右键/中键拖动平移、鼠标滚轮以指针为锚点缩放（无需按 Ctrl）。连线模式：单击引脚或栅格点逐段连线；D 切换直角/对角；F 翻转拐角；S 拆分导线；R 旋转；T 放置隧道；Q 吸管复制；Ctrl+Q 吸管替换；P 编程；+/- 调整输入数或常量；Esc 取消。右键单击元件打开属性对话框。",
            ["canvas", "画布", "schematic", "原理图", "editor", "编辑器", "wire", "导线", "zoom", "缩放", "pan", "平移", "mouse", "鼠标"],
            "shortcuts.md §2, §7",
        ),
        (
            "topic:library",
            "library",
            "Component library panel",
            "元件库面板",
            "The component tree (F5 toggles visibility) combines the built-in Components tree with the lib/ directory. Double-click an element to insert it into the canvas; the search box filters incrementally by name, keyword and description. L repeats the last insertion while the canvas has focus.",
            "元件树（F5 显示/隐藏）由内置 Components 树与 lib/ 目录组成。双击元件插入画布；搜索框按名称、关键字和描述增量过滤。画布获得焦点时按 L 重复上次插入。",
            ["library", "元件库", "component tree", "元件树", "F5", "search", "搜索", "components"],
            "shortcuts.md §3",
        ),
        (
            "topic:inspector",
            "inspector",
            "Inspector panel",
            "检查器面板",
            "The inspector shows the selected element or wire, its label, position, rotation, pins and current value, or the simulation state (inputs, outputs, clocks, errors) when nothing is selected. Editing a label updates the element attribute immediately.",
            "检查器显示选中的元件或导线及其标签、位置、旋转、引脚和当前值；未选择时显示仿真状态（输入、输出、时钟、错误）。编辑标签会立即更新元件属性。",
            ["inspector", "检查器", "properties", "属性", "panel", "面板"],
            "design brief §9",
        ),
        (
            "topic:attributes",
            "attribute dialog",
            "Attribute dialog",
            "属性对话框",
            "The attribute dialog edits element or circuit properties. Enter confirms the default button, Esc cancels, and F1 moves focus between text components. Every element has a Help button that opens its help entry (description, pins, attributes).",
            "属性对话框用于编辑元件或电路属性。Enter 确认默认按钮，Esc 取消，F1 在文本组件间移动焦点。每个元件都有帮助按钮，可打开其帮助条目（简介、引脚、属性）。",
            ["attribute", "属性", "AttributeDialog", "dialog", "对话框", "F1", "help", "帮助"],
            "shortcuts.md §6; ElementHelpDialog",
        ),
        (
            "topic:data-editor",
            "data editor",
            "Data editor (ROM/RAM)",
            "数据编辑器（ROM/RAM）",
            "The data editor edits ROM/RAM/EEPROM/register initial data in hexadecimal with row/column addresses. Ctrl+C copies the selection as text; Ctrl+V pastes text (invalid formats show msg_errorPastingData); edits are undoable. Data can be imported/exported as Logisim hex, Intel HEX or raw binary.",
            "数据编辑器以十六进制编辑 ROM/RAM/EEPROM/寄存器的初始数据，显示行列地址。Ctrl+C 复制选中区域为文本；Ctrl+V 从文本粘贴（格式错误提示 msg_errorPastingData）；编辑可撤销。数据可导入/导出为 Logisim hex、Intel HEX 或原始二进制。",
            ["data editor", "数据编辑器", "ROM", "RAM", "EEPROM", "DataEditor", "hex", "十六进制"],
            "shortcuts.md §6; FILE-07",
        ),
        (
            "topic:truth-table",
            "truth table",
            "Truth table & Karnaugh map",
            "真值表与卡诺图",
            "The truth table dialog (F9 analysis) edits truth values with 0/1/X, supports multi-selection, undo/redo (Ctrl+Z/Ctrl+Y), Karnaugh map (F1), circuit generation from the current expression (F2), Quine-McCluskey minimisation and test generation. The Karnaugh map dialog toggles cells by click and reorders variables by drag.",
            "真值表对话框（F9 分析）用 0/1/X 编辑真值，支持多选、撤销/重做（Ctrl+Z/Ctrl+Y）、卡诺图（F1）、按当前表达式生成电路（F2）、Quine-McCluskey 最小化与生成测试。卡诺图对话框可点击切换单元格并拖动重排变量。",
            ["truth table", "真值表", "Karnaugh", "卡诺图", "TableDialog", "F9", "analysis", "分析"],
            "shortcuts.md §6; ANALYSE",
        ),
        (
            "topic:graph",
            "data graph",
            "Data graph / oscilloscope",
            "数据图 / 示波器",
            "The data graph (F6 data table, graph window) plots Data/Probe signals. F1 fits the data, Ctrl++ zooms in (1.25× around the graph centre), Ctrl+- zooms out (0.8×). ScopeTrigger provides edge/level triggers; the value table records measurements while running or stepping.",
            "数据图（F6 数据表、数据图窗口）绘制 Data/Probe 信号。F1 适应数据，Ctrl++ 放大（以图中心 1.25×），Ctrl+- 缩小（0.8×）。ScopeTrigger 提供边沿/电平触发；数据表在运行或单步时记录测量值。",
            ["graph", "数据图", "示波器", "oscilloscope", "GraphDialog", "F6", "waveform", "波形", "Data", "Probe"],
            "shortcuts.md §6; SIM-07",
        ),
        (
            "topic:terminal",
            "terminal",
            "Terminal",
            "终端",
            "The terminal dialog shows the character console driven by a Terminal element's pins. Ctrl+C copies the terminal text to the clipboard.",
            "终端对话框显示由 Terminal 元件引脚驱动的字符控制台。Ctrl+C 复制终端文本到剪贴板。",
            ["terminal", "终端", "TerminalDialog", "console", "控制台"],
            "shortcuts.md §6",
        ),
        (
            "topic:fsm",
            "fsm",
            "FSM editor",
            "状态机编辑器",
            html_to_text(en.get("msg_fsmHelp", "")),
            html_to_text(zh.get("msg_fsmHelp", "")),
            ["fsm", "状态机", "state machine", "state", "状态", "transition", "迁移", "FSMFrame"],
            "shortcuts.md §5; msg_fsmHelp",
        ),
        (
            "topic:expressions",
            "expressions",
            "Expression help",
            "表达式帮助",
            html_to_text(en.get("msg_expressionHelp", "")),
            html_to_text(zh.get("msg_expressionHelp", "")),
            ["expression", "表达式", "let", "and", "or", "xor", "not", "与", "或", "异或", "非"],
            "msg_expressionHelp",
        ),
        (
            "topic:errors",
            "errors",
            "Errors & diagnostics",
            "错误与诊断",
            "Error messages are localized and carry a message key (err_*, cli_*). Search this help centre by the key or message text to jump to the corresponding entry. Model errors identify the element/pin/subcircuit; CLI errors print the message and cause to stdout and exit with a documented code.",
            "错误消息已本地化并带有消息键（err_*、cli_*）。可在帮助中心按消息键或消息文本搜索跳转到对应条目。模型错误会指出元件/引脚/子电路；CLI 错误把消息与原因打印到 stdout 并以文档规定的退出码退出。",
            ["error", "错误", "diagnostics", "诊断", "exception", "异常", "err_", "cli_"],
            "lang_en.xml; cli.md §6",
        ),
    ]
    for id_, name, title_en, title_zh, body_en, body_zh, aliases, source in topics:
        keys = []
        if id_ == "topic:fsm":
            keys = ["msg_fsmHelp"]
        elif id_ == "topic:expressions":
            keys = ["msg_expressionHelp"]
        out.append(
            entry(
                id_,
                "topic",
                name,
                title_en,
                title_zh,
                body_en,
                body_zh,
                aliases=aliases,
                source=source,
                keys=keys,
            )
        )
    return out


def is_cjk(c: str) -> bool:
    o = ord(c)
    return 0x3400 <= o <= 0x4DBF or 0x4E00 <= o <= 0x9FFF or 0xF900 <= o <= 0xFAFF


def split_camel(token: str) -> list[str]:
    parts: list[str] = []
    start = 0
    for i in range(1, len(token)):
        if token[i].isupper() and token[i - 1].islower():
            if i > start:
                parts.append(token[start:i].lower())
            start = i
    if start < len(token):
        parts.append(token[start:].lower())
    return parts


def tokenize(text: str) -> list[str]:
    """Mirror of `help::tokenize` in crates/digital-ui/src/help.rs."""
    tokens: list[str] = []
    ascii_buf: list[str] = []
    cjk_buf: list[str] = []

    def flush_ascii() -> None:
        if not ascii_buf:
            return
        raw = "".join(ascii_buf)
        ascii_buf.clear()
        tokens.append(raw.lower())
        if any(c.isupper() for c in raw) and len(raw) > 2:
            parts = split_camel(raw)
            if len(parts) > 1:
                tokens.extend(parts)

    def flush_cjk() -> None:
        if not cjk_buf:
            return
        tokens.extend(cjk_buf)
        for i in range(len(cjk_buf) - 1):
            tokens.append(cjk_buf[i] + cjk_buf[i + 1])
        cjk_buf.clear()

    for c in text:
        if is_cjk(c):
            flush_ascii()
            cjk_buf.append(c)
        elif c.isalnum():
            flush_cjk()
            ascii_buf.append(c)
        else:
            flush_ascii()
            flush_cjk()
    flush_ascii()
    flush_cjk()
    return tokens


def entry_text(e: dict) -> str:
    parts = [
        e["name"],
        e["title_en"],
        e["title_zh"],
        e["body_en"],
        e["body_zh"],
        e.get("category_en", ""),
        e.get("category_zh", ""),
    ]
    parts.extend(e.get("aliases", []))
    for pin in e.get("pins", []):
        parts.extend([pin["name"], pin["desc_en"], pin["desc_zh"]])
    parts.extend(e.get("keys", []))
    parts.extend(e.get("examples", []))
    return " ".join(parts)


def build_index(entries: list[dict]) -> bytes:
    """Precomputed inverted index (DRHI v1): sorted tokens + posting lists.

    Layout: magic "DRHI", version u32, token_count u32, offsets[token_count+1]
    (absolute byte offsets), then records of (len u16, token bytes, posting
    count u32, postings u32...).  Keeping the index precomputed makes opening
    the help centre a plain JSON parse instead of a full tokenisation pass.
    """
    postings: dict[str, list[int]] = {}
    for idx, e in enumerate(entries):
        for tok in set(tokenize(entry_text(e))):
            postings.setdefault(tok, []).append(idx)
    tokens = sorted(postings, key=lambda s: s.encode("utf-8"))
    count = len(tokens)
    records_start = 12 + 4 * (count + 1)
    offsets: list[int] = []
    records = bytearray()
    for tok in tokens:
        offsets.append(records_start + len(records))
        tb = tok.encode("utf-8")
        if len(tb) > 0xFFFF:
            raise SystemExit(f"token too long: {tok!r}")
        plist = postings[tok]
        records += struct.pack("<H", len(tb)) + tb + struct.pack("<I", len(plist))
        records += struct.pack(f"<{len(plist)}I", *plist)
    offsets.append(records_start + len(records))
    header = b"DRHI" + struct.pack("<II", 1, count)
    return header + struct.pack(f"<{len(offsets)}I", *offsets) + bytes(records)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--lang-data", type=Path, default=DEFAULT_LANG_DATA)
    ap.add_argument("--components", type=Path, default=ROOT / "docs" / "parity" / "components.csv")
    ap.add_argument("--shortcuts", type=Path, default=ROOT / "docs" / "parity" / "shortcuts.md")
    ap.add_argument("--cli", type=Path, default=ROOT / "docs" / "parity" / "cli.md")
    ap.add_argument("--test-corpus", type=Path, default=ROOT / "docs" / "parity" / "test-corpus.md")
    ap.add_argument("--examples-dir", type=Path, default=DEFAULT_EXAMPLES)
    ap.add_argument("--out", type=Path, default=DEFAULT_OUT)
    ap.add_argument("--index-out", type=Path, default=None)
    args = ap.parse_args()
    index_out = args.index_out or args.out.with_name("help_index.bin")

    table = check_lang.parse_dril(args.lang_data.read_bytes())
    en = dict(zip(table.keys, table.langs["en"]))
    zh = dict(zip(table.keys, table.langs["zh"]))

    examples = scan_examples(args.examples_dir)
    entries: list[dict] = []
    entries.extend(build_components(args.components, en, zh, examples))
    entries.extend(build_shortcuts(args.shortcuts.read_text(encoding="utf-8"), en))
    entries.extend(build_cli(args.cli.read_text(encoding="utf-8"), en, zh))
    entries.extend(build_test_vectors(args.test_corpus.read_text(encoding="utf-8"), en, zh))
    entries.extend(build_errors_and_topics(en, zh))

    ids = [e["id"] for e in entries]
    if len(ids) != len(set(ids)):
        dup = sorted({i for i in ids if ids.count(i) > 1})
        raise SystemExit(f"duplicate help ids: {dup}")
    components = [e for e in entries if e["kind"] == "component"]
    if len(components) != 241:
        raise SystemExit(f"expected 241 component entries, got {len(components)}")
    pins = sum(len(e["pins"]) for e in entries)
    if pins != 302:
        raise SystemExit(f"expected 302 pin descriptions, got {pins}")
    for e in entries:
        for field in ("title_en", "title_zh", "body_en", "body_zh"):
            if not str(e[field]).strip():
                raise SystemExit(f"empty {field} in {e['id']}")

    data = {"version": 1, "entries": entries}
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(
        json.dumps(data, ensure_ascii=False, separators=(",", ":")), encoding="utf-8"
    )
    index_bytes = build_index(entries)
    index_out.write_bytes(index_bytes)
    kinds: dict[str, int] = {}
    for e in entries:
        kinds[e["kind"]] = kinds.get(e["kind"], 0) + 1
    print(
        f"wrote {args.out}: {len(entries)} entries {kinds}, "
        f"{pins} pins, {args.out.stat().st_size} bytes; "
        f"wrote {index_out}: {len(index_bytes)} bytes"
    )
    return 0


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    raise SystemExit(main())
