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
    ("menu.settings", "设置…", "Settings…"),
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
    ("toolbar.stop", "停止", "Stop"),
    ("toolbar.step", "单步", "Step"),
    ("toolbar.reset", "复位", "Reset"),
    ("toolbar.schematic", "原理图", "Schematic"),
    ("toolbar.waveform", "波形", "Waveform"),
    ("toolbar.tests", "测试", "Tests"),
    ("toolbar.zoom_out", "缩小", "Zoom out"),
    ("toolbar.zoom_in", "放大", "Zoom in"),
    ("toolbar.fit", "适应", "Fit"),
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
    ("toast.undo", "撤销", "Undo"),
    ("toast.redo", "重做", "Redo"),
    ("toast.theme", "主题", "Theme"),
    ("toast.language", "语言", "Language"),
    ("toast.sim_started", "仿真已启动", "Simulation started"),
    ("toast.sim_stopped", "仿真已停止", "Simulation stopped"),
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
