//! Component library catalogue for the left panel and command palette:
//! built-in elements plus `.dig` subcircuits discovered next to the open
//! document and in the bundled library directories.

use std::path::{Path, PathBuf};

use digital_ui::widgets::space;
use digital_ui::{Language, Theme};
use gpui::{Context, IntoElement, Render, SharedString, Window, div, prelude::*, px};

use crate::commands::fuzzy_score;
use crate::skin;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Gates,
    Io,
    Arithmetic,
    Routing,
    Sequential,
    Memory,
    Switches,
    Power,
    Misc,
}

impl Category {
    pub const ALL: [Category; 9] = [
        Category::Gates,
        Category::Io,
        Category::Arithmetic,
        Category::Routing,
        Category::Sequential,
        Category::Memory,
        Category::Switches,
        Category::Power,
        Category::Misc,
    ];

    pub fn label_key(self) -> &'static str {
        match self {
            Category::Gates => "library.cat.gates",
            Category::Io => "library.cat.io",
            Category::Arithmetic => "library.cat.arithmetic",
            Category::Routing => "library.cat.routing",
            Category::Sequential => "library.cat.sequential",
            Category::Memory => "library.cat.memory",
            Category::Switches => "library.cat.switches",
            Category::Power => "library.cat.power",
            Category::Misc => "library.cat.misc",
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        digital_ui::t(lang, self.label_key())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Builtin {
    /// `.dig` elementName written into the document.
    pub element_name: &'static str,
    /// Short display name in the library list and palette.
    pub label: &'static str,
    pub category: Category,
    pub keywords: &'static str,
}

macro_rules! builtin {
    ($name:literal, $label:literal, $cat:ident, $kw:literal) => {
        Builtin {
            element_name: $name,
            label: $label,
            category: Category::$cat,
            keywords: $kw,
        }
    };
}

/// All built-in elements that can be placed from the UI.
pub const BUILTINS: &[Builtin] = &[
    // Gates
    builtin!("And", "And", Gates, "and gate conjunction"),
    builtin!("NAnd", "NAND", Gates, "nand gate"),
    builtin!("Or", "Or", Gates, "or gate disjunction"),
    builtin!("NOr", "NOR", Gates, "nor gate"),
    builtin!("XOr", "XOR", Gates, "xor gate exclusive"),
    builtin!("XNOr", "XNOR", Gates, "xnor equivalence"),
    builtin!("Not", "Not", Gates, "not inverter"),
    // I/O
    builtin!("In", "Input", Io, "in input switch source"),
    builtin!("Out", "Output", Io, "out output sink"),
    builtin!("LED", "LED", Io, "led lamp light"),
    builtin!("Clock", "Clock", Io, "clock generator"),
    builtin!("Const", "Const", Io, "const constant value"),
    builtin!("Ground", "Ground", Io, "ground gnd 0"),
    builtin!("VDD", "VDD", Io, "vdd vcc power high 1"),
    builtin!("PullUp", "Pull-Up", Io, "pull up resistor"),
    builtin!("PullDown", "Pull-Down", Io, "pull down resistor"),
    builtin!("Probe", "Probe", Io, "probe measure"),
    builtin!("Tunnel", "Tunnel", Io, "tunnel net label"),
    builtin!("Terminal", "Terminal", Io, "terminal console"),
    builtin!("Break", "Break", Io, "break breakpoint"),
    builtin!("Reset", "Reset", Io, "reset"),
    builtin!("NotConnected", "Not Connected", Io, "nc unused"),
    // Arithmetic
    builtin!("Add", "Add", Arithmetic, "add adder sum plus"),
    builtin!("Sub", "Sub", Arithmetic, "sub subtract minus"),
    builtin!("Mul", "Mul", Arithmetic, "mul multiply product"),
    builtin!("Neg", "Neg", Arithmetic, "neg negate two's complement"),
    builtin!("Comparator", "Comparator", Arithmetic, "compare comparator"),
    builtin!(
        "BitExtender",
        "Bit Extender",
        Arithmetic,
        "extend sign zero"
    ),
    builtin!("BitSelector", "Bit Selector", Arithmetic, "select bit"),
    builtin!(
        "LookUpTable",
        "Look-Up Table",
        Arithmetic,
        "lut lookup table"
    ),
    // Routing
    builtin!(
        "Multiplexer",
        "Multiplexer",
        Routing,
        "mux multiplexer select"
    ),
    builtin!(
        "Demultiplexer",
        "Demultiplexer",
        Routing,
        "demux demultiplexer"
    ),
    builtin!("Decoder", "Decoder", Routing, "decoder decode"),
    builtin!("Driver", "Driver", Routing, "driver tri-state"),
    builtin!(
        "DriverInvSel",
        "Driver (inv. sel)",
        Routing,
        "driver tristate inverted select"
    ),
    builtin!("Splitter", "Splitter", Routing, "splitter bus split"),
    builtin!("BusSplitter", "Bus Splitter", Routing, "bus splitter"),
    builtin!("Delay", "Delay", Routing, "delay"),
    builtin!(
        "PriorityEncoder",
        "Priority Encoder",
        Routing,
        "priority encoder"
    ),
    // Sequential
    builtin!(
        "D_FF",
        "D Flip-Flop",
        Sequential,
        "d flip flop dff register bit"
    ),
    builtin!(
        "D_FF_AS",
        "D Flip-Flop (async set/clr)",
        Sequential,
        "d flip flop async set clear"
    ),
    builtin!("JK_FF", "JK Flip-Flop", Sequential, "jk flip flop"),
    builtin!(
        "JK_FF_AS",
        "JK Flip-Flop (async)",
        Sequential,
        "jk flip flop async set clear"
    ),
    builtin!("RS_FF", "RS Flip-Flop", Sequential, "rs flip flop sr latch"),
    builtin!(
        "RS_FF_AS",
        "RS Flip-Flop (async)",
        Sequential,
        "rs flip flop async sr latch"
    ),
    builtin!("T_FF", "T Flip-Flop", Sequential, "t flip flop toggle"),
    builtin!("Monoflop", "Monoflop", Sequential, "monoflop one shot"),
    builtin!("Counter", "Counter", Sequential, "counter binary"),
    builtin!(
        "CounterPreset",
        "Counter Preset",
        Sequential,
        "counter preset load"
    ),
    builtin!("Register", "Register", Sequential, "register"),
    builtin!("PRNG", "PRNG", Sequential, "prng random lfsr"),
    builtin!("RegisterFile", "Register File", Sequential, "register file"),
    // Memory
    builtin!("ROM", "ROM", Memory, "rom read only memory"),
    builtin!("EEPROM", "EEPROM", Memory, "eeprom"),
    builtin!(
        "EEPROMDualPort",
        "EEPROM Dual Port",
        Memory,
        "eeprom dual port"
    ),
    builtin!("RAMAsync", "RAM (async)", Memory, "ram async memory"),
    builtin!(
        "RAMDualPort",
        "RAM Dual Port",
        Memory,
        "ram dual port memory"
    ),
    builtin!(
        "RAMSinglePort",
        "RAM Single Port",
        Memory,
        "ram single port memory"
    ),
    builtin!(
        "RAMSinglePortSel",
        "RAM Single Port (sel)",
        Memory,
        "ram single port select"
    ),
    builtin!(
        "RAMDualAccess",
        "RAM Dual Access",
        Memory,
        "ram dual access"
    ),
    builtin!(
        "BlockRAMDualPort",
        "Block RAM Dual Port",
        Memory,
        "block ram dual port"
    ),
    builtin!(
        "GraphicCard",
        "Graphic Card",
        Memory,
        "graphic card vram ram"
    ),
    // Switches & transistors
    builtin!("Switch", "Switch", Switches, "switch toggle"),
    builtin!("NFET", "N-FET", Switches, "nfet transistor"),
    builtin!("PFET", "P-FET", Switches, "pfet transistor"),
    builtin!("FGNFET", "Floating Gate N-FET", Switches, "fgnfet flash"),
    builtin!("FGPFET", "Floating Gate P-FET", Switches, "fgpfet flash"),
    builtin!(
        "TransGate",
        "Transmission Gate",
        Switches,
        "transmission gate"
    ),
    builtin!("Relay", "Relay", Switches, "relay"),
    builtin!(
        "RelayDT",
        "Relay (changeover)",
        Switches,
        "relay dt changeover"
    ),
    builtin!("Fuse", "Fuse", Switches, "fuse"),
    builtin!("Diode", "Diode", Switches, "diode"),
    builtin!("DiodeForward", "Diode (forward)", Switches, "diode"),
    builtin!("DiodeBackward", "Diode (backward)", Switches, "diode"),
    // Power
    builtin!("PowerSupply", "Power Supply", Power, "power supply"),
    // Misc
    builtin!("PinControl", "Pin Control", Misc, "pin control"),
];

pub fn builtin_by_name(element_name: &str) -> Option<&'static Builtin> {
    BUILTINS.iter().find(|b| b.element_name == element_name)
}

/// Icon name shown next to a built-in element in the library list.
pub fn element_icon(element_name: &str) -> &'static str {
    match element_name {
        "And" => "elem.and",
        "NAnd" => "elem.nand",
        "Or" => "elem.or",
        "NOr" => "elem.nor",
        "XOr" => "elem.xor",
        "XNOr" => "elem.xnor",
        "Not" => "elem.not",
        "Buffer" => "elem.buffer",
        "In" | "Out" | "Tunnel" | "NotConnected" => "elem.io",
        "LED" | "LightBulb" | "RGBLED" | "PolarityAwareLED" | "ButtonLED" => "elem.led",
        "Clock" | "AsyncSeq" => "elem.clock",
        "Const" | "Reset" | "Break" | "Stop" => "elem.const",
        "Ground" => "elem.ground",
        "VDD" | "PowerSupply" => "power",
        "PullUp" | "PullDown" => "elem.pull",
        "Probe" | "Data" | "ScopeTrigger" => "waveform",
        "Terminal" | "Keyboard" | "Telnet" | "MIDI" => "terminal",
        "Add" | "Sub" | "Mul" | "Neg" | "Div" | "Comparator" | "BitExtender" | "BitSelector"
        | "BarrelShifter" | "BitCount" | "Shifter" => "elem.arithmetic",
        "Mux" | "Demux" | "Decoder" | "PriorityEncoder" => "elem.mux",
        "Splitter" | "BusSplitter" => "elem.splitter",
        "D_FF" | "D_FF_AS" | "JK_FF" | "JK_FF_AS" | "T_FF" | "RS_FF" | "RS_FF_AS" | "Counter"
        | "CounterPreset" | "Register" | "ShiftRegister" | "Monoflop" | "Delay" | "PRNG" => {
            "elem.flipflop"
        }
        "ROM" | "ROMDualPort" | "RAM" | "RAMDualPort" | "RAMSinglePort" | "RAMSinglePortSel"
        | "RAMAsync" | "RAMDualAccess" | "EEPROM" | "EEPROMDualPort" | "BlockRAMDualPort"
        | "RegisterFile" | "LookUpTable" => "memorychip",
        "Switch" | "SwitchDT" | "DipSwitch" | "Button" | "Fuse" | "Relay" | "RelayDT" | "NFET"
        | "PFET" | "FGNFET" | "FGPFET" | "Diode" | "DiodeForward" | "DiodeBackward" => {
            "elem.switch"
        }
        "External" | "ExternalFile" | "GenericCode" | "GenericInitCode" => "puzzlepiece.extension",
        "Testcase" => "list.bullet.rectangle",
        "Seven-Seg" | "Seven-Seg-Hex" | "SixteenSeg" | "LedMatrix" | "VGA" | "GraphicCard" => {
            "square.grid.2x2"
        }
        _ => "square.grid.2x2",
    }
}

/// Localized display name of a built-in element (`elem_<name>` in the
/// migrated language table), falling back to the English catalogue label.
pub fn localized_element_name(lang: Language, element_name: &str, fallback: &str) -> String {
    let key = format!("elem_{element_name}");
    let text = digital_ui::t_lang(lang.lang_code(), &key);
    if text == key {
        fallback.to_owned()
    } else {
        text.to_owned()
    }
}

/// Short English tag shown at the right edge of a library row (`AND`, `XOR`,
/// `NAND`, …). Long element names return an empty tag so the localized name
/// keeps the available width.
pub fn short_element_name(element_name: &str) -> String {
    let tag = match element_name {
        "And" => "AND",
        "NAnd" => "NAND",
        "Or" => "OR",
        "NOr" => "NOR",
        "XOr" => "XOR",
        "XNOr" => "XNOR",
        "Not" => "NOT",
        "Buffer" => "BUF",
        other => {
            if other.len() > 8 {
                return String::new();
            }
            return other.to_ascii_uppercase();
        }
    };
    tag.to_owned()
}

/// One `.dig` subcircuit found in a library directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryCircuit {
    /// Value written into `elementName` (`Sub.dig` or `relative/Sub.dig`).
    pub element_name: String,
    pub display_name: String,
    pub path: PathBuf,
}

/// Drag payload for dragging a library entry onto the schematic canvas.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryDragItem {
    pub element_name: String,
    pub label: String,
}

impl LibraryDragItem {
    pub fn new(element_name: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            element_name: element_name.into(),
            label: label.into(),
        }
    }

    pub fn builtin(b: &Builtin) -> Self {
        Self::new(b.element_name, b.label)
    }

    pub fn circuit(c: &LibraryCircuit) -> Self {
        Self::new(c.element_name.clone(), c.display_name.clone())
    }
}

/// Floating preview rendered while dragging a library entry.
pub struct LibraryDragPreview {
    label: SharedString,
}

impl LibraryDragPreview {
    pub fn new(label: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
        }
    }
}

impl Render for LibraryDragPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::of(cx).clone();
        let tk = &theme.tokens;
        div()
            .flex()
            .items_center()
            .h(px(theme.layout.row))
            .px(px(space::S2))
            .rounded(px(theme.radii.sm))
            .bg(skin::glass_fill(&theme, true))
            .border_1()
            .border_color(tk.selection_border)
            .shadow(skin::drag_shadow(&theme))
            .text_size(px(theme.sizes.sm))
            .text_color(tk.ink)
            .child(self.label.clone())
    }
}

/// Searches library directories recursively for `.dig` circuits. Earlier
/// directories win on name collisions; results are sorted by display name.
pub fn scan_library_dirs(dirs: &[PathBuf]) -> Vec<LibraryCircuit> {
    let mut out: Vec<LibraryCircuit> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for dir in dirs {
        let mut files = Vec::new();
        collect_dig(dir, &mut files, 0);
        files.sort();
        for path in files {
            let Some(file_name) = path.file_name().and_then(|s| s.to_str()) else {
                continue;
            };
            let Ok(rel) = path.strip_prefix(dir) else {
                continue;
            };
            let element_name = rel.to_string_lossy().replace('\\', "/");
            let lower = element_name.to_ascii_lowercase();
            if !seen.insert(lower) {
                continue;
            }
            let display_name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or(file_name)
                .to_string();
            out.push(LibraryCircuit {
                element_name,
                display_name,
                path,
            });
        }
    }
    out.sort_by(|a, b| a.display_name.cmp(&b.display_name));
    out
}

/// Directories that make up the component library for a document:
/// the document's own folder (primary, so sibling subcircuits resolve), then
/// `DIGITAL_RS_LIB` entries, then the bundled `<exe>/lib` folder.
pub fn default_library_dirs(circuit_path: Option<&Path>) -> Vec<PathBuf> {
    library_dirs_with_extra(circuit_path, None)
}

/// Like [`default_library_dirs`] but inserts the user-configured library
/// directory (`SETTINGS_LIBRARY_PATH`, FILE-06) right after the document's
/// own folder so user circuits take precedence over bundled ones.
pub fn library_dirs_with_extra(circuit_path: Option<&Path>, extra: Option<&Path>) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(parent) = circuit_path.and_then(|p| p.parent()) {
        dirs.push(parent.to_path_buf());
    }
    if let Some(extra) = extra {
        dirs.push(extra.to_path_buf());
    }
    if let Some(lib) = std::env::var_os("DIGITAL_RS_LIB") {
        for part in std::env::split_paths(&lib) {
            if !part.as_os_str().is_empty() {
                dirs.push(part);
            }
        }
    }
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        dirs.push(dir.join("lib"));
    }
    let mut seen = std::collections::BTreeSet::new();
    dirs.retain(|d| d.is_dir() && seen.insert(d.clone()));
    dirs
}

fn collect_dig(dir: &Path, out: &mut Vec<PathBuf>, depth: usize) {
    if depth > 8 || out.len() > 4000 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            // Skip hidden folders and common build outputs.
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            if name.starts_with('.') || name == "target" || name == "node_modules" {
                continue;
            }
            collect_dig(&p, out, depth + 1);
        } else if p
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("dig"))
            == Some(true)
        {
            out.push(p);
        }
    }
}

/// A ranked library search hit (built-in or `.dig` circuit).
#[derive(Clone, Debug, PartialEq)]
pub enum LibraryHit {
    Builtin(&'static Builtin),
    Circuit { circuit: LibraryCircuit, score: i32 },
}

/// Filters built-in elements by query; keeps catalogue order when the query
/// is empty, otherwise sorts by fuzzy score descending.
pub fn search_builtins(query: &str) -> Vec<(i32, &'static Builtin)> {
    if query.trim().is_empty() {
        return BUILTINS.iter().map(|b| (0, b)).collect();
    }
    let mut hits: Vec<(i32, &'static Builtin)> = Vec::new();
    for b in BUILTINS {
        let mut best: Option<i32> = None;
        for text in [b.label, b.element_name, b.keywords] {
            if let Some(s) = fuzzy_score(query, text) {
                let exact_bonus = if text.eq_ignore_ascii_case(query.trim()) {
                    30
                } else {
                    0
                };
                let prefix_bonus = if text
                    .to_ascii_lowercase()
                    .starts_with(&query.trim().to_ascii_lowercase())
                {
                    12
                } else {
                    0
                };
                let score = s + exact_bonus + prefix_bonus;
                best = Some(best.map_or(score, |b| b.max(score)));
            }
        }
        if let Some(score) = best {
            hits.push((score, b));
        }
    }
    if !query.trim().is_empty() {
        hits.sort_by_key(|a| std::cmp::Reverse(a.0));
    }
    hits
}

/// Filters `.dig` library circuits by fuzzy match on the file stem.
pub fn search_circuits(query: &str, circuits: &[LibraryCircuit]) -> Vec<(i32, usize)> {
    if query.trim().is_empty() {
        return (0..circuits.len()).map(|i| (0, i)).collect();
    }
    let mut hits = Vec::new();
    for (i, c) in circuits.iter().enumerate() {
        if let Some(score) = fuzzy_score(query, &c.display_name) {
            let bonus = if c
                .display_name
                .to_ascii_lowercase()
                .starts_with(&query.trim().to_ascii_lowercase())
            {
                10
            } else {
                0
            };
            hits.push((score + bonus, i));
        }
    }
    if !query.trim().is_empty() {
        hits.sort_by_key(|a| std::cmp::Reverse(a.0));
    }
    hits
}

/// Default `elementAttributes` entry values for a freshly placed element.
/// Only attributes whose default differs from the Java element default or
/// benefit from a unique label are listed; unknown attributes fall back to
/// the element's own defaults when the model is built.
pub fn default_attributes(element_name: &str, existing: &[&str]) -> Vec<(String, DefaultAttr)> {
    let next_label = |prefix: &str| -> String {
        for n in 1.. {
            let cand = format!("{prefix}{n}");
            if !existing.iter().any(|l| *l == cand) {
                return cand;
            }
        }
        unreachable!()
    };
    match element_name {
        "In" => vec![("Label".into(), DefaultAttr::Text(next_label("E")))],
        "Out" | "LED" => vec![("Label".into(), DefaultAttr::Text(next_label("Q")))],
        "Clock" => vec![("Label".into(), DefaultAttr::Text(next_label("C")))],
        "Tunnel" => vec![("NetName".into(), DefaultAttr::Text(next_label("N")))],
        "Probe" => vec![("Label".into(), DefaultAttr::Text(next_label("P")))],
        "Const" => vec![
            ("Label".into(), DefaultAttr::Text(next_label("K"))),
            ("Value".into(), DefaultAttr::Int(1)),
        ],
        "And" | "NAnd" | "Or" | "NOr" | "XOr" | "XNOr" => {
            vec![("Inputs".into(), DefaultAttr::Int(2))]
        }
        "Add" | "Sub" | "Mul" | "Neg" | "Register" | "D_FF" | "Counter" => {
            vec![("Bits".into(), DefaultAttr::Int(4))]
        }
        "Multiplexer" | "Demultiplexer" | "Decoder" => {
            vec![("Selector Bits".into(), DefaultAttr::Int(1))]
        }
        "Splitter" => vec![
            ("Input Splitting".into(), DefaultAttr::Text("4,4".into())),
            ("Output Splitting".into(), DefaultAttr::Text("8".into())),
        ],
        _ => Vec::new(),
    }
}

/// Value kind for a freshly created attribute entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DefaultAttr {
    Text(String),
    Int(i64),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_catalogue_is_unique_and_complete() {
        let mut names = std::collections::BTreeSet::new();
        for b in BUILTINS {
            assert!(names.insert(b.element_name), "duplicate {}", b.element_name);
            assert!(!b.label.is_empty());
            assert!(b.keywords.len() > 2);
            assert!(b.element_name.is_ascii());
        }
        assert!(BUILTINS.len() >= 70, "catalogue covers the element pack");
        for cat in Category::ALL {
            assert!(BUILTINS.iter().any(|b| b.category == cat), "{cat:?}");
            assert!(
                digital_ui::STRINGS
                    .iter()
                    .any(|(k, _, _)| *k == cat.label_key())
            );
        }
    }

    #[test]
    fn search_ranks_exact_and_prefix_matches_first() {
        let hits = search_builtins("and");
        assert!(!hits.is_empty());
        assert!(
            hits[0].1.label == "And" || hits[0].1.label == "NAND" || hits[0].1.label == "Or",
            "unexpected top hit {:?}",
            hits[0]
        );
        let hits = search_builtins("74hc");
        assert!(hits.is_empty());
        let hits = search_builtins("d flip");
        assert!(hits.iter().any(|(_, b)| b.element_name == "D_FF"));
        let all = search_builtins("");
        assert_eq!(all.len(), BUILTINS.len());
    }

    #[test]
    fn scans_library_dirs_with_precedence() {
        let base = std::env::temp_dir().join(format!("digital_rs_lib_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let a = base.join("a");
        let b = base.join("b");
        std::fs::create_dir_all(a.join("sub")).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("Cell.dig"), "<circuit/>").unwrap();
        std::fs::write(a.join("sub").join("Gate.dig"), "<circuit/>").unwrap();
        std::fs::write(b.join("Cell.dig"), "<circuit/>").unwrap();
        std::fs::write(b.join("Other.dig"), "<circuit/>").unwrap();
        let circuits = scan_library_dirs(&[a.clone(), b.clone()]);
        let names: Vec<&str> = circuits.iter().map(|c| c.element_name.as_str()).collect();
        assert!(names.contains(&"Cell.dig"));
        assert!(names.contains(&"sub/Gate.dig"));
        assert!(names.contains(&"Other.dig"));
        assert_eq!(
            circuits.iter().filter(|c| c.display_name == "Cell").count(),
            1,
            "first directory wins on collisions"
        );
        let cell = circuits
            .iter()
            .find(|c| c.element_name == "Cell.dig")
            .unwrap();
        assert_eq!(cell.path, a.join("Cell.dig"));
        let hits = search_circuits("gate", &circuits);
        assert_eq!(
            hits[0].1,
            circuits
                .iter()
                .position(|c| c.display_name == "Gate")
                .unwrap()
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn default_attributes_generate_unique_labels() {
        let attrs = default_attributes("In", &["E1", "E2"]);
        assert_eq!(attrs[0].0, "Label");
        assert_eq!(attrs[0].1, DefaultAttr::Text("E3".into()));
        assert!(default_attributes("And", &[]).contains(&("Inputs".into(), DefaultAttr::Int(2))));
        assert!(default_attributes("Unknown", &[]).is_empty());
    }

    #[test]
    fn default_library_dirs_are_existing_and_deduped() {
        let base = std::env::temp_dir().join(format!("digital_rs_libdirs_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("Doc.dig"), "<circuit/>").unwrap();
        let dirs = default_library_dirs(Some(&base.join("Doc.dig")));
        assert_eq!(dirs[0], base);
        assert_eq!(
            dirs.iter().filter(|d| **d == base).count(),
            1,
            "deduplicated"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn drag_items_carry_element_name_and_label() {
        let and = builtin_by_name("And").unwrap();
        let item = LibraryDragItem::builtin(and);
        assert_eq!(item.element_name, "And");
        assert_eq!(item.label, "And");

        let circuit = LibraryCircuit {
            element_name: "sub/Gate.dig".into(),
            display_name: "Gate".into(),
            path: PathBuf::from("Gate.dig"),
        };
        let item = LibraryDragItem::circuit(&circuit);
        assert_eq!(item.element_name, "sub/Gate.dig");
        assert_eq!(item.label, "Gate");
        assert_eq!(
            LibraryDragItem::new("Or", "Or"),
            LibraryDragItem {
                element_name: "Or".into(),
                label: "Or".into()
            }
        );
    }

    #[test]
    fn library_rows_have_icons_localized_names_and_short_tags() {
        for b in BUILTINS {
            let icon = element_icon(b.element_name);
            assert!(
                digital_ui::icon_svg(icon).is_some(),
                "missing icon {icon} for {}",
                b.element_name
            );
            let tag = short_element_name(b.element_name);
            assert!(
                tag.is_empty()
                    || tag
                        .chars()
                        .all(|c| c.is_ascii_uppercase() || c == '_' || c == '-'),
                "bad tag {tag} for {}",
                b.element_name
            );
            let zh = localized_element_name(Language::Zh, b.element_name, b.label);
            assert!(!zh.is_empty());
            assert_ne!(zh, format!("elem_{}", b.element_name));
        }
        assert_eq!(element_icon("And"), "elem.and");
        assert_eq!(element_icon("XOr"), "elem.xor");
        assert_eq!(short_element_name("And"), "AND");
        assert_eq!(short_element_name("NAnd"), "NAND");
        assert_eq!(short_element_name("XOr"), "XOR");
        assert_eq!(short_element_name("Not"), "NOT");
        assert_eq!(localized_element_name(Language::Zh, "And", "And"), "与门");
        assert_eq!(localized_element_name(Language::En, "And", "And"), "And");
        assert_eq!(
            localized_element_name(Language::Zh, "NoSuchElement", "Fallback"),
            "Fallback"
        );
    }
}
