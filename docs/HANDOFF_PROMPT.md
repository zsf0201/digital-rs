# 完整接管提示词（2026-12-23，可整段复制给新编辑器）

> **2026-12-27 持续交互体验大修补丁（最优先阅读）**：① 电流流动动画——`DrawOptions::flow_phase` + `draw_wire_flow`（高电平导线移动脉冲：光晕/亮核/两段尾迹，间距 30px，每线相位偏移），`wire_flow_dirs` BFS 从输出引脚经节点到输入引脚定向，`Shell::render` 运行中每帧按 `sim_clock` 驱动（周期 1.1s）；② 启动过渡——`run_transition` 420ms 扫光带 + 居中「● 启动仿真…」胶囊 + 画布顶部 2px 绿色运行线；③ 运行中锁定——`sim_running()`/`command_disabled(cmd)` 屏蔽编辑与主题命令（`execute_command` 守卫 + `toast.sim_locked`），`tool_button` 置灰，`set_theme_choice` 守卫，设置页主题卡片 `set_locked` 置灰，`start_place`/`place_element_at`/`on_canvas_event` 守卫，`SchematicCanvas::set_running` + `edit_allowed(locked, running)`（运行中仍可选中/查看/平移缩放/切换输入与开关/停止/单步/复位/保存/导出/视图切换）；④ 高刷——轴对齐 `DrawCommand::Line` 改 `paint_quad`、`paint_commands` 字体只构造一次、`search_builtins`/`search_circuits` 空查询直接返回、`DIGITAL_RS_FPS_LOG` 帧率日志（144Hz 实测 143–145 FPS）；⑤ 元件库分类展开/收起动画——`LibToggle` + `LIB_TOGGLE_MS=190` + `accordion_body`（`ease_standard` 裁剪行高 + 透明度）；⑥ 交互动画补齐——画布右键菜单 `spring_hover` + `fade_slide_in`、`item_picker` 行 hover 弹簧；新增 i18n `toast.sim_locked`、`canvas.starting_sim`。验证：`cargo test --workspace` 通过；fmt/clippy/check_i18n（1011 新 UI 键）/check_lang/check_docs/gen_tokens 全过；截图 `E:/digital-rs-target/round9_shots/`。详见 `docs/PROJECT.md` §9.14。
>
> **2026-12-27 运行态交互 + 元件库缩进补丁（最优先阅读）**：① 元件库 `library_row` 缩进改为 `.pl(px(24.)).pr(px(8.))`；② 工具栏 `run_button` 运行中显示「运行中」+ 脉冲绿点 + Primary；③ 画布右上角运行态胶囊（`● 仿真运行中 · 步数 N` / 部分仿真 (n)）；④ 检查器运行态（未选中元件时）显示运行状态/步数/范围/输入/输出（Out/LED/Probe），不再显示「选择元件、导线」与元件/导线计数；⑤ 状态栏运行态显示步数与范围、隐藏元件/导线计数与工具提示；新增 i18n 键 `toolbar.running`、`status.steps`、`status.scope_full`、`status.scope_partial`、`panel.sim_scope`。验证：`cargo test --workspace` 通过；fmt/clippy/check_i18n（1009 新 UI 键）/check_lang/check_docs/gen_tokens 全过；截图 `E:/digital-rs-target/round8_shots/{lib_indent,running_state3,partial_running}.png`。详见 `docs/PROJECT.md` §9.13。
>
> **2026-12-27 交互体验第二轮大修 + 交互巡检补丁（最优先阅读）**：本轮修复用户第二轮真机反馈并建立自动化巡检：① 标题栏移除主题切换胶囊（主题在设置页/命令面板）；② 随包内置 Inter（4 字重）+ Noto Sans SC 中文子集（3 字重，SIL OFL 1.1，`crates/app/assets/fonts/`，`main.rs::load_bundled_fonts` 注册，`tokens.json` ui/display 首选 Inter，`app.rs::ui_font` 与画布文本带 CJK 回退）；③ 最小化/最大化/关闭按钮悬停 `SPRING_JELLY` 果冻放大（`skin::SPRING_JELLY`、`traffic_light`）；④ 空电路 Run 只提示 `toast.sim_empty` 不启动仿真，Stop/Step/Reset 空操作，未运行 Stop 不弹 Toast；有选中元件时 `partial_circuit` + `SimScope` 做部分仿真（Toast/状态栏「部分仿真 (n)」，`wire_levels/wire_widths/element_levels/toggle_sim_input` 按映射回全图）；⑤ 滚轮/键盘归属统一守卫：`overlay_scrim`/菜单/右键菜单/查找面板/外设窗口 `.occlude()`，`Shell::render` 每帧 `canvas_input_blocked(overlay_open, menu_open, demo_mode)` → `SchematicCanvas::set_input_blocked`，画布 `on_scroll_wheel`/`on_key_down` 直接返回，根 `on_key_down` 增加菜单与查找面板输入聚焦守卫；⑥ 巡检体系：`crates/app/src/audit.rs`（`DIGITAL_RS_AUDIT_LOG` 事件日志、`DIGITAL_RS_AUDIT_OPEN` 巡检打开弹层）、`scripts/ui_audit.ps1`（overlays/panels/empty/sim/keys 五组套件，真实窗口消息驱动）、`docs/quality/interaction-audit.md`。验证：`cargo test --workspace` 通过；fmt/clippy/check_i18n（1004 新 UI 键）/check_lang/check_docs/gen_tokens 全过；`ui_audit.ps1` 全绿；截图 `E:/digital-rs-target/round8_shots/`、`E:/digital-rs-target/audit_shots/`。详见 `docs/PROJECT.md` §9.12。
>
> **2026-12-27 交互细节大修补丁（最优先阅读）**：`HEAD = 65a59d3`（已推送 `main`：`2094a8d` 交互细节大修 → `65a59d3` 旋转带动导线 + 修正宿主 MIDI 设备相关测试断言）。用户真机反馈后的修复：① **连线跟随**——`Schematic::wire_attachments/wires_attached_to`、`document.rs` `move_elements_with_wires`/`rotate_elements`、`canvas.rs` 拖拽实时预览（`DrawOptions::{drag_elements,drag_wires,drag_delta}`）、移动后自动连接相邻兼容引脚；② **仿真可视化**——`Simulation::element_levels`、`Palette::{led_on,led_on_soft,led_glyph_on,input_high,dangling}`、LED 点亮（红填充+光晕+白符号）、`In` 数值徽标与高电平底色、`ElementShape::Switch` 开关符号（闭合/断开）且点击切换（`CanvasEvent::ToggleSwitch` → `toggle_switch_element` 保留输入与运行状态）；③ **智能选择模式**——点击引脚直接连线（点击-点击与拖拽释放）、悬停引脚吸附环+十字光标、悬停元件抓手光标、`wire_click_at`；④ **连线反馈**——`ConnectionMarks`（T 型节点圆点 + 悬空端点红环）、吸附环加大+中心点；⑤ **右键上下文菜单**（`ContextAction`：删除/旋转/创建副本/复制/剪切/属性/粘贴）；⑥ **Delete 删除悬停元件/导线**（任意工具、未选中时）；⑦ 状态栏工具提示（`status.hint_place/wire/wiring`）、修复仿真成功后残留旧错误；⑧ 修正依赖宿主 MIDI 设备的 `peripheral_collector_records_handles_and_snapshots` 断言。验证：`cargo test --workspace` **1258 通过 / 0 失败 / 3 ignored**；fmt/clippy/check_i18n（1001 新 UI 键）/check_lang/check_docs 全过；真机截图 `E:/digital-rs-target/round7_shots/`（`led_lit`、`sw_closed2`、`drag_preview`、`ctx_menu`、`ctx_deleted`、`smart_wire_preview`、`smart_wire_done`、`and_rotated`、`hover_pin`）；便携版 zip 重新打包并冒烟。详见 `docs/PROJECT.md` §9.11。
>
> **2026-12-26 第七轮状态补丁（最优先阅读）**：`HEAD = ee8a97a`（已推送 `main`：`f61204b` 第七轮代码 → `a3ef7ee` 第七轮文档 → `ee8a97a` 修复并发 MIDI 打开/关闭时 `wdmaud.drv` 崩溃，`midi.rs` 加进程级串行锁；CI 全绿）。第七轮完成（主代理）：① **编辑/画布**——`DrawOptions::{thin_lines,ieee_shapes,show_pin_names}` + DIN 门符号 `draw_gate_din`、`canvas.rs` `set_view_options/set_edit_options`/`hover_tooltip`/`square_marquee_end`/`PickElement`/`scale_draw_text`、`hit_test_all`、`document.rs` `auto_wire_placed_element`/`paste_renaming_labels`/`rename_tunnel_with_labels`/`unpaired_tunnels`/`subcircuit_source_path`/`swap_elements_on_overlap`/`program_element`/`restore_all_fuses`；② **元件/内核**——`midi.rs` winmm FFI 真实 MIDI 后端、`StopNode`/`ScopeTriggerNode`/`"Data"`、`Model::scope_triggers`/`button_keys`/`show_in_graph`、`Simulation::wire_widths`、`one_bit_per_state`；③ **对话框/命令**——`circuit_props.rs`、`atf_dialog.rs`、`optimizer_dialog.rs`、`item_picker.rs`、`logging.rs`、`startup.rs`、`commands.rs` 新增 RestoreFuses/InsertAsNew/CircuitProps/AtfExport、工具栏 new/F8/F6/F9/F4/F5/数据图/演示/元件树按钮、子电路"打开电路"按钮；④ **设置**——`config.rs` +`library_path/experimental_mode/default_tree_select/dialog_positions/ieee_shapes/thin_lines/mac_mouse`、`Theme::set_font_scale` 接入、`library_dirs_with_extra`；⑤ **Apple Liquid Glass 全页面重写**——精读 Apple Technology Overviews Liquid Glass / Adopting Liquid Glass / HIG Materials，`tokens.json` 新增 `glassRim/glassRimSoft/glassEdge/glassShadow/glassTint/glassSheen/ambientA-C` + 圆角 6/8/12/16/22，`skin.rs` 新增 `glass_shadows/glass_fill/concentric_radius/glass_card/glass_pill` + 环境光斑 `ambient_backdrop`，`widgets.rs` 胶囊按钮/玻璃分段控件/开关/复选框/面板阴影，`app.rs` 浮动玻璃标题栏/工具栏/状态栏/标签胶囊/玻璃面板/菜单/Toast，`icons.rs` 1.75px 圆头描边；⑥ **发布**——`package.ps1 -DocuDir` 随包 docu、`installer.nsi` 文件关联、`CHANGELOG.md`/`RELEASE_NOTES.md`/`scripts/release.ps1`；⑦ **验证**：`cargo test --workspace` **1258 通过 / 0 失败 / 3 ignored**，clippy/fmt/check_docs（14 文件/146 ID/0 错）/check_i18n（995 新 UI 键）/check_lang/gen_tokens 全过；Liquid Glass 真机截图 `E:/digital-rs-target/round7_shots/`（清透晨/清透夜/设置对话框/主题下拉）；便携版 zip 重新打包并解压复测。**146 ID 核对更新为 136 已实现（待验收）/ 8 部分 / 0 未实现 / 2 暂缓 / 0 已验收**；剩余 8 个部分实现（FILE-14、SIM-10、ANALYSE-04、GUI-01/03/04/06/07）与交接状态见 `docs/PROJECT.md` §9.10；用户 2026-12-26 新增任务「严格按 Apple Liquid Glass 重写所有页面」已完成并真机截图确认。
>
> **2026-12-26 第六轮状态补丁（最优先阅读）**：`HEAD = 3ce4026`（已推送 `main`；其上 `125b5a3` 为第五轮文档）。第六轮完成（6 个子代理 S30–S35 + 主代理接线）：① **S30** 编辑主链路——导线直角/对角/拐弯（`D`/`F`）、点击中点或双击拆分、端点拖动吸附、合并（`M`）、元件树双击/拖放/`L` 重复、系统剪贴板 `clipboard.rs`（Windows `CF_UNICODETEXT` FFI）、吸管两击、画布滚动条；② **S31** GUI 外壳——导出对话框（SVG/PNG/GIF/ZIP，`export_dialog.rs`）、最近文件菜单 + 新窗口打开、设置对话框 5 页签 22 项（`AppConfig` +21 字段、`SettingValue`、`get_setting/apply_setting`）、属性类型化（`fields_for_element`/`apply_pairs`）+ 元件帮助入口、`ErrorDialog`、教程首次自动弹出、窗口位置记忆（`WindowBoundsConfig`）；③ **S32** 仿真交互——断点 B/G/V/F7（`run_to_break`/`fast_forward`/`run_micro`/`micro_step`/`clock_step`）、实时时钟 GUI 线程、F6 数据表 `DataTableView`、`GraphView`、`GlobalValues`/`maxStepCount`/`recoverFromOscillation`、测量表与列排序；④ **S33** FSM 运行高亮/Probe `.fsm`/另存为/帮助/拖动模式/撤销重做、TEST-03 行恢复、Transitions UI、编号/标签工具 `numbering.rs`、测量排序、统计对话框 `StatsView`、外设位置持久化 `peripherals.json`；⑤ **S34** WASM 示例插件 `and-gate`/`counter` + `docs/plugins/MIGRATION.md`、External/ExternalFile 协同仿真 `external.rs`（真实 GHDL/iverilog 10 测试）、工具链菜单注入 `ToolchainMenu`/`load_toolchain`、CLI 7 语言（en/zh/de/es/fr/it/pt）；⑥ **S35** GIF 导出 `gif_export.rs`、真值表新建组合/时序/双向表与输入输出重排、JK 方程 `jk.rs`、MINIMIZED 形状 + SVG 导入 `svg_import.rs`；⑦ **主代理**：`lib.rs` 新增 6 模块、`commands.rs` 新增 17 命令（F6→数据表、F7→快进、B→运行到断点、G→微步运行、V→微步、C→时钟步进）、`i18n.rs` +171 键（→914）、`app.rs` 全部接线（导出/错误/数据表/测量图/统计/文本提示/工具链动态菜单/最近文件/设置生效/FSM 高亮与撤销/行恢复/编号工具/`build_scene` loader）、`pins.rs` MINIMIZED、`shape_view.rs` `from_svg_shape`、`digital-cli` `export_gif_file`、`icons.rs` 新增 19 个元件图标、左侧元件库改为「图标 + 中文名 + 英文短名」（`library.rs` `element_icon/localized_element_name/short_element_name`）；⑧ **验证**：`cargo test --workspace` **1215 通过 / 0 失败 / 3 ignored**，clippy/fmt/check_docs（14 文件/146 ID/0 错）/check_i18n（914 新 UI 键）/check_lang/gen_tokens 全过，examples 98/98、dig/test 退出码 180/180，`svg` 34/34、开关 30/30、`stats` 188/189、csv 2/2、`run` 6/6；release NFR：`nfr_startup` Conway 342.9 ms / FullAdder 7.8 ms、`nfr_5000` 7.4/0.048/0.40/4.21/134.8 ms、`nfr_bench` 42.4/65.2/1246.4/309.9 ms `all_targets_met=true`、`sup_bench` 2000 元件 undo p95 4.9 ms / redo 4.5 ms、10k 编辑 undo p95 0.061 ms；便携版 zip 11.52 MB 重新打包并解压复测通过。**146 ID 核对更新为 103 已实现（待验收）/ 41 部分 / 0 未实现 / 2 暂缓 / 0 已验收**；最新交接状态、已完成 API 与遗留缺口见 `docs/PROJECT.md` §9.9，与下面旧补丁冲突时以 §9.9 为准；用户 2026-12-25 指示「以后交付给我测试的只需要便携版就好」——只交付 `dist/Digital-RS-0.1.0-portable-win64.zip`；用户 2026-12-26 反馈左侧元件库要「图标 + 中文名 + 英文短名」——已实现并真机截图确认。
>
> **2026-12-25 第五轮状态补丁（最优先阅读）**：`HEAD = e72d0c1`（修复 `nfr_startup` 内嵌示例电路使 CI 无参考语料时可过；其上 `119b0b8` `DigFile::circuit`/undo 性能修复、`5f706d7` S27 真机验证修复、`62e09b5` 第五轮代码、`54f7018` Apple HIG 新 UI 合并，已推送 `main`）。第五轮完成（6 个子代理 S24–S29 + 主代理）：① **S24** 卡诺图分组/变量拖动/取反交互（`digital-analysis/src/karnaugh.rs` 17 测试、`views/truth_table.rs` +811、`truth_view.rs` +502）与 `AnalysisView`（速度测试/最长路径/依赖分析/环路检测，9 测试），主代理接线覆盖层 + `Analysis` 命令 + 34 个 i18n 键；② **S25** HDL 泛型导出 14 文件缺口全修（125/125 语料、14 泛型文件与 Java v0.31 逐字节一致、8 新 golden）、`AsyncInfo`/`Model` async API + `AsyncSeq`、ATF fitter 辅助（8 测试）、GHDL/iverilog 工具链辅助，主代理接线 `simulation.rs` async 模式/异步时钟（4 测试）、`loadHex` 去尾零、`digital-analysis` re-export；③ **S26** SUP-03/04/07/08/09/11 无头验证（`sup_bench` 6、`sup_samples` 3、HGS 多错诊断 7、CLI `--diagnostics=json` 6、`sup_kill_test.py` 200 次强杀 0 损坏）；④ **S27** 真机 GUI 验证（新 UI + 9 新视图 + 7 覆盖层 + 多窗口/演示/锁定/收藏/关闭确认/更新检查/外设，报告 `E:/digital-rs-target/round5_gui_report.md`、截图 `E:/digital-rs-target/round5_shots/`；发现 H1–H4/M1–M3/L1–L6 并已由主代理在 `5f706d7` 修复：交通灯关闭走未保存确认、覆盖层关闭回焦画布/命令面板打开视图自动聚焦、画布仅交互时吞 Esc、覆盖层尺寸按视口钳制、主窗口 DPI 二次缩放修复、外设窗口钳制到根边界、卡诺图角标列宽、命令面板 test runner 关键字、收藏编号、数据编辑器元件校验、Probe 命名信号优先、状态栏锁定/错误本地化；`119b0b8` 加速 `DigFile::circuit` 无 reference 快速路径与 undo/redo `mem::replace`，release 2000 元件 undo p95 32.6→3.2 ms、10k 编辑 undo p95 0.56→0.062 ms）；⑤ **S28** 146 ID 逐项验收核对（**65 已实现待验收 / 74 部分 / 5 未实现 / 2 暂缓 / 0 已验收**，`docs/parity/parity-matrix.md` §1 状态列已重写，逐 ID 报告 `E:/digital-rs-target/round5_acceptance_report.md`）；⑥ **S29** NFR 基准（`nfr_5000` 5000/5000 场景、`nfr_startup` 启动路径、`nfr_bench.py`、DPI 契约 + IME 守卫测试，报告 `E:/digital-rs-target/round5_nfr_report.md`）；⑦ **主代理**：合并 `digital-rs-theme` Apple HIG 新 UI（`54f7018`）并删除 `C:\digital-rs-theme` 与 `E:\digital-rs-theme-target`、修复新 UI 打开电路不居中（`canvas.rs` reset_zoom 居中）、`simulation.rs` AsyncSeq 接线、`compute_pin_names` 子电路缓存（Conway 无头打开 968→~400 ms）、9 个缺失元件实例化（Div/BarrelShifter/ROMDualPort/SwitchDT/Button/DipSwitch/RGBLED/PolarityAwareLED/ButtonLED）、BitSelector 引脚顺序对齐 Java（BitSelect/BitSelect2 HDL 逐字节一致）、剪贴板导线按引脚坐标筛选 + `ClipboardFragment::from_xml/to_xml`、`.fsm`/`.tru` 启动参数、12px 最小字号；⑧ **验证**：`cargo test --workspace` **1050 通过 / 0 失败 / 3 ignored**（1053 项），clippy/fmt/check_docs/check_i18n（738 新 UI 键）/check_lang/gen_tokens 全过，examples 98/98、dig/test 退出码 180/180 无回归，`svg` 34/34、`stats` 188/189、`run` 6/6；便携版 zip 重新打包并冒烟。**最新、最准确的交接状态、已完成 API、遗留缺口（5 个未实现 ID：FILE-10/EDIT-07/EDIT-10/EDIT-11/SIM-12；GUI 导出入口、最近文件菜单、设置 ~20 项、F6 数据表/Data 图、B/G/F7 断点、实时时钟 GUI、FSM 运行高亮、TEST-03 行恢复、Transitions UI、ATF 导出 UI、WASM 示例插件、CLI 7 语言、docu PDF、tag/CHANGELOG、FSM 撤销等）见 `docs/PROJECT.md` §9.8**，与下面旧提示词冲突时以 §9.8 为准；用户 2026-12-25 指示「以后交付给我测试的只需要便携版就好」——只交付 `dist/Digital-RS-0.1.0-portable-win64.zip`；用户 2026-12-25 指示把当前项目使用 `digital-rs-theme` 的新 UI 并删除原项目——已合并并删除 `digital-rs-theme`（`C:\digital-rs-plat` 旧克隆仍在，待用户确认）。
>
> **2026-12-25 第四轮状态补丁（最优先阅读）**：`HEAD = 2f872d0`（已推送 `main`）。第四轮完成（7 个子代理 S17–S23 + 主代理外壳接线）：① **S17–S23 并行补齐**——`e7fd4ab` 表达式/真值表增强（`ExprView`、`TruthView` 输入上限 10/撤销重做/增删输入输出/纯文本/LaTeX/HEX/CSV/精简 CSV/测试用例导出/所有解/行为测试/`.tru`+CSV 打开保存、`ParseErrorAt`/`parse_expression_positioned`、`expression/truth`）、`4f03374` 外设运行时句柄与 `PeriphView`（`PeripheralKind/State/Input/Handle/Instance`、`collect_peripherals`、Probe 行、窗口位置管理）、`03533e7` 视图细节打磨（`FsmView` 真实缩放/拖动/运行高亮、`PluginView`/`HelpView` 搜索 TextInput、`WaveView` 滚轮缩放/平移/光标拖动/概览 scrub、`DataView` 撤销重做/复制粘贴/错误条、`AttrView`/`HdlView` 键盘导航）、`ecb7fe9` `TestEditorView` + `TestRunnerView`、`6086a0d` `FindPanel` + `ViewFavorites` + 锁定模式、`25e5ca5` `ShapeEditorView` + `GenericDialog` + `TutorialView`、`6753015` `hdl_parity`（17 项，GHDL 6.0.0/iverilog 12.0 真实编译仿真 5 电路）、`update.rs` http→https 修复与 19 测试、`bench.py` 扩展与 `surpass.md` §7 实测、`sup01_throughput`；② **主代理**——`4fbbc63` 实现 `RS_FF`/`RS_FF_AS`/`BitCount`/`Seven-Seg`/`Seven-Seg-Hex`/`SixteenSeg`/`LightBulb`/`AsyncSeq`（`stats` 177→**188/189 精确**、0 未支持、1 同错误、0 差异）、`5f7f4d0` 外壳接线全部新视图（命令面板新命令与按组最高分排序、F1/F4–F9/F11 与 Ctrl+0..9 收藏、未保存关闭确认、多窗口、演示模式、锁定、拖放打开、外设视图刷新）、i18n 704 新 UI 键、`2f872d0` CI 失败注解；③ **验证**：`cargo test --workspace` **944 通过 / 0 失败 / 3 ignored**，clippy/fmt/check_docs/check_i18n/check_lang/gen_tokens 全过，examples 98/98、dig/test 退出码 180/180 无回归，`svg` 34/34、`stats` 188/189、`run` 6/6；便携版 zip 重新打包并冒烟。**最新、最准确的交接状态、已完成 API、遗留缺口（9 个新视图与 7 个覆盖层未逐一真机验证、外设视图未真机点击、GUI 更新检查未真机验证、剩余 ANALYSE 项、HDL 泛型导出 14 文件等）见 `docs/PROJECT.md` §9.7**，与下面旧提示词冲突时以 §9.7 为准；用户 2026-12-25 指示「以后交付给我测试的只需要便携版就好」——只交付 `dist/Digital-RS-0.1.0-portable-win64.zip`。
>
> **2026-12-25 凌晨状态补丁（第三轮）**：`HEAD = 47d7c0d`（已推送 `main`）。第三轮完成：① **视图接线**（`42f2554`）——8 个视图控制器（`fsm_view`/`hdl_view`/`truth_view`/`data_view`/`attr_view`/`plugin_view`/`help_view`/`wave_view`，约 7200 行、60 单测）接入 `app.rs` 外壳（工具/帮助菜单、命令面板、覆盖层遮罩 + 淡入上滑、语言切换传播、`ViewMode::Waveform` 改用 `WaveView` 实体）；Tests 视图用 `testing_executor` 真实运行（`TestResult::row_results`）；仿真接入 `Recorder` 波形记录（≤4096 采样 × 64 信号）；远程控制（`RemoteServer` + thread_local Simulation 后端）与检查更新（后台线程轮询）接入；② **S11–S16 并行补齐**（6 个子代理）——`43600da` analysis（真值表分析/依赖/统计/电路生成/GAL/ATF，75 测试）、`4f95151` CLI SVG 图元长尾（`svg` 34/34、`stats` 177/189、`run` 6/6，快照已更新）、`c242a80` 外设接入 `elements::instantiate`（`StepperMotor invertOutput` 默认 true，80 测试）、`c1ed16c` config 未知键保留/`ConfigLoadReport`/损坏备份 + remote 幂等关闭（digital-ui 160 测试）、`47d7c0d` remote Windows 阻塞模式修复 + 端口测试串行化；③ **验证**：`cargo test --workspace` **753 通过 / 0 失败**，clippy/fmt/check_docs/check_i18n（446 新 UI 键）/check_lang/gen_tokens 全过，examples 98/98、dig/test 退出码 180/180 无回归；真机截图确认 Tests 视图、Waveform 视图、工具菜单、命令面板；便携版 zip 重新打包。**最新、最准确的交接状态、已完成 API、遗留缺口（7 个覆盖层未逐一真机验证、视图细节、外设 handle 未暴露给 GUI、剩余 ANALYSE 项等）见 `docs/PROJECT.md` §9.6**，与下面旧提示词冲突时以 §9.6 为准；用户 2026-12-25 指示「以后交付给我测试的只需要便携版就好」——只交付 `dist/Digital-RS-0.1.0-portable-win64.zip`。
>
> **2026-12-24 晚状态补丁（优先阅读）**：`HEAD = 98e89d5`（已推送 `main`）。本轮完成：① **UI 重做**（`ba00724`）——八主题两族（清透·晨/夜、毛玻璃·昼/夜 + 经典墨线/石墨/蓝图/荧光）、玻璃皮肤外壳、交互动效、命令面板/设置/快捷键/关于/Toast、主题切换持久化，真机截图验证；② **M2–M4 并行补齐**（`8f968ef`…`98e89d5`，10 个子代理）——core 波形/数据表/噪声诊断/文本格式化、外设模型 + WASM 插件宿主、FSM、analysis 核心、HDL/HGS、CLI ROM 导入/PNG/ZIP/表格导出/并行测试、打包/CI/基准/原子保存测试；③ **Windows 打包冒烟通过**（`dist/Digital-RS-0.1.0-setup.exe` 4.83 MB、`portable-win64.zip` 7.11 MB）。`cargo test --workspace` **575 通过 / 0 失败**；examples 98/98、dig/test 退出码 180/180 无回归。**最新、最准确的交接状态、已完成 API、遗留缺口（视图组件接线、remote/update 接入、config 可靠性合并、外设接入 `.dig`、剩余 ANALYSE 项等）见 `docs/PROJECT.md` §9.5**，与下面旧提示词冲突时以 §9.5 为准；下面仍保留项目背景、硬约束、命令与历史陷阱。
>
> 使用方式：把下面 ```text 代码块里的全部内容一次性粘贴给新编辑器的首轮对话。本文件比 `docs/PROJECT.md` §12.4 的短版更完整，包含当前真实状态、战略判断、逐切片执行计划、精确命令、验收口径与所有已知陷阱。**优先使用本文件。**

```text
你是 Digital-RS 项目的全权接管开发者。今天（2026-12-23）上一个编辑器额度耗尽，需要你从当前状态无缝继续，自主完成开发、测试、对拍验证、文档进度记录、记忆更新与 Git 提交推送。不要问“要不要继续”，不要列一堆选项让用户做选择题；按下面的判断和顺序直接干。

## 0. 项目是什么、用户是谁、硬约束

- 项目：在 C:\digital-rs 用 Rust + GPUI 0.3 原生重写 Helmut Neemann 的 Digital（逻辑电路设计与仿真器），GPL-3.0。目标是对等原版“一个功能不落”（docs/parity/feature-audit.md 的 146 个 ID），唯一有意功能性偏差是 Java 元件 jar → WASM 插件 ABI（DEVIATION-01）。
- 用户：张淑峰，2026 届应届生、开发者，武汉。沟通风格：要结论 + 依据 + 可执行动作，讨厌铺垫和选择题；每完成一个任务（文档/设计/代码/构建/验收）必须记录进度，供多编辑器协作。Git 提交信息必须用中文描述，保留 `feat(m1):` / `docs(progress):` 等约定式前缀。
- 功能对等是下限，不是上限：用户还要求研究原版实现缺陷并用 Rust/GPUI 换方式超越（docs/design/surpass.md 的 E01–E26、SUP-01…18、偏差候选 D-01…D-04）。三条边界：旧协议冻结（.dig / CLI / 测试语义 / 旧快捷键）；内部重实现须以差分对拍证明等价；任何改变旧可观察结果的候选须登记偏差并经用户确认，未确认前保持原版行为。
- 硬约束：纯原生 GPUI 0.3（不用 WebView/Electron/Tauri/Swing/Java 运行时）；仅 Windows 10/11 x64 交付（PLAT-02/03 macOS/Linux 已按用户决定暂缓，不是缺失）；四主题（墨线 Inkline / 石墨 Graphite / 蓝图 Blueprint / 荧光 Phosphor）令牌唯一来源是 docs/design/tokens.json，视图代码禁止裸色值/魔法数；中文优先 i18n；设计先行（24 张视觉稿已目检）。
- 最多并行 3–5 个子代理，模块边界清晰、阶段性合并；子代理额度可能耗尽，耗尽就自己顺序做。

## 1. 开工前必须按顺序阅读（不要跳过）

1) docs/PROJECT.md —— 背景、需求、硬约束、ADR、架构、环境与工具链坑、§9.1 进度日志、§9.2 已验证/未验证、§9.3 待办、§10.2 原版怪癖与切片实跑确认、§12 接手手册。
2) docs/parity/parity-matrix.md —— §0 对等口径、§1 14 个能力域状态、§2 里程碑 M0–M4 出口条件、§3 偏差登记、§4 证据链、§5 快照；docs/parity/README.md。
3) docs/parity/cli.md（尤其 §9 CLI 契约与退出码）、docs/parity/test-corpus.md（向量语言与两套基线）、docs/parity/feature-audit.md（146 ID 定义）、docs/parity/shortcuts.md、docs/parity/components.csv（241 行元件清单）。
4) docs/design/design-brief.md、docs/design/tokens.json、docs/design/surpass.md（SUP-01…18 与 D-01…D-04）。
5) 跨编辑器记忆：E:\software\WorkBuddy_project\2026-12-22-12-10-31\.workbuddy\memory\MEMORY.md 与 2026-12-23.md（含未写入总文档的调试细节）。
6) 按当前切片读 Java 参考源码：D:\digital-ref\Digital（master d4f2825，只读）与 v0.31 发行包 D:\digital-ref\Digital-v0.31\Digital（examples/、lib/、jar 是行为 oracle）。

## 2. 环境与精确命令（Git Bash；注意路径）

- 仓库 C:\digital-rs，分支 main，origin=https://github.com/zsf0201/digital-rs.git；推送走代理：
  git -c http.proxy=http://127.0.0.1:7897 -c https.proxy=http://127.0.0.1:7897 push origin main
- 每个 cargo 命令前设置：
  export CARGO_TARGET_DIR=E:/digital-rs-target
  export PATH="/c/Users/zhang/.cargo/bin:$PATH"
- 只读参考树：D:/digital-ref/Digital（master d4f2825）；D:/digital-ref/Digital-v0.31/Digital（v0.31 jar/lib/examples）。
- 第一套基线（v0.31 examples 98 文件 / 414 用例）复跑：
  python scripts/check_cli_examples.py --examples "D:/digital-ref/Digital-v0.31/Digital/examples" --exe "E:/digital-rs-target/debug/digital-rs.exe" --baseline docs/parity/tools/test_baseline.json --lib "D:/digital-ref/Digital-v0.31/Digital/lib" --out docs/parity/tools/m1_cli_progress.json
- 第二套基线（master dig/test 216 文件，180 带测试 + 36 无测试）复跑时用同一脚本指向 D:/digital-ref/Digital/src/test/resources/dig/test 与 docs/parity/tools/test_baseline_dig_test.json，输出 docs/parity/tools/m1_dig_test_progress.json。**注意：dig/test 下脚本输出 `passed 176/180` 是正常的，必须看 `exit-code parity: 180/180`**；4 个预期失败退出码为 1/2/2/1。
- 两套基线都必须带 `--lib "D:/digital-ref/Digital-v0.31/Digital/lib"`（不带 lib 时 examples 94/98）；对拍的 oracle 是 Java v0.31 jar 与基线 JSON，不是自己的输出。

## 3. 当前真实状态（2026-12-23，HEAD=a0a8309 及其后文档提交）

**文档口径警告**：parity-matrix.md §1/§5 和 PROJECT.md §3.3/§10.3 里仍留有早期数字（如 86/98、0/146、M2/M3「未开始」），不要把它们当成当前代码状态。以 §9.2 最新验证行、§9.1 最后一行、两份进度 JSON 和下述实测为准，并在后续任务中顺手把过时状态列更新。

已落地 crate：`digital-core`、`digital-formats`、`digital-components`、`digital-hgs`、`digital-cli`；`crates/scene` 与 `crates/app` 仍是 M0 GPUI spike，**未接入新内核/主题令牌**；规划中的 `digital-ui`/`digital-analysis`/`digital-fsm`/`digital-hdl`/`digital-plugin-host` 均尚未建立。

已验证（有证据）：
- `CLI test` v0.31 examples **98/98** 文件 passed、退出码一致 98/98（快照 m1_cli_progress.json）。
- master `dig/test` 180 个带测试文件**退出码 180/180 与 Java 基线一致**（176 通过 + 4 个预期失败精确复现：fet/burn_Error exit 1、switch/burnError exit 2、switch/burn2Error exit 2、transp/crossTestError exit 1）；36 个无测试文件全部 exit 1 `no test cases given`（快照 m1_dig_test_progress.json）。
- `.dig` 无损 XML 往返覆盖 717 文件；事件驱动内核、noise 模式、Delay 重触发、稳态检查、预初始化 resync_buses/resync_dynamic_nets；子电路扁平化（CUSTOM/LAYOUT/DIL/默认形状）；动态开关网络（NFET/PFET/FGNFET/FGPFET/TransGate/Switch/Fuse/单向 FET S→D、稳态 burn/上下拉检查）；Generic 电路解析 + HGS 解释器；第二批 15 个元件；测试 init/memory/program/探针与错误监听时序。
- `cargo test --workspace` **126 全过**；`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`python scripts/check_docs.py`、`python scripts/gen_tokens.py --check`、`cargo build -p digital-rs` 全过。
- 工作树仅有原有未跟踪 `.security/scan-config.json`，不要动它。

**整体进度判断（2026-12-23）**：按 24 周计划加权约 **25%**（M0 100%、M1 ~60%、M2 ~18%、M3 ~4%、M4 0%）；按正式验收口径 **146 ID 中 0 个已验收**。CLI `svg`/`stats`/`run` 已在 `a1da6f5` 实现并对拍，无头仿真与测试后端已接近成型；**当前最大缺口与下一步唯一主战场是 GUI 编辑器主链路与四主题落地（M1 的真正长板）**。

## 4. 接下来该怎么做（明确决策，不要另起炉灶）

**战略判断：停止继续零散补元件。** 再补元件不会缩短交付距离，因为两套 CLI 测试基线已对齐；真正阻塞交付的是「用户打不开、画不了、看不见」的 GUI。执行顺序：

### 第一轮（已完成，`a1da6f5`）：补完 CLI `svg`/`stats`/`run`
- 结果：`svg` combinatorial 33/34 精确（差 `MultiplyTest.dig` 的未实现 Seven-Seg-Hex 图元）、11 开关 × 3 电路 30/30；`stats` 189 示例 169 精确、19 未支持元件、0 差异、`-csv` 2/2；`run` 6/6；`scripts/check_cli_commands.py` 与 `docs/parity/tools/m1_cli_commands_progress.json` 已产出；examples 98/98、dig/test 180/180 无回归。详见 `PROJECT.md` §9.2、`cli.md` §13。
- 遗留（随 M2/M3 补）：SVG 图元长尾（Seven-Seg/Seven-Seg-Hex、LightBulb、DIL/LAYOUT 芯片、Counter 等）与 Rust 侧黄金 CLI 集成测试；`run -preloadProgram` 独立对拍夹具。

### 第二轮（当前从这里开始，主战场，集中全部主力）：M1 GUI 主链路收口
- 目标：让 `crates/app` 真正接入 `digital-core`/`digital-formats`/`digital-components`，而不是 spike。按 `docs/design/design-brief.md` §9 视图树和 `tokens.json` 落地四主题（令牌生成/切换/持久化/对比度）；完成 `.dig` 打开/保存（原子写，SUP-07 基础）、画布渲染/缩放/平移/网格/IEEE↔DIN、选择/放置/连线/撤销/剪贴板主链路、`Ctrl+K` 命令面板、`Ctrl+,` 设置、快捷键与鼠标手势（docs/parity/shortcuts.md）、统一命令栈（SUP-03）、中文优先与语言切换（SUP-13 门禁）。
- 验收：真实 Windows 运行可打开并编辑样例 `.dig`、连线可仿真、可保存并被 Java 打开；截图/日志证明四主题切换不闪白；IME 组合期不触发单键快捷键；常规验证与两套基线无回归；M1 出口条件（parity-matrix.md §2）逐条核对。
- 可并行分工（≤3–5 子代理）：A 主题令牌与 UI 基础组件（digital-ui/tokens）；B 画布几何/编辑命令栈（digital-scene + core 快照）；C 外壳菜单/对话框/命令面板/配置；主代理负责集成、对拍与文档。接口先冻结再并行，阶段性合并。

### 第三轮及以后：M2 → M3 → M4（按里程碑出口推进，不要跳着做）
- M2：补齐剩余元件达 109 内置 + 126 库电路；`F8`/`F11` 测试全链路与编辑器/导出；波形/数据图；FSM-01…05；ANALYSE-01…07/10/11（真值表、Quine-McCluskey、卡诺图、表达式生成与电路生成）；PERIPH-01…04/07/08；SVG 形状长尾（Seven-Seg/DIL/LAYOUT/Counter 等）与 Rust 黄金 CLI 测试。
- M3：HDL-01…09（VHDL/Verilog 导出 + testbench + 外部协同仿真）；GAL/ATF（ANALYSE-08/09）；FILE-08/11 SVG/PNG/ZIP 导出；PERIPH-05/06/09；WASM 插件 ABI 与管理器（DEVIATION-01）；其余 5 语言；`CLI svg/run` 图元/预加载长尾完整化。
- M4：全量对拍清零；真机微软拼音 IME、原生对话框、剪贴板、快捷键与撤销链验收；5000 元件/5000 导线 60 fps 与首窗 260 ms 实测；SUP-01…18 同机实测回填；Windows NSIS 安装包 + 便携 zip + GitHub Actions 仅 Windows 任务冒烟（release 无控制台）；D-01…D-04 先向用户确认再改默认行为。

## 5. 必须遵守的已踩实怪癖与实现陷阱（不要“修正”原版）

详见 docs/PROJECT.md §10.2，重点复述：
- 值模型/执行：Div 除数为 0 按 1；测试按 64 位掩码；CLI 位置参数覆盖 `-circ`；mirror 后再 rotation；Const 默认值 1；Ground/VDD 按 `Bits` 且 VDD=`mask(bits)`、均常量；NFET/PFET 单向均 S→D；非门元件 `inverterConfig` 需独立反相节点；EEPROM/RAMSinglePortSel 的 `D` 为双向；开关 burn/pull 冲突在稳态（Java STEP）报；测试输出格式 `E: 期望 / F: 实际`。
- 错误监听时序：Java `TestExecutor` 在 `model.init()` **之后**才挂 `ERROR_OCCURRED` 监听和 CLI `ErrorDetector`，故 `run_test` 中 `model.init()` 后必须立即调 `Model::clear_init_error_notification()`。init 期 burn 只关模型、测试报 `failed (N%)` exit 1；init 后 burn 报 `failed due to an error` 并被 `ErrorDetector` 二次计错 exit 2。
- ROM 定位：走 `resolve_rom_file`，复刻 Java `FileLocator.locate()` 的同名 basename 回退 `<circuit dir>/<basename>`（Windows 下 `/home/...` 路径不能靠 `is_absolute()` 判断）。
- Generic/HGS：`digital-hgs` 公共 API（ObjRef/Value/Env/Host/Vm::run）已冻结；宿主函数 id 必须 `< 0x4000_0000`，`generic.rs` 已占 0/1/2（addWire/addComponent/setCircuit），HGS 内建 `loadHex`/`loadFile` 桥接占 3/4，**新增宿主函数从 id 10 起分配**；`loadHex` 返回逗号分隔 hex 字符串供 `Data` 使用。`Testcase.hasGenericCode()` = `generic` 原串非空（不 trim）；`global` 首个 GenericCode 跑完即写锁；导线需 `normalize_wires`（WireConsistencyChecker/WireMerger：共线合并 + T 型端点切分）。HGS 已知偏差：模板模式与 `print`/`format` 未实现、运行期错误无 `; line N`、闭包捕获声明时作用域快照、空返回 `:=` 存 `Null`。
- 元件扩展：改开关元件/元件包时同步 `pins.rs`（几何/`is_switch_element`）与 `elements.rs`/`builder.rs`；`RelayDT` 忽略 `relayNormallyClosed`；`Monoflop` 延迟实例化校验唯一全局时钟；`PRNG` 复用 `JavaRandom` LCG；`CounterPreset` `maxValue=0` 取 `mask(bits)`；`PriorityEncoder` 最高索引胜出；`RAMAsync` 同拍先写后读，`BlockRAMDualPort` 上升沿先读后写；`JK_FF_AS` Set 优先于 Clr。
- 不要动工作树原有的未跟踪 `.security/scan-config.json`；不要用 `rm -rf` 之类危险删除；临时调试例用完立刻清理（历史上 `dbg_cpu.rs`、`tmp_dig` 已清）。

## 6. 每个任务的完成定义（逐项照做，缺一不可）

1) 代码/文档完成后跑全套验证：
   - `cargo fmt --all -- --check`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo test --workspace`
   - `python scripts/check_docs.py`
   - `python scripts/gen_tokens.py --check`
   - `cargo build -p digital-rs`
   - v0.31 examples 98 文件 sweep（退出码一致 98/98）
   - master dig/test sweep（exit-code parity 180/180）
   - 若改动 CLI 其他子命令，再跑新增的 CLI 对拍脚本
2) 在 `docs/PROJECT.md` §9.1 追加进度行（日期、任务摘要、产出文件、提交 hash、验证结果），并同步 §9.2/§9.3/§10.2、§12.4 与 `docs/parity/parity-matrix.md` 的状态列、`docs/parity/{cli.md,test-corpus.md}` 与 `docs/parity/tools/*_progress.json`；顺手清理过时数字。
3) 更新 `E:\software\WorkBuddy_project\2026-12-22-12-10-31\.workbuddy\memory\2026-12-23.md`（追加，不覆盖）与同目录 `MEMORY.md`（长期事实）。
4) 用**中文**提交信息提交并推送（保留约定式前缀），例如 `feat(m1): 实现 CLI svg/stats 子命令并对齐 Java 输出`、`docs(progress): 记录 CLI 子命令与 GUI 起始进展`。
5) 用中文向用户汇报：做了什么、验证结果（具体数字）、下一步、需要用户确认的事项。不要写客套开场，不要假装 146 ID 已验收。

## 7. 开放问题（遇到或进入 M4 前必须向用户确认，别自作主张改默认）

- D-01…D-04（docs/design/surpass.md §5）：zh 缺键补中文、启动不自动联网检查更新、自动保存/恢复默认开启、宽位宽 >64 位 opt-in。未确认前保持原版行为。
- Q1 应用显示名/包标识（当前默认 Digital RS / digital-rs.exe / dev.zsf0201.digital-rs）；Q2 配色预设由四主题取代；Q3 不迁移旧 .digital.cfg；Q4 experimental GIF 导出；Q5 MIDI/Telnet 优先级与许可；Q8 docu PDF 许可；Q10 CI/GitHub 发布源；Q12 主题默认策略（跟随系统浅深，首次后记住用户选择）。完整清单见 docs/PROJECT.md §11。
```

## 附：本次交接的文件改动（2026-12-23）

- 新增本文件 `docs/HANDOFF_PROMPT.md`，作为完整详细接管提示词，优先于 `docs/PROJECT.md` §12.4 的短版。
- 同步在 `docs/PROJECT.md` §9.1 追加交接进度行、§12.4 增加指向本文件的说明。
