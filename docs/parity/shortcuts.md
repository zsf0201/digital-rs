# 快捷键与鼠标交互（Shortcuts & Mouse）

> 依据：master `d4f2825` 源码扫描（`tools/shortcut_scan.txt`、`tools/shortcut_scan.py`）与 `gui/Main.java`、`gui/components/CircuitComponent.java`、`fsm/gui/FSMFrame.java`、`gui/components/table/TableDialog.java`、`gui/components/data/GraphDialog.java` 等文件逐行核对。
> 口径：**原版全部快捷键与鼠标手势都必须可用**（对等）；新设计可**增补**不与原版冲突的快捷键（§8，标注"新增"），并可把原版无快捷键的菜单动作也接入 `Ctrl+K` 命令面板。

## 0. 记号与平台差异

- `Ctrl+X` 表示原版 `ToolTipAction.getCTRLMask()`：Windows/Linux 为 Control，macOS 为 Command（⌘）。下文统一写 `Ctrl`。
- 单字母快捷键（`R`、`F`、`S`、`D`、`T`、`Q`、`P`、`L`、`C`、`V`、`B`、`G`）**只在画布获得焦点时生效**（原版 `enableAcceleratorIn(circuitComponent)`，`WHEN_ANCESTOR_OF_FOCUSED_COMPONENT`）；在文本框、属性对话框、真值表等输入控件中不触发。Rust 版同样以"画布焦点"为作用域，文本输入框优先。
- `Space` 绑定在画布 `InputMap` 上：画布获得焦点时启停仿真；焦点在文本输入控件时不触发。新设计的按钮控件不应抢占画布的 `Space`。
- macOS 的 `SETTINGS_MAC_MOUSE`（"Mac mouse"）：左键+Ctrl = 右键（上下文操作），`isClickModifier` 由 Ctrl 改为 Shift。默认关闭，Windows 不受影响。
- 原版的快捷键没有在菜单里集中注册表，全部散布在各 `ToolTipAction`/`getInputMap()` 中；下表是源码穷举结果。**原版不存在 `Ctrl+,` 打开设置、`Ctrl+Shift+N`、`Ctrl+K` 等快捷键**——新设计新增的快捷键单列在 §8。

## 1. 主窗口全局快捷键

| 快捷键 | 动作（语言键） | 生效条件 / 说明 | 来源 |
|---|---|---|---|
| `Ctrl+N` | 新建电路（`menu_new`） | 窗口内任意焦点；未保存时先确认 | `Main.java:549` |
| `Ctrl+O` | 打开文件（`menu_open`） | 打开对话框可选 `.dig` / `.fsm` / `.tru`（v0.31） | `Main.java:587` |
| `Ctrl+S` | 保存（`menu_save`） | 无文件名时转"另存为" | `Main.java:649` |
| `Ctrl+Z` | 撤销（`menu_undo`） | 画布焦点；置灰时无操作；提示显示"撤销：<操作名>" | `CircuitComponent.java:195` |
| `Ctrl+Y` | 重做（`menu_redo`） | 画布焦点 | `CircuitComponent.java:202` |
| `Ctrl+F` | 查找（`menu_find`） | 聚焦搜索框并高亮匹配元件 | `Main.java:934` |
| `Ctrl+A` | 全选（`menu_selectAll`） | 画布焦点、非锁定 | `CircuitComponent.java:351` |
| `Ctrl+X` | 剪切（`menu_cut`） | 有选中、非锁定、非运行 | `CircuitComponent.java:475` |
| `Ctrl+C` | 复制（`menu_copy`） | 有选中、非锁定、非运行 | `CircuitComponent.java:489` |
| `Ctrl+V` | 粘贴（`menu_paste`） | 剪贴板文本可解析为电路元素；进入插入副本模式 | `CircuitComponent.java:453` |
| `Ctrl+D` | 复制副本（`menu_duplicate`） | 不改系统剪贴板，直接进入副本放置模式 | `CircuitComponent.java:369` |
| `Del` / `Backspace` | 删除选中（`menu_delete`） | 画布焦点、非锁定；FSM 编辑器与真值表同理 | `CircuitComponent.java:233` |
| `F1` | 适应窗口 / 最大化画布（`menu_maximize`） | 画布焦点；重算缩放使整张电路可见 | `Main.java:369` |
| `Ctrl++`（含 `Ctrl+=`、小键盘 `+`） | 放大（`menu_zoomIn`） | 每次 ×1/0.9；`SETTINGS_USE_EQUALS_KEY` 时 `Ctrl+=` 也可 | `Main.java:375–376` |
| `Ctrl+-`（含小键盘 `-`） | 缩小（`menu_zoomOut`） | 每次 ×0.9 | `Main.java:383–384` |
| `F4` | 演示模式开关（`menu_presentationMode`） | 隐藏工具栏/元件树/状态栏等，仅留画布 | `Main.java:435` |
| `F5` | 显示/隐藏元件树（`menu_tree`） | 工具栏复选框联动 | `Main.java:429` |
| `Space` | 启动/停止仿真（`menu_run` / `menu_element`） | 绑定在画布 `InputMap` 上（画布焦点）；`model == null` 时启动，否则停止 | `Main.java:1168` |
| `F8` | 运行当前电路测试（`menu_runTests`） | 有测试向量时；运行中禁用 | `Main.java:1134` |
| `F11` | 运行目录下全部测试（`menu_runAllTests`） | 需要已保存的文件（取所在目录） | `Main.java:1142` |
| `F6` | 数据表（`menu_showDataTable`） | 运行/单步后可用 | `Main.java:1154` |
| `F9` | 分析（`menu_analyse` → 真值表） | 停止状态 | `Main.java:1261` |
| `L` | 重复上次插入（`InsertAction`） | 画布焦点、非运行；无历史时无操作 | `Main.java:293` |
| `C` | 单时钟步进（`doClock`） | 画布焦点、实时时钟未运行；**仅在电路恰有 1 个时钟时有效**；运行态/微步态/停止态语义略不同（停止态相当于翻转时钟并传播，微步态走一个微步） | `Main.java:331–360` |

> 注：`F2` 在主窗口无绑定（真值表对话框内才是"生成电路"）；`F3`、`F10`、`F12` 无绑定。`F7`、`V`、`B`、`G` 的启用依赖仿真状态，见 §4。

## 2. 画布 / 原理图编辑器快捷键（CircuitComponent）

| 快捷键 | 动作 | 语义与细节 |
|---|---|---|
| `R` | 旋转 | 对当前鼠标控制器：放置元件时旋转 90°；选中/悬停元件时旋转；连线时切换方向；`MouseControllerNormal` 下对悬停元件生效 |
| `F` | 翻转导线 | 仅在矩形连线模式（`MouseControllerWireRect`）有拐角时切换拐角方向 |
| `S` | 拆分导线 | 对鼠标悬停的导线在栅格点处插入节点拆为两段（`MouseControllerWireSplit`）；在连线模式中也可用 |
| `D` | 连线模式切换 | 矩形（rect，默认）↔ 对角（diag） |
| `Esc` | 取消/回到普通模式 | 退出放置、连线、框选、移动等所有临时控制器，回到 `MouseControllerNormal` |
| `T` | 放置隧道 | 生成一个 `Tunnel` 进入放置模式，点击放置后可按原版行为弹名称/自动命名 |
| `Q` | 吸管复制（pipetteCopy） | 鼠标悬停的元件复制一份进入放置模式（不修改原元件） |
| `Ctrl+Q` | 吸管替换（pipette） | 将鼠标悬停处的元件替换为同款默认属性元件（保留位置/连线语义按原版 `MouseControllerPipette`），v0.30 新增 |
| `P` | 编程（`menu_programDiode`） | 对可编程元件（`library.isProgrammable`，如 Diode/FGNFET/FGPFET）翻转 `BLOWN`；对 `Switch` 翻转 `CLOSED`；**锁定电路中仍可用** |
| `+` / `-`（含小键盘） | 输入数 / 常量值增减（`PlusMinusAction`） | 悬停元件含 `INPUT_COUNT` 属性（And/Or/XOr/NAnd/NOr…）时增减输入数（受 `min/max` 限制）；`Const` 时值 ±1 并按位宽取模 |
| `Del` / `Backspace` | 删除选中 | 同上 |
| `0`–`9` | 恢复视图（第 n 槽） | 无修饰键；恢复 `Ctrl+n` 保存的缩放/平移（`TransformHolder`） |
| `Ctrl+0`–`Ctrl+9` | 保存视图（第 n 槽） | 写入电路属性 `TransformHolder`（作为一次可撤销修改） |
| `Ctrl+Z` / `Ctrl+Y` | 撤销 / 重做 | 见 §1 |
| `Ctrl+A` | 全选 | 选中所有可移动元素（导线 + 元件） |
| `Ctrl+D` | 复制副本 | 见 §1 |
| `Ctrl+X/C/V` | 剪切/复制/粘贴 | 见 §1 |

> 原版**没有**用方向键移动选中元件的绑定；移动靠鼠标拖动。原版**没有**单独的"镜像"快捷键；镜像（`Keys.MIRROR`）是触发器/单稳态等元件的属性，在属性对话框编辑。

## 3. 元件树面板（F5）与搜索

| 交互 | 行为 |
|---|---|
| 点击/展开树节点 | 显示子目录；目录结构由 `lib/` 文件系统与内置树（`Components`）共同决定 |
| 双击元件 | 插入到画布（等同 `InsertAction`，进入放置模式） |
| 搜索框输入 | 增量过滤元件树（`TextSearchFilter`），匹配名称/关键字/描述 |
| 树右键/工具 | 原版有"按字母排序"等树选项（`gui/components/tree/*`） |
| `defaultTreeSelect` 设置 | 影响元件树默认选中策略（首次插入的默认元件） |
| `L` | 重复上次插入（画布焦点），与树无关 |

> 键盘导航（上下键、回车插入）属树控件基础能力，新设计在 `digital-ui` 的 Library Tree 中保持可用（设计 brief §9）。

## 4. 仿真控制快捷键

| 快捷键 | 动作（语言键） | 状态要求 | 语义 |
|---|---|---|---|
| `Space` | 启动 / 停止 | 画布焦点 | 启动：构建模型、执行 `CHECKBURN`、进入运行态（有实时时钟则启动时钟线程）；停止：`model.close()`，回到编辑态 |
| `V` | 单步 / 微步（`menu_step`） | 运行/微步/单步状态且 `doMicroStep` 可用 | `model.doMicroStep(false)`：推进到一个新的稳定状态（可能跨越多个门延迟） |
| `B` | 运行到断点（微步粒度，`menu_runToBreakMicro`） | 同上 | `model.runToBreakMicro(...)`：一直执行微步直到遇到 `Break` 元件或超时（`RUN_TO_BREAK_TIMEOUT`） |
| `G` | 微步运行（`menu_micro`，实为工具栏"开始（微步）"） | 停止态 | 用微步模式启动仿真（`runModelMicroState`），之后 `V`/`B` 可用 |
| `F7` | 快进到断点（`menu_fast`） | 运行态 | `model.runToBreak(...)`：快速传播到 `Break` 或稳定 |
| `C` | 单时钟步进 `doClock` | 画布焦点、非实时时钟运行 | 翻转唯一时钟并传播（见 §1） |
| `F6` | 数据表 | 运行后 | 按当前事件类型（`STEP` 或 `MICROSTEP`）打开 `ValueTableDialog` |
| `F8` | 运行测试 | 停止态 | 执行全部 `Testcase`，打开 `ValueTableDialog` |
| `F9` | 分析 | 停止态 | `ModelAnalyser` → `TableDialog` |
| `F4` / `F5` | 演示模式 / 元件树 | 任意 | 见 §1 |

> 原版工具栏另有"开始/停止""单步""快进""运行测试""数据表""数据图"按钮；"数据图"（`menu_showDataGraph`）**没有键盘快捷键**。

## 5. FSM 编辑器（FSMFrame / FSMComponent）

### 5.1 键盘

| 快捷键 | 动作 | 来源 |
|---|---|---|
| `Ctrl+N` | 新建 FSM | `FSMFrame.java:199` |
| `Ctrl+O` | 打开 `.fsm` | `FSMFrame.java:211` |
| `Ctrl+S` | 保存 | `FSMFrame.java:233` |
| `F1` | 适应窗口（`fitFSM`） | `FSMFrame.java:355` |
| `Ctrl++`（`Ctrl+=`、小键盘 `+`） | 放大（÷0.9） | `FSMFrame.java:361–364` |
| `Ctrl+-`（小键盘 `-`） | 缩小（×0.9） | `FSMFrame.java:372–374` |
| `Del` / `Backspace` | 删除悬停的状态或迁移 | `FSMComponent.java:167–168` |

其余菜单动作（创建电路、状态迁移表、创建计数器、每状态一位、优化状态编号、导出 SVG、帮助、布局辅助模式）在原版**无快捷键**，仅菜单项。

### 5.2 鼠标（来自 `msg_fsmHelp` 帮助文本，逐条对等）

| 手势 | 动作 |
|---|---|
| 空白处**右键单击** | 新建状态（`msg_fsmNewState`，默认名 `S<n>`，位置在点击处） |
| 在起始状态上**按住右键拖到目标状态** | 创建迁移（`msg_fsmTransition`） |
| 鼠标悬停在状态/迁移上按 `Del`/`Backspace` | 删除该状态或迁移 |
| **左键按住拖动**状态或迁移 | 移动（受当前"布局辅助"模式影响） |
| 在状态或迁移上**右键单击** | 编辑属性（状态：名称/输出值 `values`/初始状态/半径；迁移：条件表达式/路径点） |
| 菜单"布局辅助"三选一 | `fsm_noMove` 无移动 / `fsm_moveTrans` 仅迁移避让 / `fsm_moveStates` 状态+迁移整体整理 |
| 迁移语义 | **无条件迁移只在没有其它条件迁移满足时执行**；若无条件迁移不存在且无条件满足，则停留在当前状态 |

### 5.3 运行联动与对话框

- 电路中 `Probe` 标签以 `.fsm` 结尾时双击/运行时打开对应 FSM 编辑器；v0.31 起运行中高亮当前状态与当前迁移（只读指示，不改文件）。
- `OptimizerDialog`：后台多线程搜索状态编号置换，显示"初始复杂度 / 当前最优"，可取消；对应菜单 `menu_fsm_optimize_state_numbers`。

## 6. 各对话框快捷键

| 对话框 | 快捷键 / 交互 | 来源 |
|---|---|---|
| `AttributeDialog`（元件属性、电路属性） | `Enter` = 默认按钮"确定"；`Esc` = 取消；`F1` 在文本组件间移动焦点（`EditorFactory.addF1Traversal`） | `AttributeDialog.java:200`、`EditorFactory.java:306` |
| `SingleValueDialog`（单值输入） | `Shift+Enter` = 应用（不关闭）；`Esc` = 关闭 | `SingleValueDialog.java:164–169` |
| `ItemPicker`（从多个候选中选择） | `Esc` 关闭；`Enter` 选中并关闭；上下键移动列表选择 | `ItemPicker.java:52–60` |
| `TableDialog`（真值表） | 表格焦点：`0`/`1`/`X` 设置当前单元格（多选时批量）；`F1` 打开卡诺图（`KarnaughMapDialog`）；`F2` 用当前表达式修饰符生成电路；`Ctrl+Z` / `Ctrl+Y` 撤销/重做（独立的表格撤销栈）；其余菜单项（新建表、重排、导出、全部解、生成测试等）无快捷键 | `TableDialog.java:156–160, 299, 345, 358, 557` |
| `KarnaughMapDialog` | 点击单元格切换真值并同步回表；拖动重排变量/单元格（v0.25/0.26）；关闭返回 | `gui/components/karnaugh/*` |
| `GraphDialog`（数据图/示波） | `F1` 适应数据；`Ctrl++` 放大（1.25×，以图宽中心）；`Ctrl+-` 缩小（0.8×） | `GraphDialog.java:145–157` |
| `TerminalDialog`（终端） | `Ctrl+C` 复制终端文本到剪贴板 | `TerminalDialog.java:78` |
| `DataEditor`（ROM/RAM 数据编辑器） | `Ctrl+C` 复制选中区域为文本；`Ctrl+V` 从文本粘贴（格式错误提示 `msg_errorPastingData`）；编辑可撤销 | `DataEditor.java:204, 215` |
| `ExpressionDialog` | `Enter` 确认、`Esc` 取消（标准对话框默认按钮） | `gui/components/expression/ExpressionDialog.java` |
| `TestAllDialog` | 模态进度窗口，运行中可中止（Cancel）；结果表双击行或按 `Space` 打开对应电路 | `gui/components/testing/TestAllDialog.java:60–72` |
| `ValueTableDialog` | 单击结果行可将电路恢复到该测试行的状态（v0.26）；`Esc` 关闭 | `gui/components/testing/ValueTableDialog.java` |
| `ProbeDialog` | 编辑/确认探针目标值；`Esc` 关闭 | `gui/components/ProbeDialog.java` |
| `OptimizerDialog` | Cancel 中止优化搜索 | `fsm/gui/OptimizerDialog.java` |
| `ATFDialog` | 选择器件/封装/生成方式并执行 fitter | `builder/ATF150x/ATFDialog.java` |
| `NumberingWizard` | 向导式引脚编号（下一步/上一步/完成） | `gui/NumberingWizard.java` |
| 通用错误框 `ErrorMessage` | `Esc`/`Enter` 关闭；可复制异常详情 | `de.neemann.gui.ErrorMessage` |

## 7. 鼠标交互（画布）

原版画布由一组 `MouseController` 状态机驱动（`CircuitComponent.java` 内部类）：`Normal`、`InsertElement`、`MoveElement`、`MoveWire`、`WireDiag`、`WireRect`、`WireSplit`、`Select`、`MoveSelected`、`InsertCopied`、`Run`、`ResizeRect`、`Wizard`。

| 场景 | 手势 | 行为 |
|---|---|---|
| 悬停 | 移动鼠标 | 高亮悬停元件（引脚高亮、显示提示）；`SETTINGS_WIRETOOLTIP`/`SHOW_WIRE_BITS` 控制导线位宽提示 |
| 普通模式 · 主键单击元件 | 左键按下-拖动 | 选中并移动该元件（`MoveElement`）；松开时合并进电路，吸附网格 |
| 普通模式 · 主键单击引脚 | 左键点击元件引脚 | 若未按修饰键且未锁定，直接进入矩形连线模式并从该引脚出线 |
| 普通模式 · 主键单击空白 | 左键点击空白 | 进入连线模式（`WireRect`）；若按 `isClickModifier`（默认 Ctrl；macMouse 时 Shift）且点在导线上则进入移动导线模式 |
| 连线 | 左键逐点点击 | 每点一段导线；点击到已有导线或引脚上自动结束并连上；点击空白继续；右键取消回普通模式 |
| 连线 · 修饰键点击导线 | `Ctrl`（或 macMouse 的 `Shift`）点击导线 | 选中该导线并移动（`MoveWire`） |
| 框选 | 左键从空白拖出矩形 | 进入 `MouseControllerSelect`；松开后可：主键点击 = 确认选择回到普通模式；右键点击 = 编辑组（`editGroup`，对选中元件做属性批量编辑）；主键按住拖 = 移动选中（`MoveSelected`）；`Ctrl`（或 macMouse 的 `Shift`）按住拖 = 复制选中（克隆） |
| 框选（矩形元件） | 拖动已有的 `Rectangle`（`DummyElement.RECTDESCRIPTION`） | 调整矩形大小（`ResizeRect`） |
| 平移画布 | 右键按住拖动 / 中键拖动 | 控制器 `dragged()` 返回 false 时由外层滚动面板平移电路（`CircuitScrollPanel`） |
| 缩放 | 鼠标滚轮 | 以鼠标位置为锚点，按 `0.9^rotation` 缩放（每次一格 ±10%）；不按 Ctrl（与多数绘图软件不同，**原版滚轮直接缩放**） |
| 右键单击元件 | 元件上右键 | 打开该元件的 `AttributeDialog`（`editAttributes`）；若为自定义电路，对话框中多一个"打开电路"按钮（`attr_openCircuitLabel`），在受限窗口中打开其源 `.dig` |
| 编辑组 | 框选后右键单击 | 对框选范围内全部元件批量编辑属性（`editGroup`） |
| 放置模式 | 移动鼠标 | 元件/副本跟随鼠标并吸附网格；`R` 旋转；左键放置后视 `Ctrl` 是否按下保持或退出（`MouseControllerInsertElement`/`InsertCopied`；v0.30 起 Ctrl+单击后保持插入模式可连续放置） |
| 放置模式 | 右键 / `Esc` | 取消放置 |
| 运行态 | 左键按下/拖动/松开/单击 | `MouseControllerRun`：把事件转给光标下第一个 `isInteractive()` 的元件（`elementPressed`/`elementDragged`/`elementReleased`/`elementClicked`），如 `Button`、`Switch`、`DipSwitch`、`RotEncoder`、`Keyboard` 等；未点中可交互元件时拖动仍可平移画布 |
| 锁定电路 | 所有编辑手势 | 被忽略（仍可选择查看、运行仿真、按 `P` 编程） |
| 颜色 | — | 画布选中色、悬停色、导线电平色均由主题 token 决定（见设计 brief） |

> 实现要求：Rust 版不复制 Swing 控制器类，但必须把上表每一行映射为 GPUI 中的可测试交互（`digital-ui` 的 canvas interaction 状态机），并在 M4 交互对拍清单中逐项勾选。

## 8. 新设计增补的快捷键（不在原版，仅新增）

| 快捷键 | 动作 | 设计依据 | 冲突检查 |
|---|---|---|---|
| `Ctrl+K` | 命令面板（元件/命令/最近文件，`docs/design/design-brief.md` §9） | 新 UI 核心导航 | 原版无 `Ctrl+K` 绑定 |
| `Ctrl+,` | 打开设置对话框（外观/仿真/编辑器/语言/插件/关于） | 通用桌面惯例 | 原版无绑定；`menu_editSettings` 原本仅菜单可达 |
| `Ctrl+Shift+S` | 另存为 | 通用惯例 | 原版无绑定（`Ctrl+S` 自动转另存） |
| `Ctrl+W` | 关闭当前标签/窗口 | 通用惯例 | 需确认不与原版 `Ctrl+W`（无）冲突 |
| `F2`（主窗口） | 重命名选中标签/隧道（如选中单个带标签元件） | 可选增强，须避开真值表窗口已用 `F2` | 需评审后决定是否纳入 M1 |

> 增补键须避开：`Ctrl+F`（查找）、`Ctrl+C/V/X/A/D/Z/Y`、`Ctrl+N/O/S`、`F1/F4/F5/F6/F7/F8/F9/F11`、单字母 `R F S D T Q P L C V B G`。`Ctrl+K` 仅在画布/主窗口非文本输入焦点时生效（文本框中 `Ctrl+K` 删除到行尾由输入框优先处理）。

## 9. 按键绑定元件 `Button`

- `Button` 的 `Label` 属性若设置且 `mapToKey = true`，标签按 AWT `KeyStroke.getKeyStroke(label.trim())` 语法解析（如 `SPACE`、`UP`、`A`、`ctrl B`、`shift TAB`、`F1`、`ENTER`）并在模型信号上注册按键监听（`Button.java:69`）：按键按下 → 输出 1，松开 → 0。
- 运行态下键盘按下时，若画布/窗口焦点不在文本输入框，按键事件同时可能触发画布快捷键（如 `Space` 启停仿真）；原版按钮监听挂在 Swing `Signal` 的 key binding 上，新实现须保证：**已绑定为按键的按键在仿真运行时优先送给 Button**，或在文档中明确冲突规则。M2 用 `dig` 测试样例对拍。
- 新 UI 中该设置位于 Button 属性对话框"按键映射"字段，并显示解析后的键名预览与语法错误提示。

## 10. 对拍清单（M4 交互验收）

- [ ] §1 全部全局键在对应焦点/状态下行为一致（含禁用条件与置灰）。
- [ ] §2 全部画布键（含 `P` 在锁定电路可用、`+/-` 对 `Const` 取模、`0–9` 视图槽位）。
- [ ] §4 仿真键在 4 种 `State`（停止/运行/单步/实时）下的可用性与语义。
- [ ] §5 FSM 编辑器键盘 + 右键手势 + 布局辅助三模式。
- [ ] §6 每个对话框的 `Enter`/`Esc`/专用键。
- [ ] §7 鼠标状态机：连线（rect/diag/拆分/移动）、框选（确认/移动/复制/编辑组）、平移、滚轮缩放锚点、放置模式连续放置。
- [ ] §9 Button 键绑定标签语法与运行态优先级。
