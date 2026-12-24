//! Chinese-first internationalization. Chinese is the source language and
//! English is maintained in parallel; `scripts/check_i18n.py` verifies key
//! parity and catches empty strings. View code must not hard-code UI text.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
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
        "四套主题等权，切换不重排画布",
        "Four equal themes; switching never reflows the canvas",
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
];

/// Looks up a UI string. Unknown keys fall back to the key itself so missing
/// translations are visible instead of silently blank.
pub fn t(lang: Language, key: &'static str) -> &'static str {
    STRINGS
        .iter()
        .find(|(k, _, _)| *k == key)
        .map(|(_, zh, en)| match lang {
            Language::Zh => *zh,
            Language::En => *en,
        })
        .unwrap_or(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_has_both_languages_and_no_duplicates() {
        let mut seen = std::collections::BTreeSet::new();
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
}
