//! Chinese-first internationalization.
//!
//! Two layers live here:
//!
//! * `STRINGS` — the new-UI keys (Chinese source + English, `Language::Zh/En`)
//!   used by the GPUI shell. `t(lang, key)` keeps its original signature.
//! * The migrated 7-language table (`en/de/es/fr/it/pt/zh`, 1634 keys from the
//!   original `lang_*.xml`, with the 19 missing zh keys completed per D-01),
//!   embedded as a compact binary blob (`i18n_data/lang.bin`) and exposed via
//!   `LangCode`, `t_lang(code, key)` and `t_lang_fmt(code, key, args)`.
//!
//! `scripts/check_i18n.py` and `scripts/check_lang.py` verify key parity,
//! placeholders and call sites. View code must not hard-code UI text.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    Zh,
    En,
}

impl Language {
    pub const ALL: [Language; 2] = [Language::Zh, Language::En];

    pub fn as_id(self) -> &'static str {
        match self {
            Language::Zh => "zh",
            Language::En => "en",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "zh" => Some(Language::Zh),
            "en" => Some(Language::En),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Language::Zh => "简体中文",
            Language::En => "English",
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            Language::Zh => Language::En,
            Language::En => Language::Zh,
        }
    }

    /// Bridges the legacy two-language UI enum to the 7-language table.
    pub fn lang_code(self) -> LangCode {
        match self {
            Language::Zh => LangCode::Zh,
            Language::En => LangCode::En,
        }
    }
}

/// The seven languages shipped with Digital (`lang_*.xml`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LangCode {
    En,
    De,
    Es,
    Fr,
    It,
    Pt,
    #[default]
    Zh,
}

impl LangCode {
    /// UI order: Chinese first, then English, then the other five.
    pub const ALL: [LangCode; 7] = [
        LangCode::Zh,
        LangCode::En,
        LangCode::De,
        LangCode::Es,
        LangCode::Fr,
        LangCode::It,
        LangCode::Pt,
    ];

    /// Order of the language tables inside `i18n_data/lang.bin` (en baseline
    /// first so fallback is table 0).
    const TABLE_ORDER: [LangCode; 7] = [
        LangCode::En,
        LangCode::De,
        LangCode::Es,
        LangCode::Fr,
        LangCode::It,
        LangCode::Pt,
        LangCode::Zh,
    ];

    pub fn as_id(self) -> &'static str {
        match self {
            LangCode::En => "en",
            LangCode::De => "de",
            LangCode::Es => "es",
            LangCode::Fr => "fr",
            LangCode::It => "it",
            LangCode::Pt => "pt",
            LangCode::Zh => "zh",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        match id.trim().to_ascii_lowercase().as_str() {
            "en" => Some(LangCode::En),
            "de" => Some(LangCode::De),
            "es" => Some(LangCode::Es),
            "fr" => Some(LangCode::Fr),
            "it" => Some(LangCode::It),
            "pt" => Some(LangCode::Pt),
            "zh" => Some(LangCode::Zh),
            _ => None,
        }
    }

    /// Resolves a locale tag such as `zh_CN.UTF-8`, `de-DE` or `pt_BR`.
    pub fn from_locale(locale: &str) -> Option<Self> {
        let base = locale
            .split(['.', '@'])
            .next()
            .unwrap_or(locale)
            .split(['-', '_'])
            .next()
            .unwrap_or(locale);
        LangCode::from_id(base)
    }

    /// `DIGITAL_LANG` > `LC_ALL` > `LC_MESSAGES` > `LANG` > Chinese-first
    /// default. CLI `--lang` is handled by the CLI layer before this.
    pub fn from_env() -> Self {
        for var in ["DIGITAL_LANG", "LC_ALL", "LC_MESSAGES", "LANG"] {
            if let Ok(value) = std::env::var(var)
                && let Some(code) = LangCode::from_locale(&value)
            {
                return code;
            }
        }
        LangCode::default()
    }

    /// Native display name.
    pub fn name(self) -> &'static str {
        match self {
            LangCode::En => "English",
            LangCode::De => "Deutsch",
            LangCode::Es => "Español",
            LangCode::Fr => "Français",
            LangCode::It => "Italiano",
            LangCode::Pt => "Português",
            LangCode::Zh => "简体中文",
        }
    }

    /// English display name (for language pickers in non-native locales).
    pub fn english_name(self) -> &'static str {
        match self {
            LangCode::En => "English",
            LangCode::De => "German",
            LangCode::Es => "Spanish",
            LangCode::Fr => "French",
            LangCode::It => "Italian",
            LangCode::Pt => "Portuguese",
            LangCode::Zh => "Chinese (Simplified)",
        }
    }

    pub fn fallback(self) -> LangCode {
        LangCode::En
    }

    fn table_index(self) -> usize {
        Self::TABLE_ORDER
            .iter()
            .position(|&c| c == self)
            .unwrap_or(0)
    }

    /// Legacy two-language view (`Some` only for zh/en).
    pub fn to_language(self) -> Option<Language> {
        match self {
            LangCode::Zh => Some(Language::Zh),
            LangCode::En => Some(Language::En),
            _ => None,
        }
    }

    /// Looks up `key` in this language (falling back to English, then to the
    /// new-UI `STRINGS` table, then to the key itself).
    pub fn t(self, key: &str) -> &str {
        t_lang(self, key)
    }

    /// Like [`LangCode::t`] but substitutes `{0}`, `{1}`, … placeholders.
    pub fn t_fmt(self, key: &str, args: &[&str]) -> String {
        t_lang_fmt(self, key, args)
    }
}

/// `(key, zh, en)`. Keep keys grouped by module prefix.
pub const STRINGS: &[(&str, &str, &str)] = &[
    // App / brand
    ("app.title", "Digital-RS", "Digital-RS"),
    (
        "app.subtitle",
        "逻辑电路设计与仿真",
        "Logic design & simulation",
    ),
    // Menus
    ("menu.file", "文件", "File"),
    ("menu.edit", "编辑", "Edit"),
    ("menu.view", "视图", "View"),
    ("menu.simulation", "仿真", "Simulation"),
    ("menu.tools", "工具", "Tools"),
    ("menu.help", "帮助", "Help"),
    ("menu.new", "新建", "New"),
    ("menu.open", "打开…", "Open…"),
    ("menu.save", "保存", "Save"),
    ("menu.save_as", "另存为…", "Save As…"),
    ("menu.close", "关闭", "Close"),
    ("menu.exit", "退出", "Exit"),
    ("menu.undo", "撤销", "Undo"),
    ("menu.redo", "重做", "Redo"),
    ("menu.cut", "剪切", "Cut"),
    ("menu.copy", "复制", "Copy"),
    ("menu.paste", "粘贴", "Paste"),
    ("menu.duplicate", "创建副本", "Duplicate"),
    ("menu.delete", "删除", "Delete"),
    ("menu.select_all", "全选", "Select All"),
    ("menu.find", "查找", "Find"),
    ("menu.settings", "设置", "Settings"),
    ("menu.zoom_in", "放大", "Zoom In"),
    ("menu.zoom_out", "缩小", "Zoom Out"),
    ("menu.fit", "适应窗口", "Fit to Window"),
    ("menu.reset_zoom", "实际大小", "Actual Size"),
    ("menu.show_grid", "显示网格", "Show Grid"),
    ("menu.toggle_left", "元件库", "Component Library"),
    ("menu.toggle_right", "检查器", "Inspector"),
    ("menu.run", "启动仿真", "Start Simulation"),
    ("menu.stop", "停止仿真", "Stop Simulation"),
    ("menu.step", "单步", "Step"),
    ("menu.reset_sim", "复位", "Reset"),
    ("menu.clock_step", "时钟步进", "Clock Step"),
    ("menu.command_palette", "命令面板…", "Command Palette…"),
    ("menu.shortcuts", "快捷键", "Keyboard Shortcuts"),
    ("menu.about", "关于 Digital-RS", "About Digital-RS"),
    ("menu.theme", "主题", "Theme"),
    ("menu.fsm", "状态机编辑器…", "State Machine Editor…"),
    ("menu.hdl", "HDL 导出…", "HDL Export…"),
    ("menu.truth_table", "真值表…", "Truth Table…"),
    ("menu.data_editor", "数据编辑器…", "Data Editor…"),
    ("menu.attributes", "属性…", "Attributes…"),
    ("menu.plugins", "插件管理…", "Plugin Manager…"),
    ("menu.help_center", "帮助中心", "Help Center"),
    ("menu.check_update", "检查更新…", "Check for Updates…"),
    ("menu.remote", "远程控制", "Remote Control"),
    (
        "remote.started",
        "远程控制已启动：{0}",
        "Remote control started: {0}",
    ),
    ("remote.stopped", "远程控制已停止", "Remote control stopped"),
    (
        "remote.failed",
        "远程控制启动失败：{0}",
        "Remote control failed: {0}",
    ),
    ("update.checking", "正在检查更新…", "Checking for updates…"),
    (
        "update.available",
        "发现新版本 {0}",
        "New version {0} available",
    ),
    (
        "update.up_to_date",
        "已是最新版本（{0}）",
        "You are up to date ({0})",
    ),
    (
        "update.failed",
        "检查更新失败：{0}",
        "Update check failed: {0}",
    ),
    // Toolbar
    ("toolbar.open", "打开", "Open"),
    ("toolbar.save", "保存", "Save"),
    ("toolbar.undo", "撤销", "Undo"),
    ("toolbar.redo", "重做", "Redo"),
    ("toolbar.select", "选择", "Select"),
    ("toolbar.wire", "连线", "Wire"),
    ("toolbar.label", "标注", "Label"),
    ("toolbar.run", "运行", "Run"),
    ("toolbar.running", "运行中", "Running"),
    ("toolbar.stop", "停止", "Stop"),
    ("toolbar.step", "单步", "Step"),
    ("toolbar.reset", "复位", "Reset"),
    ("toolbar.schematic", "原理图", "Schematic"),
    ("toolbar.waveform", "波形", "Waveform"),
    ("toolbar.tests", "测试", "Tests"),
    ("toolbar.zoom_out", "缩小", "Zoom out"),
    ("toolbar.zoom_in", "放大", "Zoom in"),
    ("toolbar.fit", "适应", "Fit"),
    ("toolbar.new", "新建", "New"),
    ("toolbar.tests_run", "测试", "Tests"),
    ("toolbar.data_table", "数据表", "Table"),
    ("toolbar.truth_table", "真值表", "Truth"),
    ("toolbar.data_graph", "数据图", "Graph"),
    ("toolbar.demo", "演示", "Demo"),
    ("toolbar.tree", "元件树", "Tree"),
    // Panels
    ("panel.library", "元件库", "Library"),
    ("panel.inspector", "检查器", "Inspector"),
    (
        "panel.search_placeholder",
        "搜索元件…",
        "Search components…",
    ),
    (
        "panel.library_empty",
        "没有匹配的元件",
        "No matching components",
    ),
    ("panel.library_builtin", "内置元件", "Built-in"),
    ("panel.library_circuits", "库电路", "Library circuits"),
    (
        "panel.inspector_empty",
        "选择元件、导线，或查看仿真状态",
        "Select an element, wire, or inspect simulation",
    ),
    ("panel.inspector_element", "元件", "Element"),
    ("panel.inspector_wire", "导线", "Wire"),
    ("panel.inspector_simulation", "仿真", "Simulation"),
    ("panel.field_type", "类型", "Type"),
    ("panel.field_label", "标签", "Label"),
    ("panel.field_position", "位置", "Position"),
    ("panel.field_rotation", "旋转", "Rotation"),
    ("panel.field_pins", "引脚", "Pins"),
    ("panel.field_count", "数量", "Count"),
    ("panel.field_elements", "元件", "Elements"),
    ("panel.field_wires", "导线", "Wires"),
    ("panel.field_state", "状态", "State"),
    ("panel.field_value", "值", "Value"),
    ("panel.field_clock", "时钟", "Clock"),
    ("panel.field_frequency", "频率", "Frequency"),
    ("panel.sim_scope", "范围", "Scope"),
    ("panel.sim_inputs", "输入", "Inputs"),
    ("panel.sim_outputs", "输出", "Outputs"),
    ("panel.sim_clocks", "时钟", "Clocks"),
    ("panel.sim_none", "未运行", "Stopped"),
    ("panel.sim_running", "运行中", "Running"),
    ("panel.sim_error", "错误", "Error"),
    // Status bar
    ("status.ready", "就绪", "Ready"),
    ("status.editing", "编辑中", "Editing"),
    ("status.running", "仿真运行中", "Simulating"),
    (
        "status.running_partial",
        "部分仿真运行中",
        "Partial simulation",
    ),
    ("status.steps", "步数", "Steps"),
    ("status.scope_full", "全图", "Full"),
    ("status.scope_partial", "部分", "Partial"),
    ("status.stopped", "已停止", "Stopped"),
    ("status.error", "仿真错误", "Simulation error"),
    ("status.no_document", "没有打开的文档", "No document open"),
    ("status.grid", "栅格", "Grid"),
    ("status.theme", "主题", "Theme"),
    ("status.language", "语言", "Language"),
    ("status.zoom", "缩放", "Zoom"),
    ("status.elements", "元件", "Elements"),
    ("status.wires", "导线", "Wires"),
    ("status.selected", "已选", "Selected"),
    ("status.line", "行", "Line"),
    // Files / dialogs
    ("file.untitled", "未命名", "Untitled"),
    ("dialog.ok", "确定", "OK"),
    ("dialog.cancel", "取消", "Cancel"),
    ("dialog.close", "关闭", "Close"),
    ("dialog.open_dig", "打开电路", "Open Circuit"),
    ("dialog.save_dig", "保存电路", "Save Circuit"),
    ("dialog.settings_title", "设置", "Settings"),
    ("dialog.unsaved_title", "未保存的更改", "Unsaved Changes"),
    (
        "dialog.unsaved_body",
        "当前电路有未保存的更改，关闭前要保存吗？",
        "The current circuit has unsaved changes. Save before closing?",
    ),
    ("dialog.save", "保存", "Save"),
    ("dialog.discard", "不保存", "Don't Save"),
    ("settings.appearance", "外观", "Appearance"),
    ("settings.simulation", "仿真", "Simulation"),
    ("settings.editor", "编辑器", "Editor"),
    ("settings.language", "语言", "Language"),
    ("settings.plugins", "插件", "Plugins"),
    ("settings.about", "关于", "About"),
    ("settings.theme", "主题", "Theme"),
    ("settings.theme_system", "跟随系统", "Follow System"),
    ("settings.canvas_pattern", "画布底纹", "Canvas Pattern"),
    ("settings.show_grid", "显示网格", "Show Grid"),
    ("settings.language_zh", "简体中文", "Simplified Chinese"),
    ("settings.language_en", "English", "English"),
    ("settings.reduce_motion", "减少动效", "Reduce Motion"),
    (
        "settings.reduce_motion_hint",
        "跟随系统设置，开启后禁用过渡动画",
        "Follows the system setting; disables transitions",
    ),
    (
        "settings.language_hint",
        "切换立即生效，无需重启",
        "Applies immediately without restart",
    ),
    (
        "settings.theme_hint",
        "八套主题等权，切换不重排画布",
        "Eight equal themes; switching never reflows the canvas",
    ),
    (
        "settings.about_body",
        "用 Rust 与 GPUI 0.3 原生重写的逻辑电路设计与仿真器",
        "A native logic circuit designer and simulator rewritten in Rust with GPUI 0.3",
    ),
    (
        "settings.about_version",
        "版本 0.1.0 · GPL-3.0",
        "Version 0.1.0 · GPL-3.0",
    ),
    // Command palette
    (
        "palette.placeholder",
        "输入命令或元件名称…",
        "Type a command or component name…",
    ),
    ("palette.commands", "命令", "Commands"),
    ("palette.elements", "元件", "Elements"),
    ("palette.recent", "最近文件", "Recent Files"),
    ("palette.empty", "没有匹配结果", "No matches"),
    (
        "palette.hint",
        "方向键选择 · Enter 执行 · Esc 关闭",
        "Arrows to select · Enter to run · Esc to close",
    ),
    // Theme names
    ("theme.clear_light", "清透·晨", "Clear Dawn"),
    ("theme.clear_dark", "清透·夜", "Clear Night"),
    ("theme.frost_light", "毛玻璃·昼", "Frost Light"),
    ("theme.frost_dark", "毛玻璃·夜", "Frost Dark"),
    ("theme.group_modern", "现代", "Modern"),
    ("theme.group_classic", "经典", "Classic"),
    ("theme.inkline", "墨线", "Inkline"),
    ("theme.graphite", "石墨", "Graphite"),
    ("theme.blueprint", "蓝图", "Blueprint"),
    ("theme.phosphor", "荧光", "Phosphor"),
    // Commands
    ("cmd.new", "新建电路", "New Circuit"),
    ("cmd.open", "打开电路…", "Open Circuit…"),
    ("cmd.save", "保存", "Save"),
    ("cmd.save_as", "另存为…", "Save As…"),
    ("cmd.settings", "打开设置", "Open Settings"),
    ("cmd.palette", "命令面板", "Command Palette"),
    ("cmd.undo", "撤销", "Undo"),
    ("cmd.redo", "重做", "Redo"),
    ("cmd.delete", "删除选中", "Delete Selection"),
    ("cmd.select_all", "全选", "Select All"),
    ("cmd.fit", "适应窗口", "Fit to Window"),
    ("cmd.toggle_left", "切换元件库面板", "Toggle Library Panel"),
    (
        "cmd.toggle_right",
        "切换检查器面板",
        "Toggle Inspector Panel",
    ),
    ("cmd.run", "启动仿真", "Start Simulation"),
    ("cmd.stop", "停止仿真", "Stop Simulation"),
    ("cmd.step", "单步仿真", "Step Simulation"),
    ("cmd.reset", "复位仿真", "Reset Simulation"),
    ("cmd.clock", "时钟步进", "Clock Step"),
    ("cmd.theme", "切换主题", "Switch Theme"),
    ("cmd.language", "切换语言", "Switch Language"),
    ("cmd.shortcuts", "快捷键说明", "Keyboard Shortcuts"),
    ("cmd.about", "关于", "About"),
    ("cmd.wire", "连线工具", "Wire Tool"),
    ("cmd.select", "选择工具", "Select Tool"),
    // Toasts
    ("toast.saved", "已保存", "Saved"),
    ("toast.opened", "已打开", "Opened"),
    ("toast.copied", "已复制", "Copied"),
    ("toast.cut", "已剪切", "Cut"),
    ("toast.pasted", "已粘贴", "Pasted"),
    ("toast.deleted", "已删除", "Deleted"),
    ("toast.programmed", "已切换编程状态", "Programmed"),
    (
        "toast.fuses_restored",
        "已恢复 {0} 个保险丝",
        "Restored {0} fuses",
    ),
    (
        "toast.circuit_props_applied",
        "已应用电路属性",
        "Circuit properties applied",
    ),
    (
        "toast.pasted_new_window",
        "已在新窗口打开剪贴板电路",
        "Opened clipboard circuit in a new window",
    ),
    ("toast.undo", "撤销", "Undo"),
    ("toast.redo", "重做", "Redo"),
    ("toast.theme", "主题", "Theme"),
    ("toast.language", "语言", "Language"),
    ("toast.sim_started", "仿真已启动", "Simulation started"),
    (
        "toast.sim_started_partial",
        "部分仿真已启动",
        "Partial simulation started",
    ),
    ("toast.sim_stopped", "仿真已停止", "Simulation stopped"),
    (
        "toast.sim_locked",
        "仿真运行中，请先停止仿真再编辑",
        "Stop the simulation before editing",
    ),
    (
        "toast.sim_empty",
        "原理图为空，没有可仿真的元件",
        "Schematic is empty",
    ),
    ("toast.clipboard_empty", "剪贴板为空", "Clipboard is empty"),
    ("toast.unsaved", "有未保存的更改", "Unsaved changes"),
    ("toast.dismiss", "关闭通知", "Dismiss"),
    // Errors
    ("error.open_failed", "无法打开文件", "Could not open file"),
    ("error.save_failed", "无法保存文件", "Could not save file"),
    (
        "error.sim_failed",
        "无法启动仿真",
        "Could not start simulation",
    ),
    ("error.parse_failed", "解析失败", "Parse failed"),
    // Shortcuts dialog
    ("shortcuts.title", "快捷键", "Keyboard Shortcuts"),
    ("shortcuts.group.global", "全局", "Global"),
    ("shortcuts.group.canvas", "画布", "Canvas"),
    ("shortcuts.group.simulation", "仿真", "Simulation"),
    ("shortcuts.group.new", "新设计增补", "New in Digital-RS"),
    ("shortcuts.close", "关闭", "Close"),
    ("cmd.close", "关闭当前电路", "Close current circuit"),
    ("cmd.fsm", "打开状态机编辑器", "Open State Machine Editor"),
    ("cmd.hdl", "导出 HDL", "Export HDL"),
    ("cmd.truth_table", "打开真值表", "Open Truth Table"),
    ("cmd.data_editor", "打开数据编辑器", "Open Data Editor"),
    ("cmd.attributes", "编辑元件属性", "Edit Element Attributes"),
    ("cmd.plugins", "打开插件管理", "Open Plugin Manager"),
    ("cmd.help_center", "打开帮助中心", "Open Help Center"),
    ("cmd.check_update", "检查更新", "Check for Updates"),
    ("cmd.remote", "切换远程控制", "Toggle Remote Control"),
    ("cmd.new_window", "新建窗口", "New Window"),
    (
        "generic.no_selection",
        "请先选择一个通用子电路元件",
        "Select a generic subcircuit element first",
    ),
    (
        "generic.not_generic",
        "选中的元件不是可解析的子电路",
        "The selected element is not a resolvable subcircuit",
    ),
    ("shape.title", "自定义图形编辑器", "Custom Shape Editor"),
    ("shape.drawables", "图元", "Drawables"),
    ("shape.label", "标签", "Label"),
    ("shape.add_pin", "添加引脚", "Add Pin"),
    ("shape.add_label", "添加标签", "Add Label"),
    (
        "shape.no_selection",
        "选择一个图元、引脚或标签进行编辑",
        "Select a drawable, pin or label to edit",
    ),
    ("shape.label_preview", "标签", "Label"),
    ("shape.pin_count", "{0} 个引脚", "{0} pins"),
    ("shape.drawable_count", "{0} 个图元", "{0} drawables"),
    ("shape.drawable.poly", "多边形", "Polygon"),
    ("shape.drawable.line", "线段", "Line"),
    ("shape.drawable.circle", "圆形", "Circle"),
    ("shape.drawable.text", "文本", "Text"),
    ("shape.path", "路径", "Path"),
    ("shape.even_odd", "奇偶填充", "Even-odd fill"),
    ("shape.thickness", "线宽", "Thickness"),
    ("shape.filled", "填充", "Filled"),
    ("shape.color", "颜色", "Color"),
    ("shape.x1", "X1", "X1"),
    ("shape.y1", "Y1", "Y1"),
    ("shape.x2", "X2", "X2"),
    ("shape.y2", "Y2", "Y2"),
    ("shape.text", "文本", "Text"),
    ("shape.orientation", "方向", "Orientation"),
    ("shape.size", "字号", "Font Size"),
    ("shape.pin_name", "名称", "Name"),
    ("shape.show_label", "显示引脚名", "Show Pin Label"),
    (
        "shape.hint",
        "方向键微调位置 · Delete 删除 · Ctrl+Enter 应用",
        "Arrow keys nudge · Delete removes · Ctrl+Enter applies",
    ),
    (
        "shape.err.pin_name",
        "引脚名称不能为空",
        "Pin name must not be empty",
    ),
    (
        "shape.err.pin_duplicate",
        "引脚名称重复：{0}",
        "Duplicate pin name: {0}",
    ),
    (
        "shape.err.poly_path",
        "多边形路径不能为空",
        "Polygon path must not be empty",
    ),
    ("shape.err.path", "路径语法无效", "Invalid path syntax"),
    (
        "shape.err.text",
        "文本内容不能为空",
        "Text must not be empty",
    ),
    (
        "shape.err.thickness",
        "线宽必须在 {0} 到 {1} 之间",
        "Thickness must be between {0} and {1}",
    ),
    (
        "shape.err.size",
        "字号必须在 {0} 到 {1} 之间",
        "Font size must be between {0} and {1}",
    ),
    ("generic.title", "通用电路参数", "Generic Circuit Arguments"),
    (
        "generic.subtitle",
        "为通用子电路设置参数（key := value）",
        "Set arguments for the generic subcircuit (key := value)",
    ),
    ("generic.args", "参数列表", "Arguments"),
    ("generic.add", "添加参数", "Add Argument"),
    ("generic.key", "参数名", "Key"),
    ("generic.value", "值", "Value"),
    ("generic.key_placeholder", "例如 addr", "e.g. addr"),
    (
        "generic.value_placeholder",
        "例如 3 或 \"left\"",
        "e.g. 3 or \"left\"",
    ),
    (
        "generic.hint",
        "参数名必须是合法标识符；值可以是数字、字符串或表达式",
        "Keys must be valid identifiers; values can be numbers, strings or expressions",
    ),
    (
        "generic.code_preview",
        "生成的 generic 代码",
        "Generated generic code",
    ),
    (
        "generic.no_args",
        "还没有参数，点击“添加参数”新建",
        "No arguments yet; click Add Argument",
    ),
    ("generic.count", "{0} 个参数", "{0} arguments"),
    ("generic.move_up", "上移", "Move Up"),
    ("generic.move_down", "下移", "Move Down"),
    (
        "generic.empty_key",
        "参数名不能为空",
        "Argument key must not be empty",
    ),
    (
        "generic.invalid_key",
        "参数名“{0}”不是合法标识符",
        "Argument key \"{0}\" is not a valid identifier",
    ),
    (
        "generic.reserved_key",
        "参数名“{0}”是保留字",
        "Argument key \"{0}\" is reserved",
    ),
    (
        "generic.duplicate_key",
        "参数名重复：{0}",
        "Duplicate argument key: {0}",
    ),
    (
        "generic.empty_value",
        "参数“{0}”的值不能为空",
        "Argument \"{0}\" must have a value",
    ),
    (
        "generic.invalid_value",
        "参数“{0}”的值无效（不能包含分号或未闭合的引号/括号）",
        "Argument \"{0}\" has an invalid value (no semicolons or unbalanced quotes/brackets)",
    ),
    ("tutorial.step", "第 {0} / {1} 步", "Step {0} of {1}"),
    ("tutorial.step1", "添加输入", "Add an input"),
    ("tutorial.step2", "添加第二个输入", "Add a second input"),
    ("tutorial.step3", "添加异或门", "Add an XOR gate"),
    ("tutorial.step4", "添加输出", "Add an output"),
    ("tutorial.step5", "连接导线", "Draw wires"),
    ("tutorial.step6", "完成连线", "Finish wiring"),
    ("tutorial.step7", "启动仿真", "Start simulation"),
    ("tutorial.step8", "切换输入", "Toggle inputs"),
    ("tutorial.step9", "停止仿真", "Stop simulation"),
    ("tutorial.step10", "添加标签", "Add labels"),
    ("tutorial.step11", "完成", "Finish"),
    ("tutorial.finish", "完成", "Finish"),
    ("tutorial.steps", "步骤", "Steps"),
    (
        "tutorial.hint",
        "使用方向键或按钮切换步骤，Esc 关闭",
        "Use arrow keys or buttons to switch steps; Esc closes",
    ),
    ("find.placeholder", "查找…", "Find…"),
    ("find.replace_placeholder", "替换为…", "Replace with…"),
    ("find.no_match", "无匹配", "No matches"),
    ("find.count", "{0}/{1}", "{0}/{1}"),
    ("find.case_sensitive", "区分大小写", "Match Case"),
    ("find.replace", "替换", "Replace"),
    ("find.replace_all", "全部替换", "Replace All"),
    ("find.mode.whole", "整词", "Whole Label"),
    ("find.mode.substring", "子串", "Substring"),
    ("find.scope.any", "全部", "Any"),
    ("find.scope.label", "标签", "Label"),
    ("find.scope.type", "类型", "Type"),
    ("find.scope.attributes", "属性", "Attributes"),
    ("toast.locked", "电路已锁定", "Circuit locked"),
    ("toast.unlocked", "电路已解锁", "Circuit unlocked"),
    (
        "toast.favorite_saved",
        "已保存视图收藏 {0}",
        "View bookmark {0} saved",
    ),
    (
        "toast.favorite_empty",
        "视图收藏 {0} 为空",
        "View bookmark {0} is empty",
    ),
    (
        "toast.favorite_restored",
        "已恢复视图收藏 {0}",
        "View bookmark {0} restored",
    ),
    ("canvas.locked", "已锁定", "Locked"),
    (
        "status.err_no_out",
        "导线 wire 未连接到任何输出，状态未定义。",
        "No output connected to a wire (wire). The state of the wire is undefined.",
    ),
    ("truth.remove_input", "移除输入", "Remove Input"),
    ("truth.remove_output", "移除输出", "Remove Output"),
    ("truth.save_csv", "保存 CSV", "Save CSV"),
    ("truth.export_plain", "导出纯文本", "Export Plain Text"),
    ("truth.export_latex", "导出 LaTeX", "Export LaTeX"),
    ("truth.export_hex", "导出 HEX", "Export HEX"),
    ("truth.export_csv", "导出 CSV", "Export CSV"),
    (
        "truth.export_csv_condensed",
        "导出精简 CSV",
        "Export Condensed CSV",
    ),
    ("truth.export_test_case", "导出测试用例", "Export Test Case"),
    ("truth.test_case", "生成行为测试", "Generate Behavior Test"),
    ("truth.all_solutions", "显示所有解", "Show All Solutions"),
    ("truth.solutions", "所有解", "All Solutions"),
    ("truth.exported", "已导出", "Exported"),
    (
        "truth.testcase_copied",
        "测试用例已复制",
        "Test case copied",
    ),
    ("truth.set_x0", "X→0", "X→0"),
    ("truth.set_x1", "X→1", "X→1"),
    ("truth.all_0", "全 0", "All 0"),
    ("truth.all_1", "全 1", "All 1"),
    ("truth.all_x", "全 X", "All X"),
    ("truth.invert", "取反", "Invert"),
    ("truth.no_outputs", "没有输出列", "No output columns"),
    ("expr.title", "表达式输入", "Expression Input"),
    (
        "expr.hint",
        "多条表达式以 , 或 ; 分隔，支持 let 命名",
        "Separate expressions with , or ;; let names supported",
    ),
    (
        "expr.placeholder",
        "例如：let Y = (A & B) | C",
        "e.g. let Y = (A & B) | C",
    ),
    ("expr.truth_table", "生成真值表", "Create Truth Table"),
    ("expr.circuit", "生成电路", "Create Circuit"),
    ("expr.error", "表达式错误", "Expression error"),
    ("expr.line", "行", "Line"),
    ("expr.column", "列", "Column"),
    ("expr.empty", "请输入表达式", "Enter an expression"),
    (
        "expr.too_many_vars",
        "变量过多，无法生成真值表",
        "Too many variables for a truth table",
    ),
    ("expr.parse_ok", "解析成功", "Parsed"),
    ("periph.title", "外设窗口", "Peripheral Windows"),
    ("periph.windows", "个窗口", "windows"),
    (
        "periph.empty",
        "当前电路没有外设",
        "No peripherals in this circuit",
    ),
    (
        "periph.empty_hint",
        "运行仿真后，终端、键盘、显示器等外设会显示在这里",
        "Run the simulation to show terminals, keyboards, displays and other peripherals here",
    ),
    ("periph.terminal", "终端", "Terminal"),
    ("periph.keyboard", "键盘", "Keyboard"),
    ("periph.vga", "VGA 显示器", "VGA Display"),
    ("periph.graphic_card", "图形卡", "Graphic Card"),
    ("periph.led_matrix", "LED 矩阵", "LED Matrix"),
    ("periph.telnet", "Telnet", "Telnet"),
    ("periph.midi", "MIDI", "MIDI"),
    ("periph.rot_encoder", "旋转编码器", "Rotary Encoder"),
    (
        "periph.stepper_unipolar",
        "单极步进电机",
        "Unipolar Stepper Motor",
    ),
    (
        "periph.stepper_bipolar",
        "双极步进电机",
        "Bipolar Stepper Motor",
    ),
    ("periph.probe", "探针", "Probe"),
    ("periph.input_placeholder", "输入…", "Type…"),
    ("periph.terminal_input", "输入文本…", "Type text…"),
    (
        "periph.terminal_empty",
        "终端暂无输出",
        "No terminal output yet",
    ),
    (
        "periph.terminal_copied",
        "已复制终端内容",
        "Terminal content copied",
    ),
    ("periph.send", "发送", "Send"),
    ("periph.clear", "清空", "Clear"),
    ("periph.keyboard_queue", "队列", "Queue"),
    ("periph.keyboard_next", "下一个", "Next"),
    ("periph.keyboard_empty", "队列为空", "Queue empty"),
    ("periph.keyboard_input", "输入文本…", "Type text…"),
    (
        "periph.vga_no_signal",
        "等待视频信号…",
        "Waiting for video signal…",
    ),
    (
        "periph.graphic_empty",
        "图形卡暂无数据",
        "No graphic data yet",
    ),
    ("periph.graphic_bits", "色深", "Color depth"),
    ("periph.graphic_bank_0", "第 0 页", "Bank 0"),
    ("periph.graphic_bank_1", "第 1 页", "Bank 1"),
    ("periph.graphic_updates", "刷新", "Updates"),
    ("periph.led_persist", "保持点亮", "Persist"),
    ("periph.led_persist_on", "保持", "Persist"),
    ("periph.led_persist_off", "扫描", "Scan"),
    ("periph.led_color", "颜色", "Color"),
    ("periph.telnet_port", "端口", "Port"),
    ("periph.telnet_listening", "监听中", "Listening"),
    ("periph.telnet_stopped", "已停止", "Stopped"),
    ("periph.telnet_connected", "已连接", "Connected"),
    (
        "periph.telnet_no_client",
        "没有 Telnet 客户端连接",
        "No telnet client connected",
    ),
    ("periph.telnet_log_empty", "暂无收发记录", "No traffic yet"),
    ("periph.telnet_send", "发送文本…", "Send text…"),
    ("periph.telnet_clear", "清空日志", "Clear log"),
    ("periph.telnet_escape", "Telnet 转义", "Telnet escape"),
    ("periph.midi_channel", "通道", "Channel"),
    ("periph.midi_instrument", "乐器", "Instrument"),
    ("periph.midi_available", "设备可用", "Device available"),
    (
        "periph.midi_unavailable",
        "无 MIDI 设备（已降级）",
        "No MIDI device (degraded)",
    ),
    ("periph.midi_empty", "暂无 MIDI 事件", "No MIDI events yet"),
    ("periph.midi_note_on", "音符开", "Note On"),
    ("periph.midi_note_off", "音符关", "Note Off"),
    ("periph.midi_program_change", "音色切换", "Program Change"),
    ("periph.midi_clear", "清空日志", "Clear log"),
    ("periph.midi_backend", "后端", "Backend"),
    ("periph.midi_device", "设备", "Device"),
    (
        "periph.midi_fallback",
        "未找到 MIDI 设备，已降级为静默后端",
        "No MIDI device found; using silent fallback",
    ),
    ("periph.rot_state", "状态", "State"),
    ("periph.rot_angle", "角度", "Angle"),
    ("periph.rot_outputs", "输出 A/B", "Outputs A/B"),
    ("periph.rot_button", "按键", "Button"),
    ("periph.rot_left", "左转", "Rotate Left"),
    ("periph.rot_right", "右转", "Rotate Right"),
    ("periph.rot_press", "按下", "Press"),
    ("periph.rot_release", "松开", "Release"),
    ("periph.rot_pressed", "已按下", "Pressed"),
    ("periph.rot_released", "已松开", "Released"),
    ("periph.stepper_pos", "位置", "Position"),
    ("periph.stepper_angle", "角度", "Angle"),
    ("periph.stepper_coils", "线圈", "Coils"),
    ("periph.stepper_limits", "限位 S0/S1", "Limits S0/S1"),
    ("periph.stepper_error", "步进错误", "Step error"),
    ("periph.stepper_ok", "正常", "OK"),
    ("periph.probe_name", "信号", "Signal"),
    ("periph.probe_value", "值", "Value"),
    ("periph.probe_bits", "位宽", "Bits"),
    (
        "periph.probe_edit",
        "输入新值（十进制、0x 十六进制、0b 二进制或 ? 高阻）",
        "Enter new value (decimal, 0x hex, 0b binary or ? for high-Z)",
    ),
    (
        "periph.probe_empty",
        "没有可显示的信号",
        "No signals to show",
    ),
    ("periph.probe_readonly", "只读", "Read-only"),
    ("periph.probe_invalid", "无效的数值", "Invalid value"),
    ("periph.probe_not_found", "找不到信号", "Signal not found"),
    ("test_editor.title", "测试编辑器", "Test Editor"),
    ("test_editor.cases", "测试用例", "Test cases"),
    ("test_editor.add_case", "新增测试", "Add Testcase"),
    ("test_editor.remove_case", "删除测试", "Delete Testcase"),
    ("test_editor.run_selected", "运行当前", "Run Selected"),
    ("test_editor.apply_all", "应用全部", "Apply All"),
    ("test_editor.label", "标签", "Label"),
    ("test_editor.label_placeholder", "测试标签", "Test label"),
    ("test_editor.enabled", "启用", "Enabled"),
    (
        "test_editor.placeholder",
        "输入测试向量，例如：A B Y",
        "Enter test vectors, e.g. A B Y",
    ),
    ("test_editor.valid", "语法正确", "Valid"),
    ("test_editor.invalid", "语法错误", "Syntax error"),
    ("test_editor.error_line", "第 {0} 行：{1}", "Line {0}: {1}"),
    ("test_editor.signals", "信号", "signals"),
    ("test_editor.statements", "语句", "statements"),
    ("test_editor.results", "结果", "Results"),
    ("test_editor.no_results", "尚未运行测试", "No results yet"),
    (
        "test_editor.no_circuit",
        "没有可测试的电路",
        "No circuit to test",
    ),
    ("test_editor.applied", "测试用例已应用", "Testcase applied"),
    (
        "test_editor.more_rows",
        "另有 {0} 行未显示",
        "{0} more rows not shown",
    ),
    ("test_editor.unnamed", "未命名 {0}", "unnamed {0}"),
    ("test_editor.rows_passed", "{0}/{1} 通过", "{0}/{1} passed"),
    ("test_editor.failed_percent", "失败 {0}%", "{0}% failed"),
    (
        "test_editor.summary",
        "{0} 通过 · {1} 失败 · {2} 错误 · {3} 跳过",
        "{0} passed · {1} failed · {2} errors · {3} skipped",
    ),
    ("test_runner.title", "目录测试", "Folder Tests"),
    ("test_runner.choose_folder", "选择目录", "Choose Folder"),
    ("test_runner.no_folder", "未选择目录", "No folder selected"),
    (
        "test_runner.choose_hint",
        "选择包含 .dig 文件的目录以运行全部测试",
        "Choose a folder containing .dig files to run all tests",
    ),
    (
        "test_runner.no_files",
        "该目录下没有 .dig 文件",
        "No .dig files in this folder",
    ),
    ("test_runner.rerun", "重新运行", "Run Again"),
    ("test_runner.cancel", "取消运行", "Cancel Run"),
    ("test_runner.cancelled", "已取消", "Cancelled"),
    ("test_runner.pending", "等待中", "Pending"),
    ("test_runner.running", "运行中", "Running"),
    ("test_runner.no_test", "无测试", "No test"),
    ("test_runner.error", "错误", "Error"),
    ("test_runner.rows", "行", "rows"),
    ("test_runner.exit_code", "退出码", "Exit code"),
    ("test_runner.failed_cases", "失败用例", "Failed cases"),
    (
        "test_runner.finished",
        "目录测试完成：{0} 通过 · {1} 失败 · {2} 无测试 · {3} 错误",
        "Folder tests finished: {0} passed · {1} failed · {2} no test · {3} errors",
    ),
    (
        "test_runner.no_test_data",
        "未发现测试数据。",
        "No test data found.",
    ),
    ("cmd.demo_mode", "演示模式", "Presentation Mode"),
    ("cmd.lock", "锁定电路", "Lock Circuit"),
    ("cmd.run_tests", "运行测试", "Run Tests"),
    ("cmd.test_runner", "运行全部测试…", "Run All Tests…"),
    ("cmd.test_editor", "测试编辑器…", "Test Editor…"),
    ("cmd.expression", "表达式输入…", "Expression Input…"),
    ("cmd.custom_shape", "自定义图形…", "Custom Shape…"),
    ("cmd.generic_args", "通用电路参数…", "Generic Arguments…"),
    ("cmd.peripherals", "外设窗口", "Peripheral Windows"),
    ("cmd.tutorial", "教程", "Tutorial"),
    (
        "shortcuts.favorite_save",
        "保存视图收藏",
        "Save View Bookmark",
    ),
    (
        "shortcuts.favorite_restore",
        "恢复视图收藏",
        "Restore View Bookmark",
    ),
    (
        "shortcuts.run_stop",
        "启动 / 停止仿真",
        "Start / stop simulation",
    ),
    (
        "shortcuts.cancel",
        "取消当前操作，回到选择工具",
        "Cancel current mode, back to Select",
    ),
    (
        "shortcuts.plus_minus",
        "增减悬停元件的输入数或常量值",
        "Adjust hovered element input count or constant",
    ),
    (
        "shortcuts.zoom_wheel",
        "以指针为锚点缩放",
        "Zoom anchored at the pointer",
    ),
    (
        "shortcuts.pan_drag",
        "按住右键或中键拖动平移",
        "Pan by dragging with right or middle button",
    ),
    (
        "shortcuts.select_drag",
        "框选；拖动移动选中项",
        "Marquee select; drag to move selection",
    ),
    // Inspector / canvas hints
    (
        "inspector.edit_label",
        "编辑标签（支持中文输入法）",
        "Edit label (IME supported)",
    ),
    (
        "inspector.rename_hint",
        "修改标签会更新元件属性",
        "Editing updates the element attribute",
    ),
    ("inspector.no_selection", "未选择", "No selection"),
    (
        "inspector.multi_selection",
        "已选多个项目",
        "Multiple items selected",
    ),
    ("canvas.sheet_label", "原理图", "Schematic"),
    ("canvas.starting_sim", "启动仿真…", "Starting simulation…"),
    (
        "canvas.hint_select",
        "单击选择 · 拖动移动 · 滚轮缩放 · 右键/中键平移",
        "Click to select · drag to move · wheel to zoom · right/middle drag to pan",
    ),
    (
        "canvas.hint_wire",
        "连线模式：单击引脚或栅格点逐段连线 · Esc 取消",
        "Wire mode: click pins or grid points to route · Esc cancels",
    ),
    (
        "canvas.hint_place",
        "放置模式：单击放置 · R 旋转 · Esc 取消",
        "Place mode: click to place · R rotates · Esc cancels",
    ),
    ("canvas.wire_mode_rect", "直角连线", "Orthogonal wire"),
    ("canvas.wire_mode_diag", "对角连线", "Diagonal wire"),
    ("canvas.rotate", "旋转", "Rotate"),
    ("ctx.delete", "删除", "Delete"),
    (
        "status.hint_place",
        "点击画布放置元件 · 按住 Ctrl 连续放置 · Esc 取消",
        "Click canvas to place · hold Ctrl to keep placing · Esc cancels",
    ),
    (
        "status.hint_wire",
        "点击引脚或画布连线 · D 切换折线/斜线 · Esc 取消",
        "Click a pin or canvas to wire · D toggles rect/diag · Esc cancels",
    ),
    (
        "status.hint_wiring",
        "点击引脚或画布继续连线 · Esc 取消",
        "Click a pin or canvas to continue wiring · Esc cancels",
    ),
    ("ctx.attributes", "属性…", "Attributes…"),
    ("canvas.flip_wire", "翻转导线拐角", "Flip wire corner"),
    ("canvas.split_wire", "拆分导线", "Split wire"),
    ("canvas.place_tunnel", "放置隧道", "Place tunnel"),
    ("canvas.pipette_copy", "吸管复制", "Pipette copy"),
    ("canvas.pipette_replace", "吸管替换", "Pipette replace"),
    ("canvas.program", "编程 / 烧录", "Program / blow"),
    // Library categories
    ("library.cat.gates", "逻辑门", "Logic gates"),
    ("library.cat.io", "输入输出", "I/O"),
    ("library.cat.arithmetic", "算术", "Arithmetic"),
    ("library.cat.routing", "路由", "Routing"),
    ("library.cat.sequential", "时序", "Sequential"),
    ("library.cat.memory", "存储", "Memory"),
    (
        "library.cat.switches",
        "开关与晶体管",
        "Switches & transistors",
    ),
    ("library.cat.power", "电源", "Power"),
    ("library.cat.misc", "其他", "Misc"),
    // Views — common
    ("view.save", "保存", "Save"),
    ("view.export", "导出", "Export"),
    ("view.refresh", "刷新", "Refresh"),
    ("view.apply", "应用", "Apply"),
    ("view.reset", "重置", "Reset"),
    ("view.copy", "复制", "Copy"),
    ("view.open", "打开", "Open"),
    ("view.new", "新建", "New"),
    ("view.delete", "删除", "Delete"),
    ("view.add", "添加", "Add"),
    ("view.remove", "移除", "Remove"),
    ("view.zoom_in", "放大", "Zoom In"),
    ("view.zoom_out", "缩小", "Zoom Out"),
    ("view.fit", "适应", "Fit"),
    ("view.close", "关闭", "Close"),
    ("view.saved", "已保存", "Saved"),
    ("view.unsaved", "未保存", "Unsaved"),
    ("view.error", "错误", "Error"),
    ("view.empty", "暂无内容", "Nothing here yet"),
    ("view.help", "帮助", "Help"),
    ("view.import", "导入", "Import"),
    ("view.ok", "确定", "OK"),
    ("view.cancel", "取消", "Cancel"),
    // Waveform view
    ("wave.title", "波形", "Waveform"),
    (
        "wave.no_data",
        "运行仿真以记录波形",
        "Run the simulation to record a waveform",
    ),
    ("wave.cursor_a", "光标 A", "Cursor A"),
    ("wave.cursor_b", "光标 B", "Cursor B"),
    ("wave.delta", "差值", "Delta"),
    ("wave.clear", "清空", "Clear"),
    ("wave.record", "记录", "Record"),
    ("wave.signals", "信号", "Signals"),
    ("wave.events", "事件", "Events"),
    ("wave.stats", "统计", "Statistics"),
    ("wave.fit", "适应", "Fit"),
    ("wave.zoom_in", "放大", "Zoom In"),
    ("wave.zoom_out", "缩小", "Zoom Out"),
    ("wave.samples", "采样", "Samples"),
    ("wave.span", "时间范围", "Time Span"),
    ("wave.event_rising", "上升沿", "Rising"),
    ("wave.event_falling", "下降沿", "Falling"),
    ("wave.event_change", "变化", "Change"),
    ("wave.event_bus_change", "总线变化", "Bus change"),
    // Tests view
    ("tests.title", "测试", "Tests"),
    ("tests.run_all", "运行全部", "Run All"),
    ("tests.rerun_failed", "重跑失败", "Rerun Failed"),
    ("tests.passed", "通过", "Passed"),
    ("tests.failed", "失败", "Failed"),
    (
        "tests.no_cases",
        "当前电路没有测试用例",
        "No test cases in this circuit",
    ),
    ("tests.filter_all", "全部", "All"),
    ("tests.filter_failed", "失败", "Failed"),
    ("tests.filter_passed", "通过", "Passed"),
    (
        "tests.summary",
        "{0} 通过 · {1} 失败",
        "{0} passed · {1} failed",
    ),
    ("tests.file", "测试文件", "Test file"),
    ("tests.running", "正在运行测试…", "Running tests…"),
    ("tests.done", "测试完成", "Tests finished"),
    ("tests.error", "测试运行失败", "Test run failed"),
    ("tests.line", "行", "Line"),
    ("tests.expected", "期望", "Expected"),
    ("tests.actual", "实际", "Actual"),
    ("tests.description", "描述", "Description"),
    ("tests.duration", "耗时", "Duration"),
    ("tests.status", "状态", "Status"),
    ("tests.detail", "详情", "Detail"),
    ("tests.skipped", "跳过", "Skipped"),
    // FSM view
    ("fsm.title", "状态机", "State Machine"),
    ("fsm.new", "新建状态机", "New State Machine"),
    ("fsm.open", "打开状态机", "Open State Machine"),
    ("fsm.save", "保存状态机", "Save State Machine"),
    ("fsm.export_svg", "导出 SVG", "Export SVG"),
    ("fsm.add_state", "添加状态", "Add State"),
    ("fsm.add_transition", "添加迁移", "Add Transition"),
    ("fsm.delete", "删除", "Delete"),
    ("fsm.states", "状态", "States"),
    ("fsm.transitions", "迁移", "Transitions"),
    ("fsm.initial", "初始", "Initial"),
    ("fsm.optimize", "优化编码", "Optimize Encoding"),
    ("fsm.to_table", "生成迁移表", "Create Transition Table"),
    ("fsm.to_counter", "生成计数器", "Create Counter"),
    ("fsm.name", "名称", "Name"),
    ("fsm.outputs", "输出", "Outputs"),
    ("fsm.condition", "条件", "Condition"),
    ("fsm.from", "从", "From"),
    ("fsm.to", "到", "To"),
    ("fsm.demo", "示例", "Demo"),
    ("fsm.saved", "状态机已保存", "State machine saved"),
    ("fsm.error", "状态机错误", "State machine error"),
    ("fsm.help", "帮助", "Help"),
    (
        "fsm.no_selection",
        "选择一个状态或迁移",
        "Select a state or transition",
    ),
    ("fsm.current", "当前", "Current"),
    ("fsm.reset", "复位", "Reset"),
    ("fsm.step", "步进", "Step"),
    ("fsm.optimized", "编码已优化", "Encoding optimized"),
    (
        "fsm.table_ready",
        "迁移表已生成",
        "Transition table created",
    ),
    ("fsm.counter_ready", "计数器已生成", "Counter created"),
    (
        "fsm.unsaved_prompt",
        "状态机有未保存的修改",
        "The state machine has unsaved changes",
    ),
    // HDL view
    ("hdl.title", "HDL 导出", "HDL Export"),
    ("hdl.vhdl", "VHDL", "VHDL"),
    ("hdl.verilog", "Verilog", "Verilog"),
    ("hdl.export", "导出", "Export"),
    ("hdl.save", "保存文件", "Save File"),
    ("hdl.copy", "复制代码", "Copy Code"),
    ("hdl.testbench", "生成 testbench", "Generate Testbench"),
    ("hdl.skip_subcircuits", "跳过子电路", "Skip Subcircuits"),
    ("hdl.clock", "时钟分频", "Clock Divider"),
    ("hdl.error", "HDL 导出失败", "HDL export failed"),
    ("hdl.empty", "没有可导出的电路", "No circuit to export"),
    ("hdl.saved", "HDL 已保存", "HDL saved"),
    ("hdl.copied", "代码已复制", "Code copied"),
    ("hdl.lines", "行", "lines"),
    ("hdl.generating", "正在生成…", "Generating…"),
    ("hdl.testbench_saved", "testbench 已保存", "Testbench saved"),
    // Truth table view
    ("truth.title", "真值表", "Truth Table"),
    ("truth.new", "新建真值表", "New Truth Table"),
    ("truth.open", "打开真值表", "Open Truth Table"),
    ("truth.save", "保存真值表", "Save Truth Table"),
    ("truth.analyze", "分析电路", "Analyze Circuit"),
    ("truth.minimize", "最小化", "Minimize"),
    ("truth.expression", "表达式", "Expression"),
    ("truth.kmap", "卡诺图", "Karnaugh Map"),
    ("truth.inputs", "输入", "Inputs"),
    ("truth.outputs", "输出", "Outputs"),
    ("truth.generate", "生成电路", "Create Circuit"),
    ("truth.add_input", "添加输入", "Add Input"),
    ("truth.add_output", "添加输出", "Add Output"),
    ("truth.remove", "移除", "Remove"),
    (
        "truth.no_circuit",
        "没有可分析的电路",
        "No circuit to analyze",
    ),
    ("truth.sequential", "时序", "Sequential"),
    ("truth.combinatorial", "组合", "Combinatorial"),
    ("truth.saved", "真值表已保存", "Truth table saved"),
    ("truth.error", "真值表错误", "Truth table error"),
    ("truth.minimized", "最小化完成", "Minimized"),
    ("truth.circuit_ready", "电路已生成", "Circuit created"),
    ("truth.analyzed", "电路分析完成", "Circuit analyzed"),
    ("truth.rows", "行", "Rows"),
    ("truth.variables", "变量", "Variables"),
    // Data editor view
    ("data.title", "数据编辑器", "Data Editor"),
    ("data.word_size", "字长", "Word Size"),
    ("data.address", "地址", "Address"),
    ("data.apply", "应用", "Apply"),
    ("data.cancel", "取消", "Cancel"),
    ("data.import", "导入", "Import"),
    ("data.export", "导出", "Export"),
    (
        "data.no_selection",
        "选择一个 ROM/RAM/EEPROM 元件",
        "Select a ROM/RAM/EEPROM element",
    ),
    ("data.bytes", "字节", "bytes"),
    ("data.editable", "可编辑", "Editable"),
    ("data.readonly", "只读", "Read-only"),
    ("data.applied", "数据已应用", "Data applied"),
    ("data.imported", "数据已导入", "Data imported"),
    ("data.exported", "数据已导出", "Data exported"),
    ("data.error", "数据错误", "Data error"),
    ("data.hex_placeholder", "输入十六进制…", "Enter hex…"),
    // Attribute dialog view
    ("attr.title", "属性", "Attributes"),
    ("attr.subtitle", "编辑元件属性", "Edit element attributes"),
    ("attr.ok", "确定", "OK"),
    ("attr.cancel", "取消", "Cancel"),
    ("attr.reset_all", "全部重置", "Reset All"),
    ("attr.reset", "重置", "Reset"),
    ("attr.browse", "浏览…", "Browse…"),
    ("attr.edit_data", "编辑数据…", "Edit Data…"),
    ("attr.applied", "属性已应用", "Attributes applied"),
    ("attr.no_selection", "选择一个元件", "Select an element"),
    ("attr.invalid", "属性值无效", "Invalid attribute value"),
    // Plugin manager view
    ("plugins.title", "插件管理", "Plugin Manager"),
    ("plugins.install", "安装插件", "Install Plugin"),
    ("plugins.uninstall", "卸载", "Uninstall"),
    ("plugins.enable", "启用", "Enable"),
    ("plugins.disable", "禁用", "Disable"),
    ("plugins.reload", "重载", "Reload"),
    ("plugins.search", "搜索插件…", "Search plugins…"),
    ("plugins.empty", "还没有安装插件", "No plugins installed"),
    ("plugins.installed", "已安装", "Installed"),
    ("plugins.enabled", "已启用", "Enabled"),
    ("plugins.disabled", "已禁用", "Disabled"),
    ("plugins.incompatible", "不兼容", "Incompatible"),
    ("plugins.error", "插件错误", "Plugin error"),
    ("plugins.installed_ok", "插件已安装", "Plugin installed"),
    ("plugins.uninstalled_ok", "插件已卸载", "Plugin uninstalled"),
    ("plugins.capabilities", "能力", "Capabilities"),
    ("plugins.version", "版本", "Version"),
    ("plugins.author", "作者", "Author"),
    ("plugins.abi", "ABI 版本", "ABI Version"),
    ("plugins.dir", "插件目录", "Plugin directory"),
    ("plugins.toggled", "插件状态已更新", "Plugin state updated"),
    ("plugins.reloaded", "插件已重载", "Plugin reloaded"),
    (
        "plugins.install_failed",
        "插件安装失败",
        "Plugin installation failed",
    ),
    ("plugins.select_wasm", "选择插件文件", "Select Plugin File"),
    // Help center view
    ("help.title", "帮助中心", "Help Center"),
    ("help.search", "搜索帮助…", "Search help…"),
    ("help.categories", "分类", "Categories"),
    ("help.all", "全部", "All"),
    ("help.components", "元件", "Components"),
    ("help.recent", "最近", "Recent"),
    ("help.no_results", "没有匹配的帮助", "No matching help"),
    ("help.pins", "引脚", "Pins"),
    ("help.examples", "示例", "Examples"),
    ("help.prev", "上一个", "Previous"),
    ("help.next", "下一个", "Next"),
    ("help.results", "{0} 个结果", "{0} results"),
    (
        "help.select_entry",
        "选择左侧条目查看帮助",
        "Select an entry to read help",
    ),
    // Karnaugh map interaction + circuit analysis view
    ("kmap.fixed", "固定", "Fixed"),
    (
        "kmap.hint",
        "点击表头选择，再点另一个交换变量；双击切换取反",
        "Click a header then another to swap variables; double-click to invert",
    ),
    ("analysis.title", "电路分析", "Circuit Analysis"),
    ("analysis.speed_test", "速度测试", "Speed Test"),
    ("analysis.max_path", "最长路径", "Maximum Path Length"),
    ("analysis.dependency", "依赖分析", "Dependency Analysis"),
    ("analysis.cycles", "环路检测", "Cycle Detection"),
    ("analysis.run", "运行", "Run"),
    ("analysis.run_all", "全部运行", "Run All"),
    ("analysis.clear", "清除结果", "Clear Results"),
    ("analysis.done", "分析完成", "Analysis complete"),
    ("analysis.error", "分析错误", "Analysis error"),
    (
        "analysis.no_circuit",
        "没有可分析的电路",
        "No circuit to analyze",
    ),
    ("analysis.elements", "元件", "Elements"),
    ("analysis.wires", "导线", "Wires"),
    (
        "analysis.speed_hint",
        "运行速度测试以测量最大时钟频率（约 1 秒）",
        "Run the speed test to measure the maximum clock frequency (about 1 second)",
    ),
    (
        "analysis.speed_result",
        "最大频率：{0} kHz",
        "Maximum frequency: {0} kHz",
    ),
    ("analysis.speed_cycles", "周期数", "Cycles"),
    ("analysis.speed_time", "耗时", "Time"),
    ("analysis.speed_time_value", "{0} 秒", "{0} s"),
    ("analysis.speed_hz", "频率 (Hz)", "Frequency (Hz)"),
    (
        "analysis.max_path_hint",
        "计算任意输入到输出之间的最长门路径",
        "Calculate the longest gate path between any input and output",
    ),
    (
        "analysis.max_path_result",
        "最长路径包含 {0} 个门",
        "The longest path consists of {0} gates",
    ),
    (
        "analysis.dependency_hint",
        "列出每个输出依赖的输入以及分析所需步数",
        "List the inputs each output depends on and the required analysis steps",
    ),
    ("analysis.dependency_inputs_count", "输入数", "Inputs"),
    ("analysis.dependency_outputs_count", "输出数", "Outputs"),
    ("analysis.dependency_steps", "所需步数", "Required Steps"),
    ("analysis.dependency_output", "输出", "Output"),
    ("analysis.dependency_inputs", "依赖输入", "Dependent Inputs"),
    ("analysis.dependency_none", "无", "None"),
    (
        "analysis.dependency_done",
        "依赖分析完成",
        "Dependency analysis complete",
    ),
    (
        "analysis.cycles_hint",
        "检查电路是否存在组合环路",
        "Check the circuit for combinational cycles",
    ),
    ("analysis.no_cycles", "未检测到环路", "No cycles detected"),
    ("analysis.cycles_found", "检测到环路", "Cycles detected"),
    ("canvas.merge_wires", "合并导线", "Merge wires"),
    ("canvas.hover_element", "元件：{0}", "Element: {0}"),
    ("canvas.hover_pin", "引脚：{0}（{1}）", "Pin: {0} ({1})"),
    (
        "canvas.hover_wire",
        "导线：{0} → {1}，{2} 位",
        "Wire: {0} → {1}, {2} bits",
    ),
    ("canvas.pin_input", "输入", "input"),
    ("canvas.pin_output", "输出", "output"),
    ("canvas.pin_both", "双向", "bidirectional"),
    ("canvas.wire_bits", "{0} 位", "{0} bits"),
    (
        "canvas.repeat_place",
        "重复上次放置",
        "Repeat last placement",
    ),
    ("toast.pipette_applied", "已应用吸管", "Pipette applied"),
    ("toast.wires_merged", "已合并导线", "Wires merged"),
    ("toast.wire_split", "已拆分导线", "Wire split"),
    ("attr.help", "元件帮助", "Element Help"),
    ("attr.open_circuit", "打开电路", "Open Circuit"),
    ("error.copy", "复制错误", "Copy Error"),
    ("export.title", "导出", "Export"),
    ("export.kind", "格式", "Format"),
    ("export.kind_svg", "SVG", "SVG"),
    ("export.kind_png", "PNG", "PNG"),
    ("export.kind_zip", "ZIP", "ZIP"),
    ("export.kind_gif", "GIF", "GIF"),
    ("export.scale", "缩放", "Scale"),
    ("export.path", "输出路径", "Output Path"),
    (
        "export.path_placeholder",
        "输出文件路径…",
        "Output file path…",
    ),
    ("export.browse", "浏览…", "Browse…"),
    ("export.export", "导出", "Export"),
    (
        "export.no_circuit_path",
        "ZIP 导出需要先保存电路文件",
        "ZIP export requires a saved circuit file",
    ),
    ("export.done", "已导出", "Exported"),
    ("cmd.export", "导出…", "Export…"),
    (
        "recent.open_new_window",
        "在新窗口中打开",
        "Open in New Window",
    ),
    ("settings.files", "文件", "Files"),
    ("settings.updates", "更新", "Updates"),
    ("settings.font_scale", "字体缩放", "Font Scale"),
    (
        "settings.font_scale_hint",
        "调整界面字号（100% 为默认）",
        "Adjust UI text size (100% is default)",
    ),
    (
        "settings.show_wire_width",
        "显示导线位宽",
        "Show Wire Bit Width",
    ),
    (
        "settings.show_wire_width_hint",
        "在导线上显示位宽标记",
        "Show bit-width badges on wires",
    ),
    ("settings.auto_wire", "自动连线", "Auto Wire"),
    (
        "settings.auto_wire_hint",
        "放置元件时自动连接到附近导线",
        "Connect placed elements to nearby wires",
    ),
    ("settings.show_pin_names", "显示引脚名", "Show Pin Names"),
    (
        "settings.show_pin_names_hint",
        "在画布上显示元件引脚名称",
        "Show pin names on the canvas",
    ),
    ("settings.snap_to_grid", "吸附到网格", "Snap to Grid"),
    (
        "settings.snap_to_grid_hint",
        "拖动元件和导线时对齐网格",
        "Align dragged elements and wires to the grid",
    ),
    ("settings.wheel_zoom", "滚轮缩放", "Wheel Zoom"),
    (
        "settings.wheel_zoom_hint",
        "按住 Ctrl 滚动滚轮缩放画布",
        "Zoom the canvas with Ctrl + wheel",
    ),
    ("settings.rename_tabs", "重命名标签页", "Rename Tabs"),
    (
        "settings.rename_tabs_hint",
        "重命名标签页时询问新名称",
        "Ask for a new name when renaming a tab",
    ),
    ("settings.rename_tunnels", "重命名隧道", "Rename Tunnels"),
    (
        "settings.rename_tunnels_hint",
        "重命名隧道时询问新网络名",
        "Ask for a new net name when renaming a tunnel",
    ),
    (
        "settings.equals_as_plus",
        "用 = 代替 +",
        "Use = Instead of +",
    ),
    (
        "settings.equals_as_plus_hint",
        "表达式输入中接受 = 作为 +",
        "Accept = as + in expression input",
    ),
    ("settings.realtime_clock", "实时时钟", "Real-time Clock"),
    (
        "settings.realtime_clock_hint",
        "按真实时间运行时钟元件",
        "Run clock elements in real time",
    ),
    ("settings.max_steps", "最大步数", "Max Steps"),
    (
        "settings.max_steps_hint",
        "每次仿真刷新执行的最大步数",
        "Maximum steps per simulation tick",
    ),
    (
        "settings.oscillation_recovery",
        "振荡恢复",
        "Oscillation Recovery",
    ),
    (
        "settings.oscillation_recovery_hint",
        "振荡时尝试恢复而不是报错",
        "Try to recover from oscillating networks instead of failing",
    ),
    ("settings.auto_save", "自动保存", "Auto Save"),
    (
        "settings.auto_save_hint",
        "定期保存当前电路",
        "Periodically save the open circuit",
    ),
    ("settings.auto_recover", "自动恢复", "Auto Recover"),
    (
        "settings.auto_recover_hint",
        "启动时恢复上次会话",
        "Restore the last session on startup",
    ),
    ("settings.recent_limit", "最近文件数", "Recent Files Limit"),
    (
        "settings.recent_limit_hint",
        "最近文件列表保留的条目数",
        "Number of entries kept in the recent list",
    ),
    (
        "settings.check_update_on_startup",
        "启动时检查更新",
        "Check for Updates on Startup",
    ),
    (
        "settings.check_update_on_startup_hint",
        "启动时联网检查新版本",
        "Check for a new release on startup",
    ),
    (
        "settings.remote_enabled",
        "启用远程控制",
        "Enable Remote Control",
    ),
    (
        "settings.remote_enabled_hint",
        "启动时开启 TCP 远程控制服务",
        "Start the TCP remote-control server on launch",
    ),
    (
        "settings.remote_port",
        "远程控制端口",
        "Remote Control Port",
    ),
    (
        "settings.remote_port_hint",
        "TCP 监听端口（默认 41114）",
        "TCP listen port (default 41114)",
    ),
    ("settings.ieee_shapes", "IEEE 符号", "IEEE Symbols"),
    (
        "settings.ieee_shapes_hint",
        "使用 IEEE 曲线门符号；关闭后使用 DIN 矩形符号",
        "Use IEEE distinctive gate shapes; off uses DIN rectangles",
    ),
    ("settings.thin_lines", "细线", "Thin Lines"),
    (
        "settings.thin_lines_hint",
        "以更细的线条绘制导线与元件",
        "Draw wires and bodies with thinner strokes",
    ),
    ("settings.mac_mouse", "macOS 鼠标模式", "macOS Mouse Mode"),
    (
        "settings.mac_mouse_hint",
        "Ctrl+左键代替右键，Shift 作为点击修饰键",
        "Ctrl+click acts as right click, Shift is the click modifier",
    ),
    (
        "settings.default_tree_select",
        "启动时显示元件树",
        "Show Component Tree at Startup",
    ),
    (
        "settings.default_tree_select_hint",
        "启动时自动展开左侧元件树面板",
        "Automatically show the component tree on startup",
    ),
    (
        "settings.library_path",
        "自定义元件库目录",
        "Custom Library Folder",
    ),
    (
        "settings.library_path_hint",
        "额外的 .dig 元件库目录（留空使用内置 lib/）",
        "Extra .dig library folder (empty uses bundled lib/)",
    ),
    (
        "settings.experimental_mode",
        "实验模式",
        "Experimental Mode",
    ),
    (
        "settings.experimental_mode_hint",
        "启用实验性功能（如每状态一位的 FSM 计数器）",
        "Enable experimental features (e.g. one bit per state FSM counter)",
    ),
    ("item_picker.title", "选择元件", "Pick Element"),
    (
        "item_picker.hint",
        "↑↓ 选择，Enter 确认，Esc 取消",
        "↑↓ select, Enter confirm, Esc cancel",
    ),
    ("data_table.title", "测量数据表", "Measurement Table"),
    ("data_table.rows", "行", "rows"),
    ("data_table.columns", "列", "columns"),
    ("data_table.mode_step", "整步", "Full step"),
    ("data_table.mode_microstep", "微步", "Micro step"),
    ("data_table.clear", "清空", "Clear"),
    ("data_table.copy", "复制", "Copy"),
    ("data_table.export", "导出 CSV", "Export CSV"),
    ("data_table.exported", "数据已导出", "Data exported"),
    ("data_table.error", "数据错误", "Data error"),
    (
        "data_table.hint",
        "拖动表头可调整列顺序",
        "Drag headers to reorder columns",
    ),
    (
        "data_table.empty",
        "暂无测量数据",
        "No measurement data yet",
    ),
    ("data_table.step", "步", "Step"),
    ("graph.title", "测量图", "Measurement Graph"),
    ("graph.samples", "采样", "samples"),
    ("graph.channels", "通道", "channels"),
    ("graph.fit", "适应", "Fit"),
    ("graph.zoom_in", "放大", "Zoom In"),
    ("graph.zoom_out", "缩小", "Zoom Out"),
    ("graph.trigger_channel", "触发通道", "Trigger channel"),
    ("graph.trigger_off", "关闭", "Off"),
    ("graph.trigger_rising", "上升沿", "Rising"),
    ("graph.trigger_falling", "下降沿", "Falling"),
    ("graph.trigger_both", "双边沿", "Both"),
    ("graph.delta", "差值", "Delta"),
    (
        "graph.cursor_hint",
        "左键设置游标 A，右键设置游标 B",
        "Click to set cursor A, right-click for cursor B",
    ),
    ("graph.empty", "暂无测量数据", "No measurement data yet"),
    ("fsm.save_as", "另存为", "Save As"),
    ("fsm.undo", "撤销", "Undo"),
    ("fsm.redo", "重做", "Redo"),
    ("fsm.no_move", "不移动", "No movement"),
    ("fsm.move_trans", "仅迁移", "Transitions"),
    ("fsm.move_states", "迁移+状态", "Transitions+States"),
    (
        "fsm.help_text",
        "鼠标操作\n右键空白处：新建状态\n右键状态并拖动到目标状态：新建迁移\n鼠标悬停后按 Del：删除状态或迁移\n左键拖动：移动状态或迁移\n右键状态或迁移：编辑属性\n\n布局辅助\n不移动：关闭布局辅助\n仅迁移：自动移动迁移箭头避免重叠\n迁移+状态：同时移动状态与迁移，使布局更均衡\n\n迁移语义\n无条件迁移仅在没有其他迁移条件满足时执行，因此同一状态可以同时拥有无条件迁移和条件迁移。",
        "Mouse operation\nRight click on empty area: create a state\nRight button down on a state and drag to target: create a transition\nHover and press Del: delete state or transition\nLeft button drag: move state or transition\nRight click state or transition: edit properties\n\nLayout help\nNo movement: layout help disabled\nTransitions: moves transition arrows to avoid overlaps\nTransitions+States: moves states and transitions for a balanced layout\n\nTransition semantics\nAn unconditional transition is only executed if no other transition condition is met, so a state may have both an unconditional and conditional transitions.",
    ),
    ("truth.transitions", "状态转移", "Transitions"),
    (
        "truth.transitions_too_many",
        "输入过多，无法生成转移",
        "Too many inputs to generate transitions",
    ),
    (
        "truth.transitions_none",
        "没有可生成的转移",
        "No transitions to generate",
    ),
    (
        "truth.transitions_copied",
        "转移测试已复制",
        "Transitions copied",
    ),
    ("stats.title", "电路统计", "Circuit Statistics"),
    ("stats.component", "元件", "Component"),
    ("stats.inputs", "输入", "Inputs"),
    ("stats.bits", "位宽", "Bits"),
    ("stats.addr_bits", "地址位", "Addr. Bits"),
    ("stats.number", "数量", "Number"),
    ("stats.run", "统计", "Run"),
    ("stats.export_csv", "导出 CSV", "Export CSV"),
    ("stats.copy", "复制 CSV", "Copy CSV"),
    ("stats.copied", "统计已复制", "Statistics copied"),
    ("stats.exported", "已导出", "Exported"),
    ("stats.empty", "尚未统计", "No statistics yet"),
    ("stats.error", "统计错误", "Statistics error"),
    ("stats.no_circuit", "没有电路", "No circuit"),
    ("truth.move_left", "左移", "Move Left"),
    ("truth.move_right", "右移", "Move Right"),
    (
        "truth.new_bidirectional",
        "新建双向表",
        "New Bidirectional Table",
    ),
    (
        "truth.new_combinatorial",
        "新建组合表",
        "New Combinatorial Table",
    ),
    ("truth.new_sequential", "新建时序表", "New Sequential Table"),
    ("truth.reorder_inputs", "重排输入", "Reorder Inputs"),
    ("truth.reorder_outputs", "重排输出", "Reorder Outputs"),
    ("cmd.run_to_break", "运行到断点", "Run to Break"),
    ("cmd.run_micro", "微步运行", "Run Micro"),
    ("cmd.micro_step", "微步", "Micro Step"),
    ("cmd.fast_forward", "快进", "Fast Forward"),
    ("cmd.toggle_breakpoint", "切换断点", "Toggle Breakpoint"),
    ("cmd.numbering", "编号向导…", "Numbering Wizard…"),
    ("cmd.label_pins", "标记引脚", "Label Pins"),
    ("cmd.add_prefix", "添加前缀…", "Add Prefix…"),
    ("cmd.remove_prefix", "移除前缀", "Remove Prefix"),
    (
        "cmd.remove_pin_numbers",
        "移除引脚编号",
        "Remove Pin Numbers",
    ),
    ("cmd.order_measurements", "测量排序…", "Order Measurements…"),
    ("cmd.restore_fuses", "恢复所有保险丝", "Restore All Fuses"),
    ("cmd.insert_as_new", "粘贴为新窗口", "Paste as New Window"),
    ("cmd.circuit_props", "电路属性…", "Circuit Properties…"),
    ("cmd.atf_export", "ATF150x 导出…", "ATF150x Export…"),
    ("cmd.import_svg", "导入 SVG…", "Import SVG…"),
    ("cmd.toolchain", "工具链", "Toolchain"),
    ("toast.breakpoint_set", "已设置断点", "Breakpoint set"),
    (
        "toast.breakpoint_cleared",
        "已清除断点",
        "Breakpoint cleared",
    ),
    (
        "toast.run_to_break_done",
        "已到达断点",
        "Reached breakpoint",
    ),
    (
        "toast.run_to_break_stable",
        "电路已稳定",
        "Circuit is stable",
    ),
    (
        "toast.run_to_break_timeout",
        "运行到断点超时",
        "Run to break timed out",
    ),
    (
        "toast.no_clock",
        "没有可用的单时钟",
        "No single clock available",
    ),
    (
        "toast.realtime_started",
        "实时时钟已启动",
        "Real-time clock started",
    ),
    (
        "toast.restored_row",
        "已恢复该行输入",
        "Restored row inputs",
    ),
    ("toast.numbering_applied", "编号已应用", "Numbering applied"),
    ("toast.prefix_added", "已添加前缀", "Prefix added"),
    ("toast.prefix_removed", "已移除前缀", "Prefix removed"),
    (
        "toast.pin_numbers_removed",
        "已移除引脚编号",
        "Pin numbers removed",
    ),
    ("toast.pins_labeled", "已标记引脚", "Pins labeled"),
    ("toast.imported_svg", "已导入 SVG", "SVG imported"),
    (
        "toast.no_selection",
        "请先选择元件",
        "Select elements first",
    ),
    (
        "toast.measurement_cleared",
        "测量数据已清空",
        "Measurement data cleared",
    ),
    (
        "toast.peripherals_saved",
        "外设配置已保存",
        "Peripheral configuration saved",
    ),
    ("toast.toolchain_loaded", "工具链已加载", "Toolchain loaded"),
    (
        "toast.toolchain_none",
        "未配置工具链",
        "No toolchain configured",
    ),
    (
        "toast.toolchain_done",
        "工具链命令已完成",
        "Toolchain command finished",
    ),
    ("dialog.prefix", "前缀", "Prefix"),
    ("dialog.numbering_start", "起始编号", "Start Number"),
    ("dialog.numbering_step", "步长", "Step"),
    ("dialog.numbering_skip_named", "跳过已有标签", "Skip Named"),
    ("dialog.numbering_target", "编号目标", "Numbering Target"),
    ("dialog.numbering_pin", "引脚编号", "Pin Number"),
    ("dialog.numbering_label", "标签", "Label"),
    (
        "dialog.order_measurements",
        "测量排序",
        "Order Measurements",
    ),
    (
        "dialog.order_hint",
        "拖动或使用上下箭头调整测量列顺序",
        "Drag or use the arrows to reorder measurement columns",
    ),
    ("dialog.order_apply", "应用", "Apply"),
    ("dialog.order_reset", "重置", "Reset"),
    ("panel.recent", "最近文件", "Recent Files"),
    ("toolchain.tools", "检测到的工具", "Detected Tools"),
    ("toolchain.available", "可用", "Available"),
    ("toolchain.missing", "未找到", "Not found"),
    ("menu.export_gif", "导出 GIF 动画", "Export Animated GIF"),
    ("gif.export", "导出 GIF", "GIF Export"),
    ("gif.frames_written", "写入帧：{0}", "Written frames: {0}"),
    (
        "gif.error_writing",
        "写入 GIF 文件错误！",
        "Error writing to GIF file!",
    ),
    ("gif.complete", "完成", "Ready"),
    ("shape.import_svg", "导入 SVG", "Import SVG"),
    (
        "err.parsing_svg",
        "读取 SVG 文件时遇到错误。",
        "Error while reading the SVG file.",
    ),
    (
        "err.more_pins_in_svg",
        "SVG 文件包含电路中不存在的管脚。",
        "The SVG file contains pins that do not exist in the circuit.",
    ),
    ("circuit_props.title", "电路属性", "Circuit Properties"),
    ("circuit_props.shape", "外部形状", "Shape Type"),
    ("circuit_props.shape_default", "默认", "Default"),
    ("circuit_props.shape_simple", "简单", "Simple"),
    ("circuit_props.shape_dil", "DIL", "DIL"),
    ("circuit_props.shape_layout", "布局", "Layout"),
    ("circuit_props.shape_minimized", "迷你", "Minimized"),
    ("circuit_props.shape_custom", "自定义", "Custom"),
    ("circuit_props.flags", "开关", "Flags"),
    ("circuit_props.locked", "锁定电路", "Locked"),
    ("circuit_props.preload", "预加载程序", "Preload program"),
    ("circuit_props.big_endian", "大端导入", "Big endian"),
    ("circuit_props.width", "宽度", "Width"),
    ("circuit_props.description", "描述", "Description"),
    ("circuit_props.background", "背景色", "Background color"),
    (
        "circuit_props.preload_file",
        "预加载程序文件",
        "Preload program file",
    ),
    (
        "circuit_props.measurement_ordering",
        "测量顺序",
        "Measurement ordering",
    ),
    ("circuit_props.rom_list", "ROM 列表", "ROM list"),
    ("circuit_props.apply", "应用", "Apply"),
    ("atf.title", "ATF150x 导出", "ATF150x Export"),
    ("atf.device", "器件", "Device"),
    ("atf.project", "工程名", "Project name"),
    ("atf.output_dir", "输出目录", "Output folder"),
    ("atf.atmisp", "ATMISP 路径", "ATMISP path"),
    ("atf.generate", "生成文件", "Generate files"),
    ("atf.run_fitter", "运行 Fitter", "Run fitter"),
    ("atf.start_atmisp", "启动 ATMISP", "Start ATMISP"),
    (
        "atf.generated",
        "已生成 CUPL / CHN / PL / TT2 文件",
        "Generated CUPL / CHN / PL / TT2 files",
    ),
    (
        "atf.generate_first",
        "请先生成文件",
        "Generate the files first",
    ),
    ("atf.fits", "设计适配成功", "Design fits successfully"),
    ("atf.does_not_fit", "设计不适配", "Design does not fit"),
    (
        "atf.atmisp_not_ready",
        "需要先成功适配并配置 ATMISP 路径",
        "A successful fit and an ATMISP path are required",
    ),
    (
        "atf.no_table",
        "需要先打开真值表或分析电路",
        "Open a truth table or analyse a circuit first",
    ),
    ("atf.atmisp_started", "已启动 ATMISP", "ATMISP started"),
    (
        "atf.atmisp_failed",
        "启动 ATMISP 失败",
        "Failed to start ATMISP",
    ),
    ("fsm.optimizer", "优化器…", "Optimizer…"),
    ("optimizer.title", "状态编号优化", "Optimize State Numbers"),
    ("optimizer.initial", "初始复杂度", "Initial complexity"),
    ("optimizer.best", "当前最优", "Best complexity"),
    ("optimizer.states", "状态数", "States"),
    ("optimizer.numbering", "最优编号", "Best numbering"),
    ("optimizer.apply", "应用最优编号", "Apply best numbering"),
];

/// Looks up a new-UI string. Unknown keys fall back to the migrated
/// 7-language table (zh/en) and finally to the key itself so missing
/// translations are visible instead of silently blank.
pub fn t(lang: Language, key: &'static str) -> &'static str {
    if let Some((_, zh, en)) = STRINGS.iter().find(|(k, _, _)| *k == key) {
        return match lang {
            Language::Zh => zh,
            Language::En => en,
        };
    }
    if let Some(s) = lang_table_lookup(lang.lang_code(), key) {
        return s;
    }
    key
}

// ---------------------------------------------------------------------------
// Migrated 7-language table (DRIL v1 binary, see scripts/gen_i18n_data.py)
// ---------------------------------------------------------------------------

const LANG_DATA: &[u8] = include_bytes!("i18n_data/lang.bin");
const LANG_MAGIC: &[u8; 4] = b"DRIL";
const LANG_VERSION: u32 = 1;

fn read_u32(off: usize) -> Option<u32> {
    let bytes = LANG_DATA.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// `(key_count, keys_off, key_blob_off)` after validating the header.
fn lang_header() -> Option<(usize, usize, usize)> {
    if LANG_DATA.get(0..4)? != LANG_MAGIC || read_u32(4)? != LANG_VERSION {
        return None;
    }
    if read_u32(8)? as usize != LangCode::TABLE_ORDER.len() {
        return None;
    }
    Some((
        read_u32(12)? as usize,
        read_u32(16)? as usize,
        read_u32(20)? as usize,
    ))
}

fn lang_key_at(i: usize) -> Option<&'static str> {
    let (key_count, keys_off, key_blob_off) = lang_header()?;
    if i >= key_count {
        return None;
    }
    let start = read_u32(keys_off + i * 4)? as usize;
    let end = read_u32(keys_off + (i + 1) * 4)? as usize;
    let bytes = LANG_DATA.get(key_blob_off + start..key_blob_off + end)?;
    std::str::from_utf8(bytes).ok()
}

fn lang_key_index(key: &str) -> Option<usize> {
    let (key_count, _, _) = lang_header()?;
    let (mut lo, mut hi) = (0usize, key_count);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let candidate = lang_key_at(mid)?;
        match candidate.as_bytes().cmp(key.as_bytes()) {
            Ordering::Less => lo = mid + 1,
            Ordering::Greater => hi = mid,
            Ordering::Equal => return Some(mid),
        }
    }
    None
}

fn lang_string_at(lang_idx: usize, key_idx: usize) -> Option<&'static str> {
    let (key_count, _, _) = lang_header()?;
    if key_idx >= key_count || lang_idx >= LangCode::TABLE_ORDER.len() {
        return None;
    }
    let lang_off_off = read_u32(24)? as usize;
    let table = read_u32(lang_off_off + lang_idx * 4)? as usize;
    let start = read_u32(table + key_idx * 4)? as usize;
    let end = read_u32(table + (key_idx + 1) * 4)? as usize;
    let blob = table + 4 * (key_count + 1);
    let bytes = LANG_DATA.get(blob + start..blob + end)?;
    std::str::from_utf8(bytes).ok()
}

/// Raw string for `code` without English fallback (empty when the translation
/// is missing; `None` when the key is unknown).
pub fn lang_table_raw(code: LangCode, key: &str) -> Option<&'static str> {
    let idx = lang_key_index(key)?;
    lang_string_at(code.table_index(), idx)
}

/// Raw lookup in the 7-language table: `code` first, then English fallback.
/// Returns `None` when the key is unknown or empty in both languages.
pub fn lang_table_lookup(code: LangCode, key: &str) -> Option<&'static str> {
    let idx = lang_key_index(key)?;
    let lang_idx = code.table_index();
    if let Some(s) = lang_string_at(lang_idx, idx)
        && !s.is_empty()
    {
        return Some(s);
    }
    if lang_idx != 0
        && let Some(s) = lang_string_at(0, idx)
        && !s.is_empty()
    {
        return Some(s);
    }
    None
}

/// Number of keys in the migrated 7-language table (1634).
pub fn lang_key_count() -> usize {
    lang_header().map(|(count, _, _)| count).unwrap_or(0)
}

/// Iterates over all keys of the migrated table in sorted order.
pub fn lang_keys() -> impl Iterator<Item = &'static str> {
    (0..lang_key_count()).filter_map(lang_key_at)
}

/// True if `key` exists in the migrated table or in the new-UI `STRINGS`.
pub fn has_lang_key(key: &str) -> bool {
    lang_key_index(key).is_some() || STRINGS.iter().any(|(k, _, _)| *k == key)
}

/// Looks up `key` in the 7-language table (`code` → English → new-UI
/// `STRINGS` → key itself). Placeholders are left untouched; use
/// [`t_lang_fmt`] to substitute `{0}`, `{1}`, … arguments.
pub fn t_lang(code: LangCode, key: &str) -> &str {
    if let Some(s) = lang_table_lookup(code, key) {
        return s;
    }
    if let Some((_, zh, en)) = STRINGS.iter().find(|(k, _, _)| *k == key) {
        return match code {
            LangCode::Zh => zh,
            _ => en,
        };
    }
    key
}

/// Looks up `key` and substitutes `{0}`, `{1}`, … placeholders using the
/// Java `MessageFormat` subset used by the original `Lang.get(key, args…)`:
/// `''` is a literal single quote, quoted literals are not substituted, and
/// missing arguments keep their `{N}` placeholder.
pub fn t_lang_fmt(code: LangCode, key: &str, args: &[&str]) -> String {
    format_placeholders(t_lang(code, key), args)
}

/// Formats `{0}`, `{1}`, … placeholders in `template`. With no arguments the
/// template is returned verbatim (matching `Lang.decodeString`, which only
/// invokes `MessageFormat` when parameters are present).
pub fn format_placeholders(template: &str, args: &[&str]) -> String {
    if args.is_empty() {
        return template.to_string();
    }
    let chars: Vec<char> = template.chars().collect();
    let mut out = String::with_capacity(template.len());
    let mut i = 0;
    let mut in_quote = false;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            if i + 1 < chars.len() && chars[i + 1] == '\'' {
                out.push('\'');
                i += 2;
            } else {
                in_quote = !in_quote;
                i += 1;
            }
        } else if !in_quote && c == '{' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&x| x == '}') {
                let end = i + 1 + rel_end;
                let inner: String = chars[i + 1..end].iter().collect();
                if let Ok(idx) = inner.trim().parse::<usize>()
                    && let Some(arg) = args.get(idx)
                {
                    out.push_str(arg);
                } else {
                    out.push('{');
                    out.push_str(&inner);
                    out.push('}');
                }
                i = end + 1;
            } else {
                out.push(c);
                i += 1;
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn placeholders(text: &str) -> BTreeSet<String> {
        let mut out = BTreeSet::new();
        let chars: Vec<char> = text.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            if chars[i] == '{' {
                let mut j = i + 1;
                while j < chars.len() && chars[j].is_ascii_digit() {
                    j += 1;
                }
                if j > i + 1 && j < chars.len() && chars[j] == '}' {
                    out.insert(chars[i + 1..j].iter().collect());
                    i = j + 1;
                    continue;
                }
            }
            i += 1;
        }
        out
    }

    #[test]
    fn every_key_has_both_languages_and_no_duplicates() {
        let mut seen = BTreeSet::new();
        for (key, zh, en) in STRINGS {
            assert!(seen.insert(*key), "duplicate i18n key {key}");
            assert!(!zh.trim().is_empty(), "empty zh for {key}");
            assert!(!en.trim().is_empty(), "empty en for {key}");
        }
    }

    #[test]
    fn lookup_and_language_switch() {
        assert_eq!(t(Language::Zh, "menu.file"), "文件");
        assert_eq!(t(Language::En, "menu.file"), "File");
        assert_eq!(t(Language::Zh, "missing.key"), "missing.key");
        assert_eq!(Language::Zh.toggled(), Language::En);
        assert_eq!(Language::from_id("en"), Some(Language::En));
    }

    #[test]
    fn modern_theme_keys_are_present() {
        for (key, zh, en) in [
            ("theme.clear_light", "清透·晨", "Clear Dawn"),
            ("theme.clear_dark", "清透·夜", "Clear Night"),
            ("theme.frost_light", "毛玻璃·昼", "Frost Light"),
            ("theme.frost_dark", "毛玻璃·夜", "Frost Dark"),
            ("theme.group_modern", "现代", "Modern"),
            ("theme.group_classic", "经典", "Classic"),
        ] {
            assert_eq!(t(Language::Zh, key), zh);
            assert_eq!(t(Language::En, key), en);
        }
    }

    #[test]
    fn lang_code_ids_locales_and_names() {
        assert_eq!(LangCode::ALL.len(), 7);
        for code in LangCode::ALL {
            assert_eq!(LangCode::from_id(code.as_id()), Some(code));
            assert_eq!(LangCode::from_locale(code.as_id()), Some(code));
            assert!(!code.name().is_empty());
            assert!(!code.english_name().is_empty());
        }
        assert_eq!(LangCode::from_id("ZH"), Some(LangCode::Zh));
        assert_eq!(LangCode::from_locale("zh_CN.UTF-8"), Some(LangCode::Zh));
        assert_eq!(LangCode::from_locale("de-DE"), Some(LangCode::De));
        assert_eq!(LangCode::from_locale("pt_BR"), Some(LangCode::Pt));
        assert_eq!(LangCode::from_id("xx"), None);
        assert_eq!(LangCode::from_locale("C"), None);
        assert_eq!(LangCode::default(), LangCode::Zh);
        assert_eq!(Language::Zh.lang_code(), LangCode::Zh);
        assert_eq!(LangCode::En.to_language(), Some(Language::En));
        assert_eq!(LangCode::De.to_language(), None);
        assert_eq!(LangCode::De.fallback(), LangCode::En);
    }

    #[test]
    fn seven_language_lookup_and_fallback() {
        assert_eq!(t_lang(LangCode::En, "menu_file"), "File");
        assert_eq!(t_lang(LangCode::De, "menu_file"), "Datei");
        assert_eq!(t_lang(LangCode::Es, "menu_file"), "Archivo");
        assert_eq!(t_lang(LangCode::Fr, "menu_file"), "Fichier");
        assert_eq!(t_lang(LangCode::Pt, "menu_file"), "Arquivo");
        assert_eq!(t_lang(LangCode::Zh, "menu_file"), "文件");
        assert_eq!(t_lang(LangCode::It, "menu_open"), "Apri");
        // Italian lacks menu_file in master -> English fallback.
        assert_eq!(t_lang(LangCode::It, "menu_file"), "File");
        assert_eq!(t_lang(LangCode::En, "no.such.key"), "no.such.key");
        // New-UI keys are reachable through t_lang as well.
        assert_eq!(t_lang(LangCode::Zh, "menu.file"), "文件");
        assert_eq!(t_lang(LangCode::De, "menu.file"), "File");
        assert_eq!(t(Language::Zh, "elem_And"), "与门");
        assert_eq!(t(Language::En, "elem_And"), "And");
        assert!(has_lang_key("elem_And"));
        assert!(has_lang_key("menu.file"));
        assert!(!has_lang_key("no.such.key"));
    }

    #[test]
    fn d01_missing_zh_keys_are_translated() {
        let d01 = [
            "cli_errorRunningCircuit",
            "cli_help_run",
            "cli_help_run_dig",
            "cli_run_noClock",
            "elem_RegisterFile",
            "err_pinMap_noEqualsfound",
            "key_atf1502Fitter",
            "key_recoverFromOscillation",
            "key_recoverFromOscillation_tt",
            "key_renameLabels",
            "key_renameLabels_tt",
            "key_shapeType_MINIMIZED",
            "menu_fsm_oneBitPerState",
            "menu_fsm_oneBitPerState_tt",
            "msg_and_N_More",
            "msg_expressionHelp",
            "msg_fsmHelp",
            "msg_testExp_N0_found_N1",
            "msg_testVectorHelp",
        ];
        for key in d01 {
            let zh = t_lang(LangCode::Zh, key);
            assert_ne!(zh, key, "missing zh translation for {key}");
            assert!(!zh.trim().is_empty(), "empty zh for {key}");
            if key != "msg_testExp_N0_found_N1" {
                assert_ne!(zh, t_lang(LangCode::En, key), "untranslated zh for {key}");
            }
        }
        assert_eq!(t_lang(LangCode::Zh, "elem_RegisterFile"), "寄存器堆");
        assert_eq!(t_lang(LangCode::Zh, "cli_help_run"), "无界面运行电路。");
        assert_eq!(
            t_lang(LangCode::Zh, "msg_testExp_N0_found_N1"),
            "E: {0} / F: {1}"
        );
        assert!(t_lang(LangCode::Zh, "msg_testVectorHelp").contains("测试向量"));
        assert!(t_lang(LangCode::Zh, "msg_fsmHelp").contains("鼠标操作"));
        assert!(t_lang(LangCode::Zh, "msg_expressionHelp").contains("表达式"));
    }

    #[test]
    fn placeholder_formatting_matches_message_format() {
        assert_eq!(
            format_placeholders(
                "Pin ''{0}'' in component ''{1}'' exists twice.",
                &["A", "x"]
            ),
            "Pin 'A' in component 'x' exists twice."
        );
        assert_eq!(
            format_placeholders("E: {0} / F: {1}", &["0", "1"]),
            "E: 0 / F: 1"
        );
        assert_eq!(format_placeholders("and {0} more.", &["3"]), "and 3 more.");
        // Missing arguments keep their placeholder (Java MessageFormat).
        assert_eq!(format_placeholders("x {1}", &["a"]), "x {1}");
        assert_eq!(format_placeholders("x {0} {2}", &["a", "b"]), "x a {2}");
        // No arguments: returned verbatim, including doubled quotes.
        assert_eq!(format_placeholders("Pin ''{0}''", &[]), "Pin ''{0}''");
        // Non-placeholder braces (CSS in msg_testVectorHelp) are preserved.
        assert_eq!(
            format_placeholders("pre { background-color: #E0E0E0;}", &["x"]),
            "pre { background-color: #E0E0E0;}"
        );
        // Quoted literals are not substituted.
        assert_eq!(format_placeholders("'{0}' {0}", &["a"]), "{0} a");
    }

    #[test]
    fn t_lang_fmt_uses_translations() {
        assert_eq!(
            t_lang_fmt(LangCode::Zh, "msg_and_N_More", &["3"]),
            "以及另外 3 项。"
        );
        assert_eq!(
            t_lang_fmt(LangCode::En, "err_duplicatePinLabel", &["A", "x"]),
            "Pin 'A' in component 'x' exists twice."
        );
        assert_eq!(
            t_lang_fmt(LangCode::Zh, "err_duplicatePinLabel", &["A", "x"]),
            "管脚 'A' 在组件 'x' 中重复"
        );
        assert_eq!(
            t_lang_fmt(LangCode::De, "err_duplicatePinLabel", &["A", "x"]),
            "Pin 'A' in Element 'x' existiert mehrfach."
        );
        assert_eq!(
            LangCode::Zh.t_fmt("msg_testExp_N0_found_N1", &["0", "1"]),
            "E: 0 / F: 1"
        );
    }

    #[test]
    fn lang_table_integrity_and_placeholders() {
        let keys: Vec<&str> = lang_keys().collect();
        assert_eq!(keys.len(), 1634);
        assert_eq!(lang_key_count(), 1634);
        let mut sorted = keys.clone();
        sorted.sort_by_key(|k| k.as_bytes());
        assert_eq!(keys, sorted, "keys must be sorted for binary search");
        assert_eq!(
            keys.iter().collect::<BTreeSet<_>>().len(),
            keys.len(),
            "duplicate keys"
        );
        let mut missing = std::collections::BTreeMap::new();
        for key in &keys {
            let en = lang_table_lookup(LangCode::En, key).unwrap();
            assert!(!en.trim().is_empty(), "empty en for {key}");
            let zh = lang_table_lookup(LangCode::Zh, key).unwrap();
            assert!(!zh.trim().is_empty(), "empty zh for {key}");
            let en_ph = placeholders(en);
            for code in LangCode::ALL {
                let value = lang_table_raw(code, key).unwrap();
                if value.is_empty() {
                    *missing.entry(code.as_id()).or_insert(0usize) += 1;
                    continue;
                }
                assert_eq!(
                    placeholders(value),
                    en_ph,
                    "placeholder mismatch {}/{}",
                    code.as_id(),
                    key
                );
            }
        }
        // Master baseline: es 15, fr 18, it 99, pt 15 missing keys.
        assert_eq!(missing.get("es"), Some(&15));
        assert_eq!(missing.get("fr"), Some(&18));
        assert_eq!(missing.get("it"), Some(&99));
        assert_eq!(missing.get("pt"), Some(&15));
        assert_eq!(missing.get("en"), None);
        assert_eq!(missing.get("zh"), None);
        assert_eq!(missing.get("de"), None);
    }
}
