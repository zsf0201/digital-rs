# 交互巡检（Interaction Audit）

> 2026-12-27 · 对应 `scripts/ui_audit.ps1`、`crates/app/src/audit.rs`、`crates/app/src/app.rs::canvas_input_blocked`

## 为什么需要它

用户反馈的「滚轮穿透」「空电路点运行显示仿真已启动」「设置页滚动改变原理图缩放」这类问题，根因不是某一个页面写错，而是**输入路由没有统一守卫**：

1. GPUI 的 `Hitbox::should_handle_scroll` 对鼠标下**所有**命中盒返回 `true`（用于寻找外层滚动容器），所以画布 `on_scroll` 在弹层/菜单打开时仍会收到滚轮事件——除非弹层用 `.occlude()` 阻断，或画布自己检查输入归属。
2. 根 `on_key_down` 只检查了 `any_overlay_open()` 和两个文本输入，菜单、查找面板等浮层没有统一纳入。
3. 空电路/无选中时没有语义判断，直接 `sim.run()` 并弹 Toast。

因此本轮把「输入归属」收敛成两条统一规则，并用真机巡检脚本守住：

- **画布输入守卫**：`Shell::render` 每帧计算 `canvas_input_blocked(overlay_open, menu_open, demo_mode)` 并写入 `SchematicCanvas::set_input_blocked`；画布在 `on_scroll_wheel` / `on_key_down` 开头直接返回。同时所有弹层/菜单/浮层（`overlay_scrim`、菜单下拉、右键菜单、查找面板、外设窗口）加 `.occlude()`，从命中测试层面阻断穿透。
- **键盘归属**：根 `on_key_down` 在 `any_overlay_open()`、菜单打开、或任意文本输入（标签、元件搜索、查找面板）聚焦时不再触发画布快捷键；Esc 只关闭最上层（确认框 → 演示 → 弹层 → 菜单）。

## 审计日志（`DIGITAL_RS_AUDIT_LOG`）

`crates/app/src/audit.rs` 在设置 `DIGITAL_RS_AUDIT_LOG=<path>` 时把状态迁移逐行追加到文件（未设置时为空操作，不影响发布行为）：

| 事件 | 含义 |
| --- | --- |
| `zoom <factor>` | 画布滚轮缩放（`canvas.rs::on_scroll_wheel`） |
| `view schematic\|waveform\|tests` | 视图切换 |
| `overlay_open` / `overlay_close` | 任意模态弹层打开/关闭 |
| `menu_open` / `menu_close` | 顶部菜单/工具链菜单打开/关闭 |
| `find_open` / `find_close` | 查找面板打开/关闭 |
| `sim_start full` / `sim_start partial <n>` | 全图/部分仿真启动 |
| `sim_stop` / `sim_empty` | 仿真停止 / 空电路运行提示 |
| `toast <text>` | 任意 Toast 文本 |
| `cmd <CommandId>` | 命令分发 |
| `theme <ThemeChoice>` | 主题切换 |
| `audit_open <name>` | 巡检专用启动参数 `DIGITAL_RS_AUDIT_OPEN` 打开指定弹层 |

`DIGITAL_RS_AUDIT_OPEN=<name>` 仅用于巡检：启动时打开指定弹层（`settings`、`palette`、`shortcuts`、`about`、`help`、`tutorial`、`plugin`、`hdl`、`fsm`、`truth`、`analysis`、`data_table`、`graph`、`stats`、`test_runner`、`test_editor`、`shape`、`expr`、`periph`、`export`、`circuit_props`、`atf`、`find`、`attributes`、`data_editor`、`generic`），避免巡检依赖脆弱的菜单坐标。

## 巡检脚本（`scripts/ui_audit.ps1`）

脚本用真实窗口消息（`WM_MOUSEWHEEL`、`WM_KEYDOWN`、`WM_LBUTTONDOWN/UP`）驱动应用，读取审计日志断言不变量：

| 套件 | 断言 |
| --- | --- |
| `overlays` | 对 26 个弹层逐个：打开后滚轮在面板中心与遮罩角落滚动，`zoom` 事件数不变；Esc 后 `overlay_close`（查找面板为 `find_close`） |
| `panels` | 左侧元件库、右侧检查器、工具栏、状态栏上滚轮不产生 `zoom`；画布中心滚轮必须产生 `zoom` |
| `empty` | 空原理图按空格：不出现 `sim_start`，出现 `sim_empty`，无「仿真已启动」Toast；再按空格无 `sim_stop` / 「仿真已停止」Toast |
| `sim` | 载入电路 → `Ctrl+A` 全选 → 空格：`sim_start partial <n>`；停止后点击空白取消选择 → 空格：`sim_start full` |
| `keys` | 设置弹层打开时按 `r`/`Delete`/`Ctrl+A` 不产生任何 `cmd`；Esc 关闭；查找面板输入聚焦时按 `r`/`Delete` 不产生 `cmd`，Esc 关闭 |

运行方式（需要先构建 debug 或 release exe）：

```powershell
cargo build -p digital-rs --locked
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/ui_audit.ps1 `
    -Exe E:\digital-rs-target\debug\digital-rs.exe `
    -Circuit E:\digital-rs-target\test_in_led.dig
```

可选 `-Only overlays|panels|empty|sim|keys|<弹层名>` 只跑某一组；`-OutDir` 保存关键截图（`partial_sim.png`、`overlay_settings.png`、`overlay_palette.png`）。

## 单元测试

- `app::tests::canvas_input_blocked_while_overlay_or_menu_open`：守卫真值表。
- `app::tests::partial_circuit_keeps_selected_elements_and_attached_wires`：部分仿真子电路只保留选中元件与电气相连导线（含 T 型节点/共享端点扩展）。
- `digital-ui::tokens::tests::layout_and_type_tokens_match_design_brief`：字体令牌为随包内置的 Inter / Noto Sans SC。

## 新增交互规则（本轮）

1. **空电路**：`Run` 只提示「原理图为空，没有可仿真的元件」，不创建仿真、不弹「仿真已启动」；`Stop`/`Step`/`Reset` 在空电路上为空操作；未运行时 `Stop` 不弹「仿真已停止」。
2. **部分仿真**：有选中元件时 `Run` 只仿真选中元件及其电气相连导线（`partial_circuit`），Toast 与状态栏显示「部分仿真已启动 (n)」/「部分仿真运行中 (n)」；无选中时运行全图。选中集合变化后再次 `Run` 会按新集合重建；`In` 输入切换与 `Switch` 点击在部分仿真下按索引映射回全图。
3. **标题栏**：移除主题切换胶囊（主题在设置页与命令面板中切换）；最小化/最大化/关闭按钮悬停时以 `SPRING_JELLY` 弹性放大（约 12→16.5px 过冲回落）并显示符号。
4. **字体**：随包内置 Inter（Latin，4 字重）与 Noto Sans SC（中文子集，3 字重），SIL OFL 1.1；`tokens.json` 的 `ui`/`display` 首选 Inter，回退 Noto Sans SC → Microsoft YaHei UI → Segoe UI；画布文本同样带 CJK 回退。
5. **滚轮/键盘归属**：见上。
6. **元件库层级**：分类下元件行缩进 24px（分类标题 chevron 6px / 标签 20px），搜索与库电路行一致。
7. **运行态界面**：工具栏运行按钮运行中显示「运行中」+ 脉冲绿点；画布右上角显示运行态胶囊（步数/部分仿真）；检查器未选中元件时显示运行状态、步数、范围、输入与输出（Out/LED/Probe），不再显示「选择元件、导线」与元件/导线计数；状态栏显示步数与范围、隐藏编辑计数与工具提示。
8. **电流流动动画**：仿真运行中高电平导线绘制移动脉冲（光晕 + 亮核 + 两段尾迹，间距 30px，周期 1.1s），方向由 `wire_flow_dirs` 按输出引脚→输入引脚 BFS 统一；低电平/未仿真导线不绘制。
9. **启动过渡**：点击运行后 420ms 内画布扫光带 + 居中「● 启动仿真…」胶囊淡出 + 顶部 2px 绿色运行指示线，随后进入运行态。
10. **运行中锁定**：编辑/主题命令置灰并拦截（`toast.sim_locked`），设置页主题卡片置灰；运行中仍可选中/查看/平移缩放/切换输入与开关/停止/单步/复位/保存/导出/视图切换。
11. **高刷**：轴对齐线改 quad 绘制、字体对象复用、空查询跳过库搜索；`DIGITAL_RS_FPS_LOG=1` 时审计日志每秒输出 `fps N`（144Hz 实测 143–145）。
12. **元件库展开/收起**：分类标题点击后 190ms 行高裁剪 + 淡入淡出（`ease_standard`）。
13. **交互动画覆盖**：主界面按钮 `spring_hover` + `.active()` 按压；画布右键菜单项弹簧 hover + 入场滑入；`item_picker` 行 hover 弹簧；弹层统一 `fade_slide_in`/`fade_in`。
14. **Liquid Glass 交互高亮**：选中态统一珍珠玻璃（`selection` 底 + `selectionBorder` 银灰轮廓 + `selectionInk` 字 + `selection_shadows` 轻浮阴影），不再使用蓝色选中底；悬停 `hoverGlass` 提亮；按压 `pressedShade` 内阴影 + 0.90 透明度；焦点银色 `focusRing` 柔光；画布选中元件银灰外晕 + 珍珠手柄、选中导线光晕 + 芯线、拖动元件 `dragShadow` 投影。

## 后续可扩展

`docs/quality/ui-quality-gate.md`（工作区中另一份未跟踪的完整方案）给出了更完整的 L0 契约 / L1 探针 / L2 巡检机器人 / L3 门禁设计；本文件与 `scripts/ui_audit.ps1` 是其中「事件作用域隔离（套件 D）+ 语义矩阵（套件 C）」的第一批可运行切片，后续可在此基础上扩展控件覆盖、Monkey 探索与视觉基线。
