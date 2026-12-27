//! Command catalogue, menu structure and keyboard shortcut mapping shared by
//! the menu bar, toolbar, command palette and key handling.
//!
//! Every user-visible label is an i18n key from `digital_ui::i18n`; nothing in
//! this module hard-codes display text. The catalogue is pure data so it can
//! be unit tested without a GPUI context.

use digital_ui::{Language, ThemeId, t};

/// All actions the shell can dispatch. Kept as a flat enum so menus, toolbar
/// buttons, shortcuts and the command palette all speak the same language.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CommandId {
    // File
    New,
    Open,
    Save,
    SaveAs,
    Export,
    ImportSvg,
    Close,
    Exit,
    // Edit
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    Duplicate,
    Delete,
    SelectAll,
    Find,
    // View
    ZoomIn,
    ZoomOut,
    Fit,
    ResetZoom,
    ShowGrid,
    ToggleLeftPanel,
    ToggleRightPanel,
    ViewSchematic,
    ViewWaveform,
    ViewTests,
    // Tools / canvas
    ToolSelect,
    ToolWire,
    ToolLabel,
    WireModeRect,
    WireModeDiag,
    Rotate,
    FlipWire,
    SplitWire,
    PlaceTunnel,
    PipetteCopy,
    PipetteReplace,
    ProgramElement,
    // Simulation
    Run,
    Stop,
    Step,
    ResetSim,
    ClockStep,
    RunToBreak,
    RunMicro,
    FastForward,
    ToggleBreakpoint,
    DataTable,
    DataGraph,
    // New-UI surfaces
    CommandPalette,
    Settings,
    Shortcuts,
    About,
    SwitchLanguage,
    // Feature views
    FsmEditor,
    HdlExport,
    Toolchain,
    TruthTable,
    DataEditor,
    Attributes,
    PluginManager,
    HelpCenter,
    CheckUpdate,
    RemoteControl,
    // Round 7: remaining gaps
    RestoreFuses,
    InsertAsNew,
    CircuitProps,
    AtfExport,
    // Round 4: remaining GUI gaps
    NewWindow,
    DemoMode,
    ToggleLock,
    RunTests,
    TestRunner,
    TestEditor,
    ExpressionDialog,
    CustomShape,
    GenericArgs,
    Peripherals,
    Tutorial,
    Analysis,
    Statistics,
    NumberingWizard,
    LabelPins,
    AddPrefix,
    RemovePrefix,
    RemovePinNumbers,
    OrderMeasurements,
    // Theme choices
    ThemeSystem,
    ThemeClearLight,
    ThemeClearDark,
    ThemeFrostLight,
    ThemeFrostDark,
    ThemeInkline,
    ThemeGraphite,
    ThemeBlueprint,
    ThemePhosphor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandGroup {
    File,
    Edit,
    View,
    Tools,
    Simulation,
    Theme,
}

impl CommandId {
    /// Commands listed in the `Ctrl+K` palette, in display order.
    pub const PALETTE_ORDER: &'static [CommandId] = &[
        CommandId::New,
        CommandId::Open,
        CommandId::Save,
        CommandId::SaveAs,
        CommandId::Export,
        CommandId::ImportSvg,
        CommandId::Settings,
        CommandId::CommandPalette,
        CommandId::Undo,
        CommandId::Redo,
        CommandId::Cut,
        CommandId::Copy,
        CommandId::Paste,
        CommandId::Duplicate,
        CommandId::Delete,
        CommandId::SelectAll,
        CommandId::Find,
        CommandId::ZoomIn,
        CommandId::ZoomOut,
        CommandId::Fit,
        CommandId::ResetZoom,
        CommandId::ShowGrid,
        CommandId::ToggleLeftPanel,
        CommandId::ToggleRightPanel,
        CommandId::ToolSelect,
        CommandId::ToolWire,
        CommandId::ToolLabel,
        CommandId::Run,
        CommandId::Stop,
        CommandId::Step,
        CommandId::ResetSim,
        CommandId::ClockStep,
        CommandId::RunToBreak,
        CommandId::RunMicro,
        CommandId::FastForward,
        CommandId::ToggleBreakpoint,
        CommandId::DataTable,
        CommandId::DataGraph,
        CommandId::ViewSchematic,
        CommandId::ViewWaveform,
        CommandId::ViewTests,
        CommandId::SwitchLanguage,
        CommandId::FsmEditor,
        CommandId::HdlExport,
        CommandId::Toolchain,
        CommandId::TruthTable,
        CommandId::Analysis,
        CommandId::Statistics,
        CommandId::DataEditor,
        CommandId::Attributes,
        CommandId::PluginManager,
        CommandId::HelpCenter,
        CommandId::CheckUpdate,
        CommandId::RemoteControl,
        CommandId::NewWindow,
        CommandId::DemoMode,
        CommandId::ToggleLock,
        CommandId::RunTests,
        CommandId::TestRunner,
        CommandId::TestEditor,
        CommandId::ExpressionDialog,
        CommandId::CustomShape,
        CommandId::GenericArgs,
        CommandId::Peripherals,
        CommandId::Tutorial,
        CommandId::NumberingWizard,
        CommandId::LabelPins,
        CommandId::AddPrefix,
        CommandId::RemovePrefix,
        CommandId::RemovePinNumbers,
        CommandId::OrderMeasurements,
        CommandId::RestoreFuses,
        CommandId::InsertAsNew,
        CommandId::CircuitProps,
        CommandId::AtfExport,
        CommandId::Shortcuts,
        CommandId::About,
        CommandId::ThemeSystem,
        CommandId::ThemeClearLight,
        CommandId::ThemeClearDark,
        CommandId::ThemeFrostLight,
        CommandId::ThemeFrostDark,
        CommandId::ThemeInkline,
        CommandId::ThemeGraphite,
        CommandId::ThemeBlueprint,
        CommandId::ThemePhosphor,
    ];

    pub fn group(self) -> CommandGroup {
        use CommandId::*;
        match self {
            New | Open | Save | SaveAs | Export | ImportSvg | Close | Exit | NewWindow => {
                CommandGroup::File
            }
            Undo | Redo | Cut | Copy | Paste | Duplicate | Delete | SelectAll | Find
            | InsertAsNew | CircuitProps => CommandGroup::Edit,
            ZoomIn | ZoomOut | Fit | ResetZoom | ShowGrid | ToggleLeftPanel | ToggleRightPanel
            | ViewSchematic | ViewWaveform | ViewTests | DemoMode | RunTests | TestRunner
            | DataTable | DataGraph => CommandGroup::View,
            ToolSelect | ToolWire | ToolLabel | WireModeRect | WireModeDiag | Rotate | FlipWire
            | SplitWire | PlaceTunnel | PipetteCopy | PipetteReplace | ProgramElement
            | ToggleLock | TestEditor | ExpressionDialog | CustomShape | GenericArgs
            | Peripherals | NumberingWizard | LabelPins | AddPrefix | RemovePrefix
            | RemovePinNumbers | OrderMeasurements | Toolchain | RestoreFuses | AtfExport => {
                CommandGroup::Tools
            }
            Run | Stop | Step | ResetSim | ClockStep | RunToBreak | RunMicro | FastForward
            | ToggleBreakpoint => CommandGroup::Simulation,
            CommandPalette | Settings | Shortcuts | About | SwitchLanguage | FsmEditor
            | HdlExport | TruthTable | DataEditor | Attributes | PluginManager | HelpCenter
            | CheckUpdate | RemoteControl | Tutorial | Analysis | Statistics => CommandGroup::View,
            ThemeSystem | ThemeClearLight | ThemeClearDark | ThemeFrostLight | ThemeFrostDark
            | ThemeInkline | ThemeGraphite | ThemeBlueprint | ThemePhosphor => CommandGroup::Theme,
        }
    }

    /// i18n key of the command label (all keys already exist in `digital-ui`).
    pub fn label_key(self) -> &'static str {
        use CommandId::*;
        match self {
            New => "cmd.new",
            Open => "cmd.open",
            Save => "cmd.save",
            SaveAs => "cmd.save_as",
            Export => "cmd.export",
            ImportSvg => "cmd.import_svg",
            Close => "menu.close",
            Exit => "menu.exit",
            Undo => "cmd.undo",
            Redo => "cmd.redo",
            Cut => "menu.cut",
            Copy => "menu.copy",
            Paste => "menu.paste",
            Duplicate => "menu.duplicate",
            Delete => "cmd.delete",
            SelectAll => "cmd.select_all",
            Find => "menu.find",
            ZoomIn => "menu.zoom_in",
            ZoomOut => "menu.zoom_out",
            Fit => "cmd.fit",
            ResetZoom => "menu.reset_zoom",
            ShowGrid => "menu.show_grid",
            ToggleLeftPanel => "cmd.toggle_left",
            ToggleRightPanel => "cmd.toggle_right",
            ViewSchematic => "toolbar.schematic",
            ViewWaveform => "toolbar.waveform",
            ViewTests => "toolbar.tests",
            ToolSelect => "cmd.select",
            ToolWire => "cmd.wire",
            ToolLabel => "toolbar.label",
            WireModeRect => "canvas.wire_mode_rect",
            WireModeDiag => "canvas.wire_mode_diag",
            Rotate => "canvas.rotate",
            FlipWire => "canvas.flip_wire",
            SplitWire => "canvas.split_wire",
            PlaceTunnel => "canvas.place_tunnel",
            PipetteCopy => "canvas.pipette_copy",
            PipetteReplace => "canvas.pipette_replace",
            ProgramElement => "canvas.program",
            Run => "cmd.run",
            Stop => "cmd.stop",
            Step => "cmd.step",
            ResetSim => "cmd.reset",
            ClockStep => "cmd.clock",
            RunToBreak => "cmd.run_to_break",
            RunMicro => "cmd.run_micro",
            FastForward => "cmd.fast_forward",
            ToggleBreakpoint => "cmd.toggle_breakpoint",
            DataTable => "data_table.title",
            DataGraph => "graph.title",
            CommandPalette => "cmd.palette",
            Settings => "cmd.settings",
            Shortcuts => "cmd.shortcuts",
            About => "cmd.about",
            SwitchLanguage => "cmd.language",
            FsmEditor => "cmd.fsm",
            HdlExport => "cmd.hdl",
            Toolchain => "cmd.toolchain",
            TruthTable => "cmd.truth_table",
            DataEditor => "cmd.data_editor",
            Attributes => "cmd.attributes",
            PluginManager => "cmd.plugins",
            HelpCenter => "cmd.help_center",
            CheckUpdate => "cmd.check_update",
            RemoteControl => "cmd.remote",
            NewWindow => "cmd.new_window",
            DemoMode => "cmd.demo_mode",
            ToggleLock => "cmd.lock",
            RunTests => "cmd.run_tests",
            TestRunner => "cmd.test_runner",
            TestEditor => "cmd.test_editor",
            ExpressionDialog => "cmd.expression",
            CustomShape => "cmd.custom_shape",
            GenericArgs => "cmd.generic_args",
            Peripherals => "cmd.peripherals",
            Tutorial => "cmd.tutorial",
            Analysis => "analysis.title",
            Statistics => "stats.title",
            NumberingWizard => "cmd.numbering",
            LabelPins => "cmd.label_pins",
            AddPrefix => "cmd.add_prefix",
            RemovePrefix => "cmd.remove_prefix",
            RemovePinNumbers => "cmd.remove_pin_numbers",
            OrderMeasurements => "cmd.order_measurements",
            RestoreFuses => "cmd.restore_fuses",
            InsertAsNew => "cmd.insert_as_new",
            CircuitProps => "cmd.circuit_props",
            AtfExport => "cmd.atf_export",
            ThemeSystem => "settings.theme_system",
            ThemeClearLight => "theme.clear_light",
            ThemeClearDark => "theme.clear_dark",
            ThemeFrostLight => "theme.frost_light",
            ThemeFrostDark => "theme.frost_dark",
            ThemeInkline => "theme.inkline",
            ThemeGraphite => "theme.graphite",
            ThemeBlueprint => "theme.blueprint",
            ThemePhosphor => "theme.phosphor",
        }
    }

    pub fn label(self, lang: Language) -> &'static str {
        t(lang, self.label_key())
    }

    /// Extra search terms for the palette (English element/tool names and
    /// synonyms); typed ASCII queries should match even in Chinese UI.
    pub fn keywords(self) -> &'static str {
        use CommandId::*;
        match self {
            New => "new circuit file",
            Open => "open file dig",
            Save => "save write",
            SaveAs => "save as",
            Export => "export svg png zip gif image",
            ImportSvg => "import svg custom shape",
            Close => "close tab",
            Exit => "exit quit",
            Undo => "undo",
            Redo => "redo",
            Cut => "cut",
            Copy => "copy",
            Paste => "paste",
            Duplicate => "duplicate clone",
            Delete => "delete remove",
            SelectAll => "select all",
            Find => "find search",
            ZoomIn => "zoom in enlarge",
            ZoomOut => "zoom out shrink",
            Fit => "fit window maximize f1",
            ResetZoom => "actual size 100% reset zoom",
            ShowGrid => "grid dots show grid",
            ToggleLeftPanel => "library panel left components",
            ToggleRightPanel => "inspector panel right properties",
            ViewSchematic => "schematic circuit view",
            ViewWaveform => "waveform scope graph",
            ViewTests => "tests testcases vectors",
            ToolSelect => "select pointer tool",
            ToolWire => "wire connect tool",
            ToolLabel => "label text annotate",
            WireModeRect => "wire rect orthogonal",
            WireModeDiag => "wire diagonal",
            Rotate => "rotate r",
            FlipWire => "flip wire corner",
            SplitWire => "split wire s",
            PlaceTunnel => "tunnel t",
            PipetteCopy => "pipette copy q",
            PipetteReplace => "pipette replace ctrl q",
            ProgramElement => "program fuse switch p",
            Run => "run start simulation space",
            Stop => "stop simulation space",
            Step => "step micro v",
            ResetSim => "reset simulation",
            ClockStep => "clock step c",
            RunToBreak => "run to break breakpoint b",
            RunMicro => "run micro gate step g",
            FastForward => "fast forward breakpoint f7",
            ToggleBreakpoint => "toggle breakpoint debug",
            DataTable => "data table measurement value table f6",
            DataGraph => "data graph measurement scope waveform",
            CommandPalette => "command palette ctrl k",
            Settings => "settings preferences ctrl comma",
            Shortcuts => "shortcuts keys help",
            About => "about version license",
            SwitchLanguage => "language english chinese",
            FsmEditor => "fsm state machine editor automaton",
            HdlExport => "hdl vhdl verilog export generate",
            Toolchain => "toolchain ghdl iverilog hdl config",
            TruthTable => "truth table karnaugh kmap minimize expression",
            DataEditor => "data editor rom ram eeprom hex memory",
            Attributes => "attributes properties element edit",
            PluginManager => "plugins wasm extensions manager",
            HelpCenter => "help documentation manual guide",
            CheckUpdate => "update check release version",
            RemoteControl => "remote control tcp server port 41114",
            NewWindow => "new window open window",
            DemoMode => "demo presentation mode fullscreen f4",
            ToggleLock => "lock locked read-only protect",
            RunTests => "run tests testcases f8",
            TestRunner => "run all tests test runner directory f11",
            TestEditor => "test editor testcase vectors edit",
            ExpressionDialog => "expression boolean formula parse",
            CustomShape => "custom shape symbol editor draw",
            GenericArgs => "generic args parameters circuit",
            Peripherals => "peripherals terminal keyboard vga led matrix telnet midi probe",
            Tutorial => "tutorial guide walkthrough learn",
            Analysis => "analysis speed test max path dependency cycle timing",
            Statistics => "statistics stats components count",
            NumberingWizard => "numbering wizard pin numbers",
            LabelPins => "label pins names",
            AddPrefix => "add prefix label",
            RemovePrefix => "remove prefix label",
            RemovePinNumbers => "remove pin numbers",
            OrderMeasurements => "order measurements probe columns",
            RestoreFuses => "restore all fuses reset fuse blown",
            InsertAsNew => "paste as new window insert as new clipboard",
            CircuitProps => "circuit properties attributes shape type rom preload",
            AtfExport => "atf150x cupl chn pl tt2 fitter atmisp export pld",
            ThemeSystem => "theme system auto",
            ThemeClearLight => "theme clear light blue glass",
            ThemeClearDark => "theme clear dark blue glass",
            ThemeFrostLight => "theme frost light acrylic glass",
            ThemeFrostDark => "theme frost dark acrylic glass",
            ThemeInkline => "theme inkline paper light",
            ThemeGraphite => "theme graphite dark",
            ThemeBlueprint => "theme blueprint blue light",
            ThemePhosphor => "theme phosphor green dark",
        }
    }

    /// Shortcut label shown at the right edge of palette rows and menus.
    pub fn shortcut_label(self) -> &'static str {
        use CommandId::*;
        match self {
            New => "Ctrl+N",
            Open => "Ctrl+O",
            Save => "Ctrl+S",
            SaveAs => "Ctrl+Shift+S",
            Close => "Ctrl+W",
            Undo => "Ctrl+Z",
            Redo => "Ctrl+Y",
            Cut => "Ctrl+X",
            Copy => "Ctrl+C",
            Paste => "Ctrl+V",
            Duplicate => "Ctrl+D",
            Delete => "Del",
            SelectAll => "Ctrl+A",
            Find => "Ctrl+F",
            ZoomIn => "Ctrl++",
            ZoomOut => "Ctrl+-",
            Fit => "F1",
            ShowGrid => "",
            ToolSelect => "",
            ToolWire => "",
            ToolLabel => "",
            PlaceTunnel => "T",
            PipetteCopy => "Q",
            PipetteReplace => "Ctrl+Q",
            ProgramElement => "P",
            Run => "Space",
            Stop => "Space",
            Step => "V",
            ResetSim => "",
            ClockStep => "C",
            RunToBreak => "B",
            RunMicro => "G",
            FastForward => "F7",
            DataTable => "F6",
            CommandPalette => "Ctrl+K",
            Settings => "Ctrl+,",
            DemoMode => "F4",
            ToggleLeftPanel => "F5",
            DataEditor => "",
            RunTests => "F8",
            TruthTable => "F9",
            TestRunner => "F11",
            SwitchLanguage => "",
            _ => "",
        }
    }
}

/// One row in a dropdown menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuEntry {
    Item(CommandId),
    Separator,
}

/// Top-level menus in the custom titlebar (label keys + entries).
#[derive(Clone, Copy, Debug)]
pub struct MenuDef {
    pub label_key: &'static str,
    pub entries: &'static [MenuEntry],
}

use CommandId as C;
use MenuEntry::{Item as I, Separator as S};

pub const MENUS: &[MenuDef] = &[
    MenuDef {
        label_key: "menu.file",
        entries: &[
            I(C::New),
            I(C::Open),
            S,
            I(C::Save),
            I(C::SaveAs),
            S,
            I(C::Export),
            I(C::ImportSvg),
            S,
            I(C::Close),
            S,
            I(C::NewWindow),
            I(C::Exit),
        ],
    },
    MenuDef {
        label_key: "menu.edit",
        entries: &[
            I(C::Undo),
            I(C::Redo),
            S,
            I(C::Cut),
            I(C::Copy),
            I(C::Paste),
            I(C::InsertAsNew),
            I(C::Duplicate),
            I(C::Delete),
            S,
            I(C::SelectAll),
            I(C::Find),
            S,
            I(C::CircuitProps),
            I(C::Settings),
        ],
    },
    MenuDef {
        label_key: "menu.view",
        entries: &[
            I(C::ZoomIn),
            I(C::ZoomOut),
            I(C::Fit),
            I(C::ResetZoom),
            S,
            I(C::ShowGrid),
            I(C::ToggleLeftPanel),
            I(C::ToggleRightPanel),
            S,
            I(C::ViewSchematic),
            I(C::ViewWaveform),
            I(C::ViewTests),
            S,
            I(C::RunTests),
            I(C::TestRunner),
            I(C::DemoMode),
            I(C::ToggleLock),
            S,
            I(C::CommandPalette),
        ],
    },
    MenuDef {
        label_key: "menu.simulation",
        entries: &[
            I(C::Run),
            I(C::Stop),
            I(C::Step),
            I(C::ResetSim),
            I(C::ClockStep),
            S,
            I(C::RunMicro),
            I(C::RunToBreak),
            I(C::FastForward),
            I(C::ToggleBreakpoint),
            S,
            I(C::DataTable),
            I(C::DataGraph),
            S,
            I(C::RestoreFuses),
        ],
    },
    MenuDef {
        label_key: "menu.tools",
        entries: &[
            I(C::ToolSelect),
            I(C::ToolWire),
            I(C::ToolLabel),
            S,
            I(C::PlaceTunnel),
            I(C::PipetteCopy),
            I(C::PipetteReplace),
            I(C::ProgramElement),
            S,
            I(C::FsmEditor),
            I(C::TruthTable),
            I(C::Analysis),
            I(C::Statistics),
            I(C::HdlExport),
            I(C::AtfExport),
            I(C::Toolchain),
            I(C::DataEditor),
            I(C::Attributes),
            I(C::PluginManager),
            S,
            I(C::ExpressionDialog),
            I(C::CustomShape),
            I(C::GenericArgs),
            I(C::TestEditor),
            I(C::Peripherals),
            S,
            I(C::NumberingWizard),
            I(C::LabelPins),
            I(C::AddPrefix),
            I(C::RemovePrefix),
            I(C::RemovePinNumbers),
            I(C::OrderMeasurements),
            S,
            I(C::Settings),
        ],
    },
    MenuDef {
        label_key: "menu.settings",
        entries: &[],
    },
    MenuDef {
        label_key: "menu.help",
        entries: &[
            I(C::HelpCenter),
            I(C::Tutorial),
            I(C::Shortcuts),
            S,
            I(C::CheckUpdate),
            I(C::RemoteControl),
            I(C::About),
        ],
    },
];

/// Which control has keyboard focus; single-letter canvas shortcuts must not
/// fire while a text field is being edited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FocusContext {
    Canvas,
    TextInput,
    Other,
}

/// Pure mapping from a key stroke description to a command, so the shortcut
/// contract can be tested without a window. `key` uses GPUI names (`"z"`,
/// `"escape"`, `"delete"`, `"up"`, `"space"`, `"+"`, `"num_add"`, ...).
pub fn shortcut_command(
    key: &str,
    ctrl: bool,
    shift: bool,
    alt: bool,
    focus: FocusContext,
) -> Option<CommandId> {
    let key = key.to_ascii_lowercase();
    if alt {
        return None;
    }
    if ctrl {
        // Global Ctrl chords also work while a text input is focused.
        let cmd = match key.as_str() {
            "n" => C::New,
            "o" => C::Open,
            "s" if shift => C::SaveAs,
            "s" => C::Save,
            "w" => C::Close,
            "z" if shift => C::Redo,
            "z" => C::Undo,
            "y" => C::Redo,
            "," => C::Settings,
            "k" if focus != FocusContext::TextInput => C::CommandPalette,
            "=" | "+" | "add" | "num_add" => C::ZoomIn,
            "-" | "subtract" | "num_subtract" => C::ZoomOut,
            _ => {
                if focus == FocusContext::Canvas {
                    match key.as_str() {
                        "a" => C::SelectAll,
                        "c" => C::Copy,
                        "x" => C::Cut,
                        "v" => C::Paste,
                        "d" => C::Duplicate,
                        "f" => C::Find,
                        "q" => C::PipetteReplace,
                        _ => return None,
                    }
                } else {
                    return None;
                }
            }
        };
        // Ctrl+C/X/V/A/Z/Y belong to the text field while editing. Undo/redo
        // stay global in the root handler (matching the old spike), but the
        // pure mapping keeps text-editing chords for the text widget.
        if focus == FocusContext::TextInput
            && matches!(key.as_str(), "a" | "c" | "x" | "v" | "z" | "y")
            && !matches!(key.as_str(), "s" | "n" | "o" | ",")
        {
            return None;
        }
        return Some(cmd);
    }
    // Function keys / global single keys (not while typing).
    match key.as_str() {
        "f1" => return Some(C::Fit),
        "f4" if focus != FocusContext::TextInput => return Some(C::DemoMode),
        "f5" if focus != FocusContext::TextInput => return Some(C::ToggleLeftPanel),
        "f6" if focus != FocusContext::TextInput => return Some(C::DataTable),
        "f7" if focus != FocusContext::TextInput => return Some(C::FastForward),
        "f8" if focus != FocusContext::TextInput => return Some(C::RunTests),
        "f9" if focus != FocusContext::TextInput => return Some(C::TruthTable),
        "f11" if focus != FocusContext::TextInput => return Some(C::TestRunner),
        "f4" | "f5" | "f6" | "f7" | "f8" | "f9" | "f11" => return None,
        "escape" if focus == FocusContext::TextInput => return None,
        _ => {}
    }
    if focus != FocusContext::Canvas {
        return None;
    }
    let cmd = match key.as_str() {
        "escape" => return None, // canvas handles Esc itself (cancel drag first)
        "delete" | "backspace" => C::Delete,
        "space" => return None, // toggles run/stop depending on sim state
        "r" => C::Rotate,
        "f" => C::FlipWire,
        "s" => C::SplitWire,
        "d" => C::WireModeDiag,
        "t" => C::PlaceTunnel,
        "q" => C::PipetteCopy,
        "p" => C::ProgramElement,
        "c" => C::ClockStep,
        "v" => C::Step,
        "g" => C::RunMicro,
        "b" => C::RunToBreak,
        "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => return None,
        _ => return None,
    };
    Some(cmd)
}

/// Fuzzy subsequence match used by the command palette and library search.
/// Returns a score (higher is better) or `None` when the query does not match.
/// Matching is case-insensitive and works on spaces/`-` separated tokens.
pub fn fuzzy_score(query: &str, text: &str) -> Option<i32> {
    let q: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(|c| c.to_lowercase())
        .collect();
    if q.is_empty() {
        return Some(0);
    }
    let t: Vec<char> = text.chars().flat_map(|c| c.to_lowercase()).collect();
    let mut ti = 0usize;
    let mut score = 0i32;
    let mut last_match: Option<usize> = None;
    for &qc in &q {
        let mut found = None;
        while ti < t.len() {
            if t[ti] == qc {
                found = Some(ti);
                break;
            }
            ti += 1;
        }
        let idx = found?;
        // Consecutive matches score higher; matches at word starts get a bonus.
        if let Some(last) = last_match
            && idx == last + 1
        {
            score += 6;
        }
        if idx == 0
            || matches!(
                t.get(idx.wrapping_sub(1)),
                Some(' ' | '-' | '_' | '.' | '/')
            )
        {
            score += 8;
        }
        score += 1;
        last_match = Some(idx);
        ti = idx + 1;
    }
    Some(score)
}

/// One palette row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaletteItem {
    pub id: CommandId,
    pub label: String,
    pub hint: String,
    pub group: CommandGroup,
    pub score: i32,
}

/// Ranks commands for the palette against `query` (matching localized label,
/// English label and keywords).
pub fn palette_commands(lang: Language, query: &str) -> Vec<PaletteItem> {
    let mut out = Vec::new();
    for &id in CommandId::PALETTE_ORDER {
        let label_zh = id.label(Language::Zh);
        let label_en = id.label(Language::En);
        let kw = id.keywords();
        let mut best: Option<i32> = None;
        let trimmed = query.trim();
        for text in [label_zh, label_en, kw] {
            if let Some(s) = fuzzy_score(query, text) {
                let penalty = if text == label_en { 2 } else { 0 };
                let exact_bonus = if !trimmed.is_empty() && text.eq_ignore_ascii_case(trimmed) {
                    30
                } else {
                    0
                };
                let prefix_bonus = if !trimmed.is_empty()
                    && text
                        .to_ascii_lowercase()
                        .starts_with(&trimmed.to_ascii_lowercase())
                {
                    12
                } else {
                    0
                };
                let s = s - penalty + exact_bonus + prefix_bonus;
                best = Some(best.map_or(s, |b| b.max(s)));
            }
        }
        if let Some(score) = best {
            let label = id.label(lang).to_string();
            let hint = id.shortcut_label().to_string();
            out.push(PaletteItem {
                id,
                label,
                hint,
                group: id.group(),
                score,
            });
        }
    }
    // Stable sort by descending score; ties keep catalogue order.
    out.sort_by_key(|a| std::cmp::Reverse(a.score));
    out
}

/// Theme commands in the order shown in the theme switcher.
pub fn theme_commands() -> Vec<(CommandId, Option<ThemeId>)> {
    vec![
        (C::ThemeSystem, None),
        (C::ThemeClearLight, Some(ThemeId::ClearLight)),
        (C::ThemeClearDark, Some(ThemeId::ClearDark)),
        (C::ThemeFrostLight, Some(ThemeId::FrostLight)),
        (C::ThemeFrostDark, Some(ThemeId::FrostDark)),
        (C::ThemeInkline, Some(ThemeId::Inkline)),
        (C::ThemeGraphite, Some(ThemeId::Graphite)),
        (C::ThemeBlueprint, Some(ThemeId::Blueprint)),
        (C::ThemePhosphor, Some(ThemeId::Phosphor)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_palette_command_has_existing_i18n_keys() {
        let known: Vec<&str> = digital_ui::STRINGS.iter().map(|(k, _, _)| *k).collect();
        for &id in CommandId::PALETTE_ORDER {
            assert!(
                known.contains(&id.label_key()),
                "missing i18n key {} for {:?}",
                id.label_key(),
                id
            );
        }
        for menu in MENUS {
            assert!(known.contains(&menu.label_key));
            for e in menu.entries {
                if let MenuEntry::Item(id) = e {
                    assert!(known.contains(&id.label_key()), "{id:?}");
                }
            }
        }
    }

    #[test]
    fn palette_order_has_no_duplicates() {
        let mut seen = std::collections::BTreeSet::new();
        for &id in CommandId::PALETTE_ORDER {
            assert!(seen.insert(id), "duplicate palette command {id:?}");
        }
    }

    #[test]
    fn test_runner_keywords_match_palette_phrase() {
        let kw = CommandId::TestRunner.keywords();
        assert!(kw.contains("test runner"));
        assert!(kw.contains("f11"));
    }

    #[test]
    fn shortcut_mapping_global_and_canvas_scopes() {
        use FocusContext::*;
        assert_eq!(
            shortcut_command("s", true, false, false, TextInput),
            Some(C::Save)
        );
        assert_eq!(
            shortcut_command("s", true, true, false, Canvas),
            Some(C::SaveAs)
        );
        assert_eq!(
            shortcut_command(",", true, false, false, Canvas),
            Some(C::Settings)
        );
        assert_eq!(
            shortcut_command("k", true, false, false, TextInput),
            None,
            "Ctrl+K belongs to the text field while editing"
        );
        assert_eq!(
            shortcut_command("k", true, false, false, Canvas),
            Some(C::CommandPalette)
        );
        assert_eq!(
            shortcut_command("r", false, false, false, Canvas),
            Some(C::Rotate)
        );
        assert_eq!(shortcut_command("r", false, false, false, TextInput), None);
        assert_eq!(
            shortcut_command("f1", false, false, false, Other),
            Some(C::Fit)
        );
        assert_eq!(
            shortcut_command("delete", false, false, false, Canvas),
            Some(C::Delete)
        );
        assert_eq!(
            shortcut_command("z", true, false, false, TextInput),
            None,
            "text fields own Ctrl+Z"
        );
    }

    #[test]
    fn fuzzy_matching_prefers_word_starts_and_subsequences() {
        assert!(fuzzy_score("74hc16", "74HC161").is_some());
        assert!(fuzzy_score("undo", "Undo").is_some());
        assert!(fuzzy_score("xyz", "Undo").is_none());
        let a = fuzzy_score("zoom", "Zoom In").unwrap();
        let b = fuzzy_score("zoom", "actual size 100% reset zoom").unwrap();
        assert!(a > b, "word-start match should outrank late substring");
        let hits = palette_commands(Language::Zh, "undo");
        assert_eq!(hits[0].id, CommandId::Undo);
        let empty = palette_commands(Language::En, "");
        assert_eq!(empty.len(), CommandId::PALETTE_ORDER.len());
    }

    #[test]
    fn theme_switcher_lists_system_and_all_themes() {
        let list = theme_commands();
        assert_eq!(list.len(), 1 + ThemeId::ALL.len());
        assert_eq!(list[0].1, None);
        let ids: Vec<ThemeId> = list.iter().filter_map(|(_, t)| *t).collect();
        assert_eq!(ids, ThemeId::ALL.to_vec());
    }
}
