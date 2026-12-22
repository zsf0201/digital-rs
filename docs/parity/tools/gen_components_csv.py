#!/usr/bin/env python3
"""Generate docs/parity/components.csv from the raw inventory.

Inputs:
  docs/parity/tools/inventory.json   (produced by inventory.py from the Java sources
                                      at master d4f2825)
  D:\\digital-ref\\Digital\\src\\main\\dig\\lib\\**\\*.dig  (library circuits; the
                                      Description attribute lives inside each file)

Output:
  docs/parity/components.csv  (UTF-8, comma separated, one row per element)

Columns
  name               element name used in .dig files (e.g. And, D_FF, 7400)
  kind               builtin | builtin-legacy | lib-circuit | lib-include
  family             coarse functional family (mapped to Rust crates in feature-audit.md)
  catalog_en/_zh     path in the component tree (Components / Logic, DIL Chips / 74xx / basic)
  java_class / java_package   implementation class for builtins (empty for lib circuits)
  name_en / name_zh  localized short name
  help_en / help_zh  localized tool tip (flattened, full text)
  used_examples      occurrences in v0.31 examples/ (189 .dig)
  used_tests         occurrences in master src/test/resources/dig (390 .dig)
  used_lib           occurrences inside library .dig files (v0.31 lib, 132 .dig)
  lib_dig            relative path under lib/ for lib circuits
  notes              our remarks (behavioral parity notes, gaps, deviations)
"""
import csv
import glob
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
INVENTORY = os.path.join(HERE, "inventory.json")
OUT = os.path.join(ROOT, "docs", "parity", "components.csv")

FAMILY = {
    # logic
    "And": "logic", "NAnd": "logic", "Or": "logic", "NOr": "logic", "Not": "logic",
    "XOr": "logic", "XNOr": "logic", "LookUpTable": "logic",
    # arithmetic
    "Add": "arith", "Sub": "arith", "Mul": "arith", "Div": "arith", "BarrelShifter": "arith",
    "Comparator": "arith", "Neg": "arith", "BitExtender": "arith", "BitCount": "arith", "PRNG": "arith",
    # flipflops
    "D_FF": "flipflop", "D_FF_AS": "flipflop", "JK_FF": "flipflop", "JK_FF_AS": "flipflop",
    "RS_FF": "flipflop", "RS_FF_AS": "flipflop", "T_FF": "flipflop", "Monoflop": "flipflop",
    # wiring
    "Ground": "wiring", "VDD": "wiring", "Const": "wiring", "Tunnel": "wiring", "Splitter": "wiring",
    "BusSplitter": "wiring", "Driver": "wiring", "DriverInvSel": "wiring", "Delay": "wiring",
    "NotConnected": "wiring", "Multiplexer": "wiring", "Demultiplexer": "wiring", "Decoder": "wiring",
    "BitSelector": "wiring", "PriorityEncoder": "wiring", "Clock": "wiring", "AsyncSeq": "wiring",
    "Reset": "wiring", "Break": "wiring", "Stop": "wiring",
    # io
    "In": "io", "Out": "io", "Probe": "io", "Button": "io", "DipSwitch": "io", "ScopeTrigger": "instrument",
    # display
    "LED": "display", "RGBLED": "display", "Seven-Seg": "display", "Seven-Seg-Hex": "display",
    "SixteenSeg": "display", "LightBulb": "display", "ButtonLED": "display",
    "PolarityAwareLED": "display", "LedMatrix": "display",
    # peripherals / peripherals + memory
    "Keyboard": "peripheral", "Terminal": "peripheral", "Telnet": "peripheral", "VGA": "peripheral",
    "MIDI": "peripheral", "GraphicCard": "peripheral", "RotEncoder": "peripheral",
    "StepperMotorUnipolar": "peripheral", "StepperMotorBipolar": "peripheral", "PinControl": "io",
    "PowerSupply": "wiring",
    # memory
    "Register": "memory", "RegisterFile": "memory", "Counter": "memory", "CounterPreset": "memory",
    "ROM": "memory", "ROMDualPort": "memory", "RAMDualPort": "memory", "BlockRAMDualPort": "memory",
    "RAMSinglePort": "memory", "RAMSinglePortSel": "memory", "RAMDualAccess": "memory", "RAMAsync": "memory",
    "EEPROM": "memory", "EEPROMDualPort": "memory",
    # pld / wired logic
    "Diode": "pld", "DiodeForward": "pld", "DiodeBackward": "pld", "PullUp": "pld", "PullDown": "pld",
    # switches
    "Switch": "switch", "SwitchDT": "switch", "Relay": "switch", "RelayDT": "switch",
    "TransGate": "switch", "NFET": "switch", "PFET": "switch", "FGNFET": "switch", "FGPFET": "switch",
    "Fuse": "switch",
    # misc
    "Testcase": "test", "Text": "decoration", "Rectangle": "decoration",
    "Data": "instrument", "GenericCode": "generic", "GenericInitCode": "generic",
    "External": "hdl", "ExternalFile": "hdl",
}

NOTES = {
    "Diode": "Java description exists (core.pld.Diode) but is not in the library tree; superseded by DiodeForward/DiodeBackward. Keep loader support for legacy files only.",
    "RegisterFile": "zh translation missing in master (lang_missing.tsv: elem_RegisterFile); add our own zh string.",
    "External": "Runs external VHDL/Verilog toolchains (GHDL / Icarus Verilog); needs ghdl/iverilog installed; generated wrapper uses std IO protocol.",
    "ExternalFile": "Like External, code is read from a separate HDL file; relative path resolved against the .dig file.",
    "Telnet": "Opens a local TCP server (core.io.telnet.Server) on attribute 'port' (default 23), forwarding bytes between a TCP client and the circuit like a serial line.",
    "MIDI": "Uses javax.sound.midi; maps to platform MIDI (Windows MME / macOS CoreMIDI / ALSA through winmm/alsa bindings or WASM plugin).",
    "VGA": "R/G/B/H/V/C pins; the VGA window decodes horizontal/vertical sync timing into a picture (classic 640x480@60 / 320x200 timings).",
    "GraphicCard": "Graphic RAM used by VGA and LedMatrix; data editable hex-style.",
    "Terminal": "ANSI-ish character console (ConsoleTerminal) driven by circuit pins; font rendering matters.",
    "Keyboard": "Keyboard matrix dialog + 'mapToKey' single-key shortcut binding via AWT KeyStroke.",
    "Clock": "Configurable frequency / real-time clock; single clock can be stepped with 'C'.",
    "Break": "Stops run-to-break (F7 / B) when reached.",
    "Stop": "Stops the simulation when reached.",
    "Probe": "Value probe; label '.fsm' links a probe to an FSM opened in FSM editor; also graph source.",
    "ScopeTrigger": "Data graph trigger source (edge/level).",
    "Data": "Data graph sink (draws signal in the graph window).",
    "Testcase": "Embedded test vector element (see test-corpus.md for the vector language).",
    "GenericCode": "Generic circuit code/parameters (ResolveGenerics) used by generic library circuits.",
    "GenericInitCode": "Init code for generic circuits.",
    "Seven-Seg": "7-segment display, decimal (0..9 + E/off); active high inputs a..g.",
    "Seven-Seg-Hex": "7-segment display with 4-bit hex input.",
    "SixteenSeg": "16-segment display; 16 data pins.",
    "RGBLED": "RGB LED with 3 color inputs.",
    "PolarityAwareLED": "Two-pin LED showing polarity (anode/cathode).",
    "LED": "Regular LED; colors configurable; has 'measurement' support.",
    "Monoflop": "Retriggerable monoflop with configurable pulse width steps.",
    "AsyncSeq": "Asynchronous sequential timing component (asynchronous FSM / Muller C-element style).",
    "PRNG": "Random number generator; 'resetRandom' key and start values; deterministic seeds.",
    "Reset": "Reset component: resets connected flip-flops/memories at simulation start.",
    "Fuse": "Fuse: programmable one-time link (set in edit mode with P).",
    "FGNFET": "Floating gate NFET; charge programmable with P.",
    "FGPFET": "Floating gate PFET; charge programmable with P.",
    "DiodeForward": "Pull-up diode (to VDD).",
    "DiodeBackward": "Pull-down diode (to GND).",
    "PullUp": "Pull-up resistor (edit-time placeholder for net state).",
    "PullDown": "Pull-down resistor (edit-time placeholder for net state).",
    "RotEncoder": "Rotary encoder (quadrature A/B outputs).",
}


def flat(s):
    return re.sub(r"\s+", " ", (s or "").replace("\r", " ").replace("\n", " ")).strip()


def lib_description(path):
    x = open(path, encoding="utf-8", errors="replace").read()
    m = re.search(r"<attributes>.*?</attributes>", x, re.S)
    if not m:
        return ""
    mm = re.search(r"<string>Description</string>\s*<string>(.*?)</string>", m.group(0), re.S)
    if mm:
        return flat(mm.group(1))
    return ""


def main():
    inv = json.load(open(INVENTORY, encoding="utf-8"))
    dc = inv["dig_counts"]
    ex, ts, lib = dc["v31_examples"], dc["master_testres"], dc["v31_lib"]

    libmap = {x["name"]: x for x in inv["lib_elements"]}
    rows = []
    for e in inv["elements"]:
        n = e["name"]
        path = (libmap.get(n) or {}).get("lib_path") or ""
        cat = " / ".join(p.strip() for p in path.split("/")) if path else ""
        if cat.startswith("Components / "):
            cat_en = cat[len("Components / "):]
        else:
            cat_en = cat
        cat_zh = cat_en  # lib_path_zh is not recorded; zh labels are in lang_*.xml (lib_* keys)
        kind = "builtin" if path else "builtin-legacy"
        rows.append({
            "name": n,
            "kind": kind,
            "family": FAMILY.get(n, "misc"),
            "catalog_en": cat_en,
            "catalog_zh": cat_zh,
            "java_class": e.get("java_class", ""),
            "java_package": e.get("package", ""),
            "name_en": flat(e.get("en")),
            "name_zh": flat(e.get("zh")),
            "help_en": flat(e.get("en_tt")),
            "help_zh": flat(e.get("zh_tt")),
            "used_examples": ex.get(n, 0),
            "used_tests": ts.get(n, 0),
            "used_lib": lib.get(n, 0),
            "lib_dig": "",
            "notes": NOTES.get(n, ""),
        })

    libbase = os.environ.get("DIGITAL_LIB_DIR", r"D:\digital-ref\Digital\src\main\dig\lib")
    libfiles = sorted(glob.glob(os.path.join(libbase, "**", "*.dig"), recursive=True))
    for p in libfiles:
        rel = os.path.relpath(p, libbase).replace("\\", "/")
        base = os.path.splitext(os.path.basename(rel))[0]
        folder = os.path.dirname(rel)
        top = folder.split("/")[0]
        if base.endswith("-inc"):
            kind, fam = "lib-include", "generic"
        elif top == "DIL Chips":
            kind = "lib-circuit"
            seg = folder.split("/")
            fam = seg[1].lower() if len(seg) > 1 else "dil"
            if fam in ("eproms", "eeprom"):
                fam = "eeprom"
            elif fam == "rams":
                fam = "ram"
        elif top == "RAMs":
            kind, fam = "lib-circuit", "ram"
        else:
            kind, fam = "lib-circuit", "misc"
        rows.append({
            "name": base,
            "kind": kind,
            "family": fam,
            "catalog_en": "lib / " + folder,
            "catalog_zh": "lib / " + folder,
            "java_class": "",
            "java_package": "",
            "name_en": lib_description(p),
            "name_zh": "",
            "help_en": "",
            "help_zh": "",
            "used_examples": ex.get(base, 0),
            "used_tests": ts.get(base, 0),
            "used_lib": lib.get(base, 0),
            "lib_dig": rel,
            "notes": "",
        })

    cols = ["name", "kind", "family", "catalog_en", "catalog_zh", "java_class", "java_package",
            "name_en", "name_zh", "help_en", "help_zh", "used_examples", "used_tests", "used_lib",
            "lib_dig", "notes"]
    with open(OUT, "w", encoding="utf-8", newline="") as f:
        w = csv.DictWriter(f, fieldnames=cols)
        w.writeheader()
        for r in rows:
            w.writerow(r)
    counts = {}
    for r in rows:
        counts[r["kind"]] = counts.get(r["kind"], 0) + 1
    print(f"wrote {OUT}: {len(rows)} rows {counts}")


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    main()
