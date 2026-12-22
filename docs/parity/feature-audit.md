# 功能审计（Feature Audit）

> 基线：Digital master `d4f2825`（2026-11-20），只读参考树 `D:\digital-ref\Digital`。
> 对比版本：v0.31 发行包 `D:\digital-ref\Digital-v0.31\Digital`（`Digital.jar` + `examples/` + `lib/` + `docu/`）。
> 目标：`C:\digital-rs`（Rust / GPUI 0.3，GPL-3.0）——**功能对等（一个功能不落）**，唯一有意偏差见 §15。

本文件回答三个问题：Digital 到底有哪些功能（ID 化）、每项功能在源码里的依据、以及在 Rust 重写中落到哪个里程碑和 crate。
配套文档：

| 文件 | 内容 |
|---|---|
| [`components.csv`](components.csv) | 241 行元件清单：109 个 Java 内置元件 + 126 个库电路 + 6 个 `-inc` 包含片段（含中英文名、帮助文本、目录路径、在三个 `.dig` 语料中的使用次数、备注） |
| [`shortcuts.md`](shortcuts.md) | 快捷键与鼠标交互（主窗口、编辑器、连线、仿真、FSM、各对话框） |
| [`test-corpus.md`](test-corpus.md) | 测试语料与基线运行结果、测试向量语言规范、一致性对拍方案 |
| [`cli.md`](cli.md) | 命令行接口：`test` / `svg` / `stats` / `run`，参数、输出、退出码 |
| [`parity-matrix.md`](parity-matrix.md) | 能力域 × 对等目标 × 里程碑 × 偏差矩阵（总览 + 有意偏差登记） |
| [`tools/`](tools/) | 原始派生数据与采集脚本（`inventory.json`、`shortcut_scan.txt`、`lang_*.tsv`、`test_baseline*.json` 等） |

---

## 0. 方法与口径

**参考源规模**（`src/main/java` 840 个文件 / 101,222 行；`src/test/java` 245 个文件 / 24,528 行）：

| 资产 | 数量 | 说明 |
|---|---:|---|
| `.dig` 文件 | 727 | `src/main/dig` 330（含 `lib/` 132）+ `src/test/resources/dig` 390 + 其余测试资源 7；库电路与 v0.31 逐字节一致（132/132） |
| `.fsm` 文件 | 9 | `src/main/fsm/*.fsm`（v0.31 `examples/fsm` 相同） |
| 内置元件（Java `ElementTypeDescription`） | 109 | 108 个出现在元件树中，1 个（`Diode`）为遗留项 |
| 元件属性键（`Keys`） | 138 | `keys_full.tsv`；每个键有 XML 别名、默认值、是否影响仿真/重绘/需要重启等元数据 |
| 语言 | 7 | en（1634 键）、de（1634）、es（1619）、fr（1616）、it（1535）、pt（1619）、zh（1615）；zh 缺 19 键（`lang_missing.tsv`） |
| Java 测试类 | 245 | 含 `integration/TestExamples`、`TestRunToBreak`、`VerilogSimulatorTest`（需 iverilog）、`VHDLSimulatorTest`（需 ghdl）等 |

**ID 约定**：`域-序号`。域：`FILE` 文件/格式、`EDIT` 编辑器、`SIM` 仿真、`COMP` 元件（细目见 `components.csv`）、`PERIPH` 显示与外设、`TEST` 测试、`ANALYSE` 分析与综合、`FSM` 状态机、`HDL` 硬件描述语言、`EXT` 外部工具、`CLI` 命令行、`GUI` 外壳与对话框、`I18N` 语言与外观、`PLAT` 平台发布、`NFR` 非功能。

**优先级**：P0 = 缺了就不是 Digital（M1 必须）；P1 = 核心体验/主要功能（M2）；P2 = 进阶/长尾（M3，最迟 M4 收尾）。
**里程碑**：M1（wk3–6 内核+`.dig`+编辑器+基础元件+四主题）、M2（wk7–12 全元件/74xx/存储/CPU/波形/测试/FSM/分析与综合）、M3（wk13–18 HDL/JEDEC/GAL/ATF/SVG/TCP/通用电路/WASM 插件/i18n/示例）、M4（wk19–24 对拍/性能/Windows 打包与发布；macOS/Linux 暂缓，用户 2026-12-22）。
**Crate**：`digital-core`、`digital-components`、`digital-analysis`、`digital-fsm`、`digital-hdl`、`digital-formats`、`digital-scene`、`digital-ui`、`digital-cli`、`digital-app`、`digital-plugin-host`（沿用已批准的 crate 划分；现有 `crates/scene` 渲染基础保持独立，不承载业务语义）。

**"对等"的验收口径**：同一输入（`.dig`/`.fsm`/测试向量/CLI 参数）在 Digital 与 `digital-rs` 上产出**语义一致**的结果——电路文件可双向打开且往返不丢信息；测试向量通过/失败结论与失败行号一致（仅文案与视觉呈现按新设计）；CLI 退出码与文本协议一致；图元/引脚/连接语义与仿真值一致。像素级外观**不要求**一致（UI 全面重设计，见 `docs/design/design-brief.md`）。

---

## 1. 文件与格式（FILE）

| ID | 功能 | 源码依据 | 验收要点 | 优先级 | 里程碑 | Crate |
|---|---|---|---|---|---|---|
| FILE-01 | `.dig` 读写（XStream XML，`<circuit>`，`<version>1</version>`） | `draw/elements/Circuit.java`、`XStreamValid`、`draw/elements/*` | 能打开全部 727 个语料 `.dig`；写出的文件能被 Digital 打开且往返语义等价（元件、属性、位置、旋转、导线、`<measurementOrdering>`、测试数据）。元素属性按 XStream 类型标签（`string`/`int`/`long`/`boolean`/`dataString`/`awt-color`/`shapeType`/`inverterConfig`/`rotation`/`data`/`romList`/`roms`/`storedRoms`/自定义图形 `drawables`/`pins`/`poly`/`circle` 等）读写，**未知键必须原样保留**。 | P0 | M1 | digital-formats |
| FILE-02 | 电路级属性（`<attributes>`） | `Circuit.java`、`Keys.java`、`AttributeDialog`（"电路专用设置"） | 形状 `shapeType`（Simple/Layout/DIL/Minimized…）、宽度、描述、背景色、`lockedMode`、ROM 列表与内容（`romList`/`roms`/`storedRoms`/`dataString`）、预加载程序（`PRELOAD_PROGRAM`/`PROGRAM_TO_PRELOAD`/`BIG_ENDIAN`）、`measurementOrdering`、视图收藏 `TransformHolder` 等全部可编辑、可持久化。 | P0 | M1（ROM/预加载 M2） | digital-formats |
| FILE-03 | `.fsm` 状态机文件（`<fsm><states>…<transitions>`） | `fsm/FSM.java`、`State.java`、`Transition.java`、`FSMComponent.java` | 读写 v0.31/master 的 9 个示例及任意新建 FSM：状态（名、位置、半径、`isInitial`、`initialAngle`、输出值 `values`）、迁移（条件、位置点列、目标）、文件往返无损；未知字段保留。 | P1 | M2 | digital-formats / digital-fsm |
| FILE-04 | 真值表文件 `.tru` | `TableDialog.openFile/save`、`undo/UndoManager` + `Copyable` | `.tru`（TruthTable 的 XStream XML）可打开/保存；命令行传入 `.tru` 直接打开真值表窗口（`Main.main`）。 | P1 | M2 | digital-formats / digital-analysis |
| FILE-05 | 元件库目录与 `-inc` 包含片段 | `draw/library/ElementLibrary.java`、`ElementLibraryFolder`、`ResolveGenerics`、`GenericCode`/`GenericInitCode` | 从可执行文件旁 `lib/`（或设置的自定义库路径）递归加载 `.dig`，按目录成树；`*-inc.dig` 为通用电路包含片段而非元件；库缺失/损坏时给可操作错误。 | P0 | M1 | digital-formats / digital-app |
| FILE-06 | 自定义/外部元件库（`lib/` 路径设置、jar 元件库） | `Keys.SETTINGS_LIBRARY_PATH`、`JarComponentManager.java`、`ElementLibrary.setRootFilePath` | 自定义 `lib` 目录可用；**Java 元件 jar 不再加载**，由 WASM 插件 ABI 取代（唯一有意偏差，§15）。 | P1 | M1（目录）/ M3（WASM） | digital-plugin-host |
| FILE-07 | ROM/RAM 数据导入（Logisim hex、Intel HEX、原始二进制） | `core/memory/importer/Importer.java`：`.hex` 先试 `LogisimReader` 再回退 `IntelHexReader`，其它扩展名按 `BinReader`；`DataFieldValueArray` 按位宽拆分；`bigEndian` 可选 | 16 位例：`"Hello World!"` 拆成 16 位字序与 Java 一致；Intel HEX 记录类型（数据/EOF/扩展地址）正确；奇数字节、越界、校验和错误有明确报错；`ProgramMemoryLoader`（预加载程序到 ROM）同样走该导入器并经 `FileLocator` 相对 `.dig` 解析路径。 | P1 | M2 | digital-formats |
| FILE-08 | 导出 SVG | `cli/SVGExport.java`、`draw/graphics/Export.java`、`GraphicSVG`、`SVGSettings` | 与 CLI `svg` 同一实现：`-ieee`、`-LaTeX`、`-pinsInMathMode`、`-hideTest`、`-noShapeFilling`、`-smallIO`、`-noPinMarker`、`-thinnerLines`、`-highContrast`、`-monochrome`；导出边界为图元包围盒；空电路报错 `err_circuitContainsNoComponents`；GUI 内"SVG 导出设置"对话框与 CLI 参数同源。 | P1 | M3 | digital-formats / digital-scene |
| FILE-09 | 导出 PNG（小图 1× / 大图 2×） | `Main.java` `menu_exportPNGSmall/PNGLarge`（`GraphicsImage(out, "PNG", 1)` / `2`） | 1×/2× 缩放导出 PNG，隐藏测试元件选项与 SVG 一致（`Export(circuit, factory, hideTests)`）。 | P1 | M2 | digital-scene |
| FILE-10 | 导出动画 GIF（实验模式） | `draw/gif/GifExporter.java`、`GifSequenceWriter`；仅 `Main` 以 `experimental` 参数启动时出现 | 实验功能：录制仿真过程为 GIF（帧率/位数等对话框选项）。可放在 M4 补齐。 | P2 | M4 | digital-formats |
| FILE-11 | 导出 ZIP（打包电路及依赖） | `gui/ExportZipAction.java`、`MANIFEST.TXT`（`Main-Circuit: <name>`） | 把当前 `.dig`、其引用的自定义子电路 `.dig`、以及电路/元件属性中引用的外部文件（ROM hex、外部 HDL 文件等）平铺进一个 zip，并写 `MANIFEST.TXT`。 | P2 | M3 | digital-formats |
| FILE-12 | 最近文件历史 + "在新窗口打开最近文件" | `gui/FileHistory.java`、`Main.java` `menu_openRecent` / `menu_openRecentNewWindow` | 最近文件列表持久化、不存在条目剔除/置灰；新窗口打开最近文件。 | P1 | M1 | digital-app |
| FILE-13 | 命令行启动参数 | `Main.main`：第一个存在的文件参数——`.fsm` 进 FSM 编辑器、`.tru` 进真值表、其余进主窗口；`experimental` 开启实验模式 | 启动参数行为一致；无参数且首次运行（`SETTINGS_SHOW_TUTORIAL`）弹出教程对话框。 | P1 | M1 | digital-app |
| FILE-14 | 配置文件与窗口位置 | `gui/Settings.java`、`Keys.SETTINGS_*`、`WindowSizeStorage`、`WindowPosManager` | 设置项（外观/仿真/编辑器/语言/工具链路径等，约 30 项，见 §12）、窗口尺寸位置、对话框位置全部持久化。**存储介质改为跨平台配置文件**（Java 用 `java.util.prefs`，v0.31 起支持 `XDG_CONFIG_HOME`），键名与语义保持可读映射；不要求读取 Java Preferences 二进制。 | P1 | M1 | digital-app |
| FILE-15 | 文件关联与打开方式 | 发行包 `Digital.exe`（Launch4j）、`TestLicenseNotice`、平台集成 | Windows 安装包注册 `.dig`/`.fsm` 关联（可选），"打开方式"传入文件路径可正常打开；macOS/Linux 同等（M4）。 | P2 | M4 | digital-app (packaging) |

---

## 2. 原理图编辑器（EDIT）

| ID | 功能 | 源码依据 | 验收要点 | 优先级 | 里程碑 | Crate |
|---|---|---|---|---|---|---|
| EDIT-01 | 画布渲染与变换（缩放、平移、适应窗口、键盘缩放） | `CircuitComponent.java`、`CircuitScrollPanel.java`、`Transform*` | 网格对齐（`SETTINGS_GRID` 可关）、IEEE/德式符号切换、导线与引脚高亮、`fitCircuit`（F1）、`Ctrl +/-`、滚轮/触控板缩放、粗/细线、字体缩放。 | P0 | M1 | digital-ui / digital-scene |
| EDIT-02 | 选择：单击、框选（矩形选择）、Shift/Ctrl 增减选、全选 `Ctrl+A` | `CircuitComponent.java`、`MouseController*`、`ModifyMoveSelected` | 选中高亮、拖动移动、框选方向（左→右/右→左是否含接触，按原版行为对拍）；选中导线端点可拖动改线（端点选择）。 | P0 | M1 | digital-ui |
| EDIT-03 | 放置元件：元件树双击/拖放、`ItemPicker` 键盘选择、插入模式旋转 `R`、自动连线到悬停引脚、按 `L` 重复上次插入 | `gui/InsertAction.java`、`InsertHistory.java`、`LibrarySelector`、`ItemPicker`、`CircuitComponent` 的 `MouseControllerInsert*` | 元件树（F5 可隐藏）搜索/过滤（`TextSearchFilter`）、`defaultTreeSelect` 设置、`R` 旋转、Ctrl+单击放置后保持插入模式可连续放置（v0.30）、放置时点击已有引脚自动补导线、`L` 重复上次插入。 | P0 | M1 | digital-ui |
| EDIT-04 | 连线：绘制导线、折线/对角模式（`D` 切换）、翻转（`F`）、拆分导线（`S`）、导线合并与清理、超出端点自动吸附 | `CircuitComponent.java`（`MouseControllerWireRect`/`MouseControllerWireDiag`）、`draw/elements/Wire.java`、`WireMerger`、`WireConsistencyChecker` | 导线以网格为单位；直角（rect）与对角（diag）两种模式；`F` 切换拐弯方向；`S` 在点击处把一条线拆成两段；删除导线；拖动导线段；连接点/隧道语义清晰；悬停显示线宽/位宽提示（`SETTINGS_WIRETOOLTIP`/`SETTINGS_SHOW_WIRE_BITS`）。 | P0 | M1 | digital-ui / digital-core |
| EDIT-05 | 删除（`Del`/`Backspace`）、撤销/重做（`Ctrl+Z`/`Ctrl+Y`）、修改栈合并与提示 | `CircuitComponent.java`、`undo/UndoManager.java`、`gui/components/modification/*`（16 个 Modification 类） | 所有编辑操作可撤销/重做；工具提示显示"撤销：<操作名>"；置灰态正确；保存点/脏标记与"关闭前确认保存"（`ClosingWindowListener.checkForSave`）。 | P0 | M1 | digital-ui |
| EDIT-06 | 剪贴板：剪切/复制/粘贴（`Ctrl+X/C/V`）、复制副本（`Ctrl+D`，不改剪贴板）、`menu_insertAsNew`（把剪贴板文本中的电路粘贴为新窗口）、`DataEditor` 内的复制粘贴 | `CircuitTransferable.java`、`CircuitComponent.java`、`Main.java` `menu_insertAsNew`、`DataEditor` | 系统剪贴板往返（`CircuitTransferable` + 纯文本回退），跨窗口/跨实例粘贴；粘贴内容不合法时提示 `msg_clipboardContainsNoImportableData`；粘贴时标签重命名（`CopiedElementLabelRenamer`）。 | P0 | M1（`insertAsNew` M2） | digital-ui / digital-app |
| EDIT-07 | 用鼠标取色/吸管：`Q` 复制鼠标所指元件用于放置、`Ctrl+Q` 以"取色"方式替换选中/悬停元件 | `CircuitComponent.java` 383–408、`MouseControllerPipette*` | `Q` = pipetteCopy（复制该元件并进入放置模式）；`Ctrl+Q` = pipette（把已有元件替换为同款但保留连线/位置）；v0.30 新增。 | P1 | M1 | digital-ui |
| EDIT-08 | 隧道：`T` 插入隧道，输入名称（不区分大小写？按原版），跨页连接；隧道重命名对话框（`SETTINGS_SHOW_TUNNEL_RENAME_DIALOG`）、`SETTINGS_RENAME_LABELS` 联动重命名 | `keys.tsv` `NETNAME`、`Modify*`、`CircuitModifier`、`WindowPosManager` | 同名隧道等价电气连接（位宽取最宽或按规则），未配对隧道告警/报错文本对齐；重命名时联动修改相连标签的选项。 | P0 | M1 | digital-core / digital-ui |
| EDIT-09 | 元件属性对话框（`AttributeDialog`）+ 对话框内的帮助/提示、`Esc` 取消、`Enter` 确定 | `gui/components/AttributeDialog.java`、`ElementHelpDialog.java`、`EditorFactory` | 每个元件的属性按 `Keys` 元数据生成编辑器：整数（带范围/下拉选项）、布尔、位宽、文本、颜色、`ColorSchemeEditor`、`DataEditor`（十六进制数据编辑）、多行代码（行号 `TextLineNumber`）、文件选择、`InverterConfig`（输入反相）等；实时校验与默认值恢复。 | P0 | M1 | digital-ui |
| EDIT-10 | 标签与编号工具：输入/输出标签、`LabelGenerator`（Address）、`NumberingWizard` 引脚编号向导、添加/移除 IO 前缀、移除引脚编号、添加电源（`menu_addPowerSupply`）、"标签化引脚"（`menu_labelPins`） | `Main.java` 913–1060、`gui/NumberingWizard.java`、`LabelGenerator.java` | 特殊菜单中的批量操作全部保留，选中范围与前置条件（只对 In/Out 等）一致。 | P1 | M2 | digital-ui |
| EDIT-11 | 测量顺序（`menu_orderMeasurements`）、输入/输出排序（`orderInputs/orderOutputs`）、`ElementOrderer`、`OrderMerger` | `Main.java` 795–830、`ElementOrderer.java`、`OrderMerger.java` | 通过鼠标点击顺序调整表格列顺序；与 `measurementOrdering` 持久化。 | P1 | M2 | digital-ui |
| EDIT-12 | 查找（`Ctrl+F`）：按标签/描述搜索并高亮匹配元件，`SearchTextField` 搜索历史/清除 | `Main.java` 934、`SearchTextField.java`、`TextSearchFilter.java` | 增量搜索、高亮全部匹配、`Esc` 取消高亮；`Ctrl+F` 聚焦搜索框。 | P1 | M1 | digital-ui |
| EDIT-13 | 视图：主工具栏、最大化按钮（`menu_maximize`）、视图菜单（缩放、网格、IEEE 形状、演示模式等）、演示模式（F4，隐藏非画布元素）、元件树面板（F5）、子电路编辑入口（自定义电路元件属性对话框的"打开电路"按钮 `attr_openCircuitLabel`，以受限窗口打开子电路源文件） | `Main.java` `createViewMenu`、`CircuitComponent.editVisualElement`（`attr_openCircuitLabel`）、`MainBuilder.denyMostFileActions` | 演示模式（F4）下的可用操作集合与原版一致；自定义电路属性对话框有"打开电路"按钮并正确打开源 `.dig`（只读/受限文件操作）；测试总览 `TestAllDialog` 中双击结果行或按 `Space` 打开对应电路。 | P1 | M1 | digital-ui |
| EDIT-14 | 收藏/固定视图位置（`Ctrl+1..9` 保存电路属性里的变换，`1..9` 恢复） | `CircuitComponent.java` 300–326、`TransformHolder` | 数字键快速定位到预设缩放/位置；与 `.dig` 属性 `TransformHolder` 兼容。 | P2 | M2 | digital-ui |
| EDIT-15 | 自定义图形与形状：`CustomShapeEditor`、SVG 导入（`draw/shapes/custom/svg/SvgImporter`）、`shapeType=Layout/Minimized/Simple`、DIL 形状、自定义电路"以新元件插入"（`menu_insertAsNew`） | `draw/shapes/custom/*`、`draw/shapes/CustomCircuitShapeType`、`MinimizedShape`、`DILShape` | 自定义电路外部形状：Layout（按子电路内 IO 位置自动生成引脚）、Simple、DIL（74xx 风格引脚编号）、Minimized（v0.31 新增的迷你矩形）；Subcircuit 导出为带 svg 模板的 `CustomShape`；SVG 模板解析器兼容原版语法。 | P1 | M2 | digital-scene / digital-formats |
| EDIT-16 | 通用电路（Generic）实例化：`GenericCode`/`GenericInitCode` 参数、`ResolveGenerics` 生成具体电路、属性对话框"新建具体电路"按钮（`attr_createConcreteCircuit`） | `draw/library/ResolveGenerics.java`、`GenericCode.java`、`GenericInitCode.java`、`lang_flat.tsv` `attr_createConcreteCircuit*` | 对 `lib` 中 22 个 `generic/*.dig` 全部能打开、改参数并实例化；生成的具体电路可保存/测试；通用电路嵌套与初始化代码（`GenericInitCode`）行为一致。 | P1 | M3 | digital-core / digital-formats |
| EDIT-17 | 只读/锁定电路（电路属性 `lockedMode`，`Keys.LOCKED_MODE`）、编辑保护 | `Keys.LOCKED_MODE`、`CircuitModifier` | 锁定后阻止结构编辑（仍可运行仿真），与 74xx 库电路一致；属性对话框中可切换。 | P1 | M1 | digital-ui |
| EDIT-18 | 编辑辅助：复制时保留/重命名标签、移动时交换元件（`OrderMerger`）、右键上下文（若有）、输入模式（`In`）的事件/属性 | `ModifyMoveSelected`、`CopiedElementLabelRenamer`、`Keys.java` | 拖动元件覆盖到另一同型元件时交换位置；其余按原版。 | P2 | M2 | digital-ui |
| EDIT-19 | 数据编辑器 `DataEditor`（ROM/RAM/EEPROM/寄存器初始数据）：十六进制编辑、行列/地址、复制/粘贴（`Ctrl+C/V`）、撤销、导入/导出（hex/bin）、填充 | `gui/components/DataEditor.java`、`ROMEditorDialog.java`、`DataField.java` | 16/8/32 位宽适配；修改即时写回属性（`dataString`）；与数字电路测试结果可对拍。 | P1 | M2 | digital-ui |
| EDIT-20 | 文本格式化引擎（标签/文本的 `~` 上划线、`_{}` 下标、`^{}` 上标、`\` 转义如 `\_`；纯文本 / LaTeX / SVG 三种输出格式；v0.25 重写，v0.18 新增） | `draw/graphics/text/*`（Parser、Formatter：PlainTextFormatter/LaTeXFormatter/SVGFormatter/GraphicsFormatter、ExpressionToText）、`SETTINGS_EXPRESSION_FORMAT` | 标签如 `~Q_{n+1}^1` 在画布、SVG（含 `-LaTeX`/`-pinsInMathMode`）、真值表 LaTeX 导出中渲染一致；转义规则与原版一致。 | P1 | M2 | digital-scene / digital-analysis |
| EDIT-21 | 库元件"基本门/触发器"符号切换与镜像：`InverterConfig` 可视化、旋转 4 方向、镜像选项（v0.24 "mirroring option for some components"） | `draw/elements/VisualElement.java`、`Rotation.java`、`Keys.ROTATE`（xml `rotation`）、`Keys.MIRROR`（xml `mirror`） | `.dig` 中保存的旋转/镜像/反相配置能在新画布中按相同引脚位置还原。 | P0 | M1 | digital-scene |

---

## 3. 仿真内核（SIM）

| ID | 功能 | 源码依据 | 验收要点 | 优先级 | 里程碑 | Crate |
|---|---|---|---|---|---|---|
| SIM-01 | 值模型：每信号多比特 + 每比特 0/1/X/Z（`ObservableValue`、`Value`、`Bits`） | `core/ObservableValue.java`、`core/Value.java`、`core/Bits.java` | 位宽 1..64（及按原版限制）；X/Z 传播语义（与门 0&X=0、1&X=X、Z 处理等）；`ValueFormatter`（二进制/十进制/十六进制/有符号/字符、`IntFormat`）。 | P0 | M1 | digital-core |
| SIM-02 | 事件驱动仿真循环：`Model`、`Node`、观察者、`SyncAccess`、`modify`/`doStep`、稳定化 | `core/Model.java`、`Node.java`、`Observable*.java`、`Signal.java`、`ModelEventType` | 门级事件队列语义与原版一致（含零延迟节点与延迟节点 `NodeWithoutDelay`、`Delay` 元件的小延迟）；`MicroStep` 可单步；`Model.close()` 清理资源/停时钟。 | P0 | M1 | digital-core |
| SIM-03 | 模型构建：`ModelCreator`、`ModelEntry`、`Net`/`NetList`、导线合并、隧道合并、总线（`core/wiring/bus/*`）、驱动/高阻/短路检测 | `draw/model/ModelCreator.java`、`NetList.java`、`core/wiring/bus/*`、`ErrorDetector.java` | 同名网络合并规则（导线接点、隧道名、Splitter 位段、`InverterConfig` 输入反相）；同一网络多驱动报 `err_...` 短路错误；上拉+下拉同网报错（`cannot connect pull-up and pull-down...`）；高阻 Z 与总线解析；`BurnException`（烧录检查）语义。 | P0 | M1 | digital-core |
| SIM-04 | 交互仿真控制：`Space` 启停（含实时时钟/单步模式切换）、`V` 微步、`B` 运行到断点（微步）、`G` 微步运行、`F7` 快进到断点、`C` 单时钟步进、`F6` 数据表、`F8` 运行测试、`F11` 全部测试 | `Main.java` 1100–1170、`gui/state/*`、`RealTimeClock.java`、`Model.runToBreak*` | `StateManager` 状态机（编辑/运行/单步/实时时钟运行中）下按钮启用/置灰一致；实时时钟（`Clock` 频率）线程驱动；运行中禁止编辑；振荡检测与恢复（`recoverFromOscillation`，v0.31 新增）；超时/最大步数（`SETTINGS_MAX_STEP_COUNT`）处理。 | P0 | M1（实时时钟与振荡 M2） | digital-core / digital-ui |
| SIM-05 | 单步/微步语义：`doMicroStep` 逐门推进；`Break`、`Stop` 元件；`AsyncSeq` 异步时序；`Reset` | `core/wiring/Break.java`、`Stop.java`、`AsyncSeq.java`、`core/wiring/Reset.java`、`_ctx_misc3.txt` | `Break` 在 run-to-break 时停住；`Stop` 停止仿真；`Reset` 在启动时把相连触发器/存储器复位；`AsyncSeq` 在异步时序下提供确定行为；各元件与 `TestRunToBreak` 用例对拍。 | P1 | M2 | digital-core / digital-components |
| SIM-06 | 导线/引脚状态标注：运行中显示导线逻辑电平（0/1/X/Z 与线宽），`SETTINGS_SHOW_WIRE_BITS` 控制是否显示位宽数值 | `CircuitComponent` 的 `IOState`、`draw/elements/IOState.java`、`Keys.SETTINGS_SHOW_WIRE_BITS` | 运行/暂停时按主题色正确着色（四主题）；大位宽总线显示规则与数字格式设置一致。 | P1 | M1 | digital-ui / digital-scene |
| SIM-07 | 测量：`F6` 数据表（`ValueTableDialog` / `ValueTable` / `ValueTableModel` / `ValueTableObserver`）、`Data`/`ScopeTrigger` 数据图（`GraphDialog`/`GraphComponent`/`DataPlotter`） | `gui/components/data/*`、`data/*`、`gui/components/testing/ValueTableDialog.java` | 运行/单步/微步时记录所选信号；数据表列顺序可拖拽（`ModifyMeasurementOrdering`）；数据图（示波）：`F1` 适应、`Ctrl +/-` 缩放、按通道/边沿触发、图例与游标读数、可在测量图中禁用 LED/IO（v0.31）。逐项以原版 `GraphComponent` 行为对拍。 | P1 | M2 | digital-ui |
| SIM-08 | 烧录/检查阶段（`CHECKBURN`）：Fuse/Diode/FGFET 编程（`P`）、`restoreAllFuses`、`CHECKBURN` 观察者、`BurnException` | `core/pld/Diode*.java`、`core/switching/Fuse.java`、`FGNFET/FGPFET`、`ModifyAttribute(Keys.CLOSED)`、`core/BurnException.java` | 编辑态 `P` 可编程/擦除选中二极管与 FGFET 的电荷、烧断保险丝；启动仿真时执行烧录检查（`TestExamples` 中 `*Error.dig` 用例）；`menu_restoreAllFuses` 恢复所有保险丝。 | P1 | M2 | digital-components / digital-core |
| SIM-09 | 速度测试（`SpeedTest`、"分析 → 速度测试"）与统计（`Statistics`，`F9` 分析对话框、`stats` CLI） | `core/SpeedTest.java`、`core/stats/Statistics.java`、`gui/StatsDialog.java` | 速度测试结果以 kHz/MHz 显示（与机器性能相关，仅需存在且不崩）；统计表格按元件类型/数量/引脚统计，CSV 列与原版一致（`cli.md`）。 | P2 | M2 | digital-core / digital-app |
| SIM-10 | 异常与诊断：节点异常 `NodeException`、`PinException`、`BacktrackException`（模型构建回溯）、位置化报错（`ExceptionWithOrigin`）、错误对话框与"复制错误" | `core/NodeException.java`、`ExceptionWithOrigin.java`、`ErrorMessage` | 报错文本结构（中文文案以我们的 i18n 为准，但错误类别/定位信息一致）：指出元件/引脚/子电路文件；模型构建失败不留下半初始化状态。 | P1 | M1 | digital-core |
| SIM-11 | 实时时钟/外部实时仿真线程（`RealTimeClock`，`Clock.frequency`）、多个快速时钟报错 | `draw/model/RealTimeClock.java`、`Main.java`、`cli/Runner.java` | 单/多时钟实时运行；>1 个高频时钟报 `err_moreThanOneFastClock`；启动/停止不泄漏线程。 | P1 | M2 | digital-core |
| SIM-12 | `GlobalValues`（全局命名值）与模型级属性（如 `maxStepCount`、`recoverFromOscillation` 等） | `core/GlobalValues.java`、`Keys.SETTINGS_*` 仿真类 | 按原版语义实现（全局常量/变量用于表达式或 `P` 编程）。 | P2 | M2 | digital-core |

---

## 4. 元件库（COMP）

完整清单见 [`components.csv`](components.csv)（241 行 = 109 内置 + 126 库电路 + 6 `-inc` 片段，含每个元件的中英文名、帮助、目录位置、使用次数）。这里只列总账与实施要点。

| ID | 功能 | 源码依据 | 验收要点 | 优先级 | 里程碑 | Crate |
|---|---|---|---|---|---|---|
| COMP-01 | 逻辑门：And/NAnd/Or/NOr/XOr/XNOr/Not/LookUpTable；可选输入数、输入反相（`InverterConfig`）、位宽（逐位运算）、门输入高阻→未定义（X） | `core/basic/*`、`core/InverterConfig`、`LookUpTable` | 1..N 输入；总线逐位与/或/非/异或；输入反相配置在符号上显示小圆圈；`LookUpTable` 真值表/GenericCode 行为；`FanIn` 非法输入数校验。 | P0 | M1 | digital-components |
| COMP-02 | 算术：Add/Sub/Mul/Div/Neg/Comparator/BarrelShifter/BitExtender/BitCount/PRNG | `core/arithmetic/*` | 1..64 位（按原版限制）；有符号/无符号乘法与除法（除数为 0 时按原版以 1 代替）；进位/借位；Comparison 输出 `>` `=` `<` 三线；桶式移位器方向/类型；符号扩展 `signExt`；`PRNG` 的种子/复位（`resetRandom`、默认值）；IEEE/德式符号均正确。 | P0 | M1（乘除/移位 P1 M2） | digital-components |
| COMP-03 | 触发器与单稳态：D/JK/RS/T 触发器（同步 + 异步置位/复位）、Monoflop | `core/flipflops/*` | 上升沿/下降沿/高电平/低电平触发选项、异步 set/reset 优先级、初始值（`Default`）、JK 未定义态、T 翻转、Monoflop 脉宽与重触发（需电路中有 Clock）。`TestExamples` 中 `FlipflopsTest` 对拍。 | P0 | M1（基础 D/RS）→ M2（全部） | digital-components |
| COMP-04 | 布线：Clock/Const/Ground/VDD/Tunnel/Splitter/BusSplitter/Driver/DriverInvSel/Delay/Multiplexer/Demultiplexer/Decoder/BitSelector/PriorityEncoder/PullUp/PullDown/NotConnected/Probe/Reset/Break/Stop/AsyncSeq | `core/wiring/*`、`core/io/*`、`core/pld/*` | 总线拆分与合并位序（大端/小端选项）、双向分裂器、`DriverInvSel`（v0.31 新增，低有效输出）、`Delay`（异步小延迟）、`Splitter` 任意位宽与 64 位支持、`Probe` 可作测试输出/带边沿计数（`ProbeMode`）、`NotConnected` 输出高阻、`Reset` 极性可选。 | P0 | M1（基础）→ M2（全部） | digital-components |
| COMP-05 | 存储：Register/RegisterFile/Counter/CounterPreset/ROM/ROMDualPort/RAMAsync/RAMDualPort/RAMSinglePort/RAMSinglePortSel/RAMDualAccess/BlockRAMDualPort/EEPROM/EEPROMDualPort | `core/memory/*`、`core/memory/rom/*` | 同步/异步读、写使能、清零/置数/计数方向、ROM/RAM 内容（`DataField`、RLE/hex 存储）、嵌入实例可单独覆盖 ROM 内容、ROM 管理器（`ROMManager`、`romList`/`storedRoms`）、`ProgramCounter` 标记（远程接口寻址用）、`Register` 作为 `program counter` 供外部工具预加载。时序细节以各元件帮助文本 + `dig/test/{counter,romContent,newRomManger,oldRomManager,eeprom}` 对拍。 | P0 | M1（Register/ROM/RAM 基础）→ M2（全部 + 双端口/EEPROM） | digital-components |
| COMP-06 | 开关与晶体管级：Switch/SwitchDT/Relay/RelayDT/TransGate/NFET/PFET/FGNFET/FGPFET/Fuse | `core/switching/*` | 常开/常闭、双掷、继电器线圈驱动、传输门、FET 阈值/栅极行为、浮栅电荷编程（编辑态 `P`、多级电荷）、保险丝熔断/恢复、烧录检查（`BurnException`）与 `dig/test/{switch,fet,transp}` 用例对拍。 | P1 | M2 | digital-components |
| COMP-07 | 二极管与上拉/下拉：DiodeForward/DiodeBackward/PullUp/PullDown（遗留 `Diode` 仅加载） | `core/pld/*` | 有线与/或语义；上拉+下拉同网报错；`PullUp/PullDown` 仅编辑期占位（`core.pld`）；v0.31 之前文件含旧键时能加载。 | P1 | M2 | digital-components |
| COMP-08 | IO 基础：In/Out/LED/Button/DipSwitch/LightBulb/PowerSupply/PinControl | `core/io/*` | 输入默认值（`INPUT_DEFAULT`）与 `actualToDefault`；`In` 的位宽、标签、高阻（`IS_HIGH_Z`）、避免低有效；`Out` 的数字格式（`IntFormat`：二/十/十六/八进制、有符号、定点、浮点）与标签；`Button` 可映射键盘按键（`mapToKey`，`KeyStroke.getKeyStroke(label)`）；`PinControl`（双向管脚）的输入/输出切换。 | P0 | M1 | digital-components / digital-ui |
| COMP-09 | 显示：RGBLED/Seven-Seg/Seven-Seg-Hex/SixteenSeg/PolarityAwareLED/ButtonLED(LED)/LedMatrix | `core/io/*`、`gui/components/graphics/LedMatrix*`、`draw/shapes/SevenSeg*` | 7 段十进制与十六进制（高阻时关闭，v0.25）、16 段、共阳/共阴极性、余辉（persistence of vision）、LED 颜色与"在测量图中禁用 LED"（v0.31）属性。 | P1 | M2 | digital-components / digital-scene |
| COMP-10 | 通用/参数化电路元件：GenericCode/GenericInitCode（见 EDIT-16） | `draw/library/GenericCode.java`、`GenericInitCode.java` | 作为"库电路参数"与"初始化代码"的载体解析与求值（HGS 脚本，见 HDL-06）。 | P1 | M3 | digital-core / digital-hdl |
| COMP-11 | 测试与装饰元件：Testcase/Data/ScopeTrigger/Text/Rectangle | `testing/TestCaseElement.java`、`gui/components/data/*` | 见 TEST-01、SIM-07、EDIT-20；`Text`/`Rectangle` 支持不吸附网格、字体缩放、颜色。 | P0 | M1 | digital-components / digital-ui |
| COMP-12 | 74xx 与存储器库电路：118 个 74xx、6 个 EPROM、1 个 SRAM、`RAM32Bit` 及 6 个 `-inc` 片段 | `src/main/dig/lib/**`（132 个文件，与 v0.31 逐字节一致） | 132 个文件作为内嵌 `.dig` 库原样打包并全部可实例化；DIL 形状（引脚编号、电源脚、VCC/GND 自动猜测 `menu_addPowerSupply`）；74xx 的行为通过 `test_baseline` 对比（`dig/74xx` 用例）。**这些 `.dig` 的语义依赖 COMP-01..09 与通用电路，本身不是重写工作量，但必须 100% 通过回归**。 | P1 | M2 | digital-formats（数据） |
| COMP-13 | 自定义元件（Java jar）→ **WASM 插件元件** | `draw/library/JarComponentManager.java`、`ElementTypeDescriptionCustom`、`CustomElement` | 唯一有意偏差：不再加载 Java jar；提供 WASM 插件 ABI（`External` 风格元件：引脚定义 + 求值/时序回调 + HDL 模板），并提供官方 WASM 实现的内置元件。详见 §15 与设计文档插件管理器。 | P2 | M3 | digital-plugin-host |
| COMP-14 | 元件帮助系统（`ElementHelpDialog`，F1 / 帮助按钮，含图文与示例电路链接） | `gui/components/ElementHelpDialog.java`、`lang_*.xml` 中 `elem_*_tt`、`elem_*_pin_*` 引脚说明 | 每个元件属性对话框/帮助对话框显示翻译后的帮助（含引脚说明、示例电路链接 `URLStreamHandlerFactory` → 我们改为内置示例链接）；`RegisterFile` 缺中文需补译。 | P1 | M1 | digital-ui（数据来自 components.csv + i18n） |
| COMP-15 | 元件符号（Swing 图形引擎、IEEE 与德式（DIN）符号、旋转、镜像选项） | `draw/shapes/*`（71 个类）、`draw/shapes/ieee/*`、`draw/graphics/*` | 所有元件在新渲染引擎中重绘（视觉重设计允许，但引脚位置、形状占位与旋转/镜像逻辑必须与原版几何语义一致，保证 `.dig` 打开后布局不重叠/不跑位）。 | P0 | M1 | digital-scene |

> 实施顺序（M1 必需的最小可用集）：And/Or/Not/NAnd/NOr/XOr/XNOr、In/Out/Const/Ground/VDD/Tunnel/Splitter/Mux/Demux/Decoder/Driver、D_FF/RS_FF/D_FF_AS、Clock/Button/DipSwitch/LED、Add/Sub/Comparator、Register/Counter/ROM、Testcase、Text、GenericCode/GenericInitCode（加载不报错）。其余在 M2 按族补齐。

---

## 5. 显示与外设（PERIPH）

| ID | 功能 | 源码依据 | 验收要点 | 优先级 | 里程碑 | Crate |
|---|---|---|---|---|---|---|
| PERIPH-01 | 终端 `Terminal`（字符控制台）+ `ConsoleTerminal`、`TerminalDialog`（`Ctrl+C` 复制）、字符删除器 `CharDeleter` | `gui/components/terminal/*`（Terminal、ConsoleTerminal、TerminalDialog、TerminalInterface、CharDeleter） | 由电路引脚驱动（数据/使能/时钟）；ANSI 风格控制（换行、退格、清屏、光标等按 `ConsoleTerminal` 实现）；等宽字体渲染；窗口可停靠/独立（新设计采用标签页或浮窗，见设计文档）。 | P1 | M2 | digital-components / digital-ui |
| PERIPH-02 | 键盘 `Keyboard` + `KeyboardDialog` | `gui/components/terminal/Keyboard*` | 矩阵键盘对话框（虚拟按键 + 本地键盘输入）；`mapToKey` 键盘绑定；`C`（时钟）上升沿出队、`D` 输出 UTF-16 码点、`av` 可用标志、`clr` 清零。 | P1 | M2 | digital-components / digital-ui |
| PERIPH-03 | 图形显示器 `VGA` + `VGADialog`、图形 RAM `GraphicCard`（`BITS` 数决定色深：1/4/8/16/高彩 15 位） | `gui/components/graphics/VGA.java`、`GraphicCard.java`、`GraphicComponent.java` | 按 HSync/VSync/RGB 时序解码画面；色深模式（v0.20 新增 15 位高彩）；可缩放窗口；`GraphicCard` 数据可编辑（`DataEditor`）。 | P1 | M2 | digital-components / digital-ui |
| PERIPH-04 | LED 矩阵 `LedMatrix` + 对话框 | `gui/components/graphics/LedMatrix*` | 行列扫描驱动；像素点阵窗口与缩放。 | P2 | M2 | digital-components / digital-ui |
| PERIPH-05 | `Telnet`（TCP 串口服务器，`port` 默认 23） | `core/io/telnet/*` | 本地 TCP 监听，按字节与电路收发（如同串口）；端口占用提示；只允许配置端口；无客户端时不影响仿真。 | P2 | M3 | digital-components |
| PERIPH-06 | `MIDI`（javax.sound.midi） | `core/io/MIDI.java`、`MIDIHelper` | 通过平台 MIDI 输出/输入音符/控制消息；无 MIDI 设备时优雅降级（不崩、提示）；平台后端可用性见开放问题。 | P2 | M3 | digital-components |
| PERIPH-07 | 旋转编码器 `RotEncoder`、步进电机 `StepperMotorUnipolar`/`StepperMotorBipolar` | `core/io/RotEncoder.java`、`StepperMotor*.java`、`draw/shapes/StepperMotorShape`、`RotEncoderShape` | 正交 A/B 相输出、按键；步进电机可视化（角度、线圈通电高亮）与半步/整步驱动。 | P2 | M2 | digital-components / digital-scene |
| PERIPH-08 | 数据图/示波器与测量表 | 见 SIM-07 | 见 SIM-07。 | P1 | M2 | digital-ui |
| PERIPH-09 | 外设窗口管理（`WindowPosManager`、`ProbeDialog`：点 Probe 弹出值编辑/探针窗口） | `gui/components/WindowPosManager.java`、`ProbeDialog.java` | 外设窗口可开/关/记忆位置；关闭仿真时清理；`Probe` 对话框可查看/改写信号值（调试）。 | P1 | M2 | digital-ui |

---

## 6. 测试框架（TEST）

| ID | 功能 | 源码依据 | 验收要点 | 优先级 | 里程碑 | Crate |
|---|---|---|---|---|---|---|
| TEST-01 | 测试向量元素 `Testcase` 与语言解析（`testing/parser/*`） | `testing/TestCaseElement.java`、`testing/parser/Parser.java`、`Tokenizer.java`、`LineEmitter*`、`Expression.java`、`functions/*` | 完整支持向量语言：首行信号列表（输入、输出、`C` 时钟列、`_out` 回读输入、`declare` 虚拟信号）、`X`/`Z` 通配、`#` 注释、`repeat(n)`、`bits(n,v)`、`loop/end loop`、`while/end while`、`let`、表达式运算符与优先级、`signExt`/`random`/`ite`、`resetRandom`、`program(...)`、`memory name(addr)=val`、`init reg=val`；错误带行号与位置。详见 `test-corpus.md`。 | P0 | M2（基础解析 M1 末） | digital-core（testing 子模块） |
| TEST-02 | 测试执行器 `TestExecutor`：逐行驱动输入、时钟列触发一个完整时钟周期、比较输出、记录每行匹配情况 | `testing/TestExecutor.java`、`TestResult.java`、`MatchedValue.java`、`LineListenerResolveDontCare.java` | 时钟列先设置其余输入再走一个时钟周期再比较（原版顺序）；X 通配、`_out` 高阻回读、缺失输入（`allowMissingInputs`）语义；结果按行记录已匹配值与期望值（`MatchedValue`），用于"点击结果行恢复电路状态"调试（v0.26）。 | P0 | M2 | digital-core |
| TEST-03 | 运行当前电路测试（`F8`）与结果对话框 `ValueTableDialog`（通过/失败、失败百分比、逐行值表、行号与测试描述） | `Main.java` 1134、`ValueTableDialog.java`、`CheckResultListener` | 结果表格：每行信号、期望、实际、通过/失败着色；点击某行可把电路恢复到该测试状态（v0.26）；错误（烧录/节点异常）单独标注 `due to an error`；显示光标所在行的测试用例源文本与行号（v0.22）。 | P0 | M2 | digital-ui |
| TEST-04 | 运行目录下全部测试（`F11`，`TestAllDialog`、`FolderTestRunner`） | `gui/components/testing/TestAllDialog.java`、`testing/FolderTestRunner.java` | 递归当前文件夹所有 `.dig`，汇总通过/失败/无测试；可中止；结果可跳转到文件。 | P1 | M2 | digital-app |
| TEST-05 | 测试编辑器 `TestCaseDescriptionEditor` / `TestCaseDescriptionDialog`、`BehavioralFixtureCreator`（从当前电路生成行为测试骨架，v0.27） | `gui/components/testing/*`、`gui/components/BehavioralFixtureCreator.java` | 带行号文本编辑、语法检查提示；按当前 IO 生成首行与占位行。 | P1 | M2 | digital-ui |
| TEST-06 | 测试向量导出：真值表 → 测试用例文本（`TruthTableFormatterTestCase`）；CSV/Hex/LaTeX/精简 CSV 导出 | `analyse/format/*`、`TableDialog` 导出菜单 | 由真值表生成的向量能被 `Testcase` 直接执行并通过；CSV 导出可被 `CSVImporter` 重新导入。 | P1 | M2 | digital-analysis |
| TEST-07 | 测试框架与 FSM 的联动（`Transitions`、`UnitTester`、`FolderTestRunner`） | `testing/Transitions.java`、`testing/UnitTester.java`、`testing/FolderTestRunner.java` | 为 FSM/自动机生成状态迁移测试（全迁移覆盖）；`UnitTester` 供内部/扩展测试代码使用的工具能力按原版保留。 | P2 | M2 | digital-fsm / digital-core |
| TEST-08 | CLI 测试（`CLI test`，详见 `cli.md`） | `cli/CommandLineTester.java` | 输出格式 `<label>: passed` / `<label>: failed (<pct>%)` / `<label>: failed due to an error` / `<label>: <异常信息>`、`no test cases given`；`-verbose` 打印值表；退出码 = 失败数；`-tests` 外置测试文件（只取其 Testcase）；`-allowMissingInputs`。 | P0 | M2 | digital-cli |

---

## 7. 分析与综合（ANALYSE）

| ID | 功能 | 源码依据 | 验收要点 | 优先级 | 里程碑 | Crate |
|---|---|---|---|---|---|---|
| ANALYSE-01 | 电路分析（`F9`）：`ModelAnalyser` 自动识别输入/输出（In/Out/Clock/Probe、可配置把 `Switch` 当输入，v0.24）、展开时序电路状态（JK 触发器识别 `DetermineJKStateMachine`、`BoolTableExpanded`）、生成 `TruthTable` | `analyse/ModelAnalyser.java`、`BoolTableExpanded.java`、`TruthTable.java`、`ModelAnalyserInfo` | 对组合电路生成完整真值表；对含 D/JK/RS/T 触发器、计数器（内置 `Counter`/`CounterPreset` 亦可分析，v0.23）的时序电路生成状态表；检测环路并报错（`CycleDetector`，v0.17）；用 `SubstituteLibrary` 分析 74xx 库电路；结果打开到 `TableDialog`（带"原始表"对照）。 | P1 | M2 | digital-analysis |
| ANALYSE-02 | 真值表编辑器 `TableDialog`：新建组合/时序/双向时序表、增删变量/列、重排输入输出、设置单元格 0/1/X（键 `0`/`1`/`X`，批量置 0/1/X、X→0/1、取反）、撤销/重做（`Ctrl+Z/Y`）、打开/保存 `.tru` 与 CSV、导出纯文本/LaTeX/Hex/CSV/精简 CSV/测试向量、生成行为测试、显示所有解（`AllSolutionsDialog`） | `gui/components/table/TableDialog.java`、`AllSolutionsDialog.java`、`analyse/TruthTable.java`、`format/*` | 所有菜单项可用且与 `TableDialog` 快捷键一致（`shortcuts.md`）；大表（>数百行）性能可接受；`F1` 卡诺图、`F2` 直接生成电路。 | P1 | M2 | digital-analysis / digital-ui |
| ANALYSE-03 | 布尔最小化：Quine-McCluskey（精确覆盖；`PrimeSelector`：BruteForce/BruteForceGetAll/LargestFirst/Default）、教学版 `QuineMcCluskeyExam`、`IndependentChecker`、`TableReducer` | `analyse/quinemc/*`、`MinimizerQuineMcCluskey*.java` | 对 `MinimizerRegressionTest`/`QuineMcCluskey*Test` 中所有用例（源测试类 245 个之一）得到等价的最小/素蕴含项结果；"显示所有解"枚举正确；多输出表支持。 | P1 | M2 | digital-analysis |
| ANALYSE-04 | 表达式生成与格式化：与或式（DNF）、`NAnd`/`NOr`/`NInputs` 变换（`ExpressionModifier`）、JK 方程生成与优化（`ExpressionListenerJK`/`OptimizeJK`）、`CheckResultListener`、纯文本/LaTeX/CSV 精简输出 | `gui/components/table/ExpressionCreator.java`、`ExpressionListener*.java`、`analyse/expression/*`、`analyse/expression/modify/*` | 生成的表达式回代真值表逐行相等；表达式文本格式（`FormatToExpression`：Unicode、LaTeX 等）与 `SETTINGS_EXPRESSION_FORMAT` 设置一致。 | P1 | M2 | digital-analysis |
| ANALYSE-05 | 卡诺图 `KarnaughMap`/`KarnaughMapComponent`/`KarnaughMapDialog`：显示最小化分组、点击单元格改真值表、拖动/重排变量与单元格（v0.25/0.26） | `gui/components/karnaugh/*`、`gui/components/table/Reorder*` | 4–6 变量卡诺图布局（`MapLayout`、`VarRectList`）；分组着色；修改同步回真值表并可撤销。 | P1 | M2 | digital-analysis / digital-ui |
| ANALYSE-06 | 逻辑表达式输入对话框 `ExpressionDialog`：输入布尔表达式（与 `&`、或 `\|`、非 `!`/`~`、异或 `+`/`*`/`^` 等，`let` 命名，多条表达式以 `,`/`;` 分隔）→ 生成真值表或直接生成电路 | `gui/components/expression/ExpressionDialog.java`、`analyse/parser/*`（Parser、Tokenizer、ParseException） | 所有运算符与优先级（`OperatorPrecedence`）、括号、`let`、LaTeX/Unicode/ASCII 格式输入（`FormatToExpression` 与 `FormatToTable`）正确；语法错误给位置。 | P2 | M2 | digital-analysis |
| ANALYSE-07 | 由真值表/表达式生成电路：`CircuitBuilder`（`BuilderInterface` 实现）——通用门（AND/OR/NOT）、仅 NAND（含多输入 NAND `NAnd`/二输入 NAND 树 `NAndTwo`）、仅 NOR（`NOr`/`NOrTwo`）、JK 触发器实现（`menu_table_createCircuitJK`）、LUT 实现（`menu_table_createCircuitLUT`）；生成结果放在新窗口（`CircuitComponent` 未保存电路） | `builder/circuit/CircuitBuilder.java`（818 行）、`Fragment*`（7 个类）、`BuilderCollector.java`、`CleanNameBuilder.java`、`gui/components/table/BuilderExpressionCreator.java` | 生成的 `.dig` 在 Digital 中可打开、可测试通过、逻辑等价于真值表（用真值表导出测试向量回测）；IEEE 形状设置影响生成布局（v0.26）；JK 生成支持时序表。 | P1 | M2 | digital-analysis |
| ANALYSE-08 | 可编程逻辑器件导出（PLD）：GAL16v8、GAL22v10 的 JEDEC（`.jed` 熔丝图）与 CUPL（`.pld`）导出；`PinMap` 引脚映射与 `PinMapException` | `builder/Gal16v8/*`、`builder/Gal22v10/*`、`builder/jedec/*`（`FuseMap`、`FuseMapFiller`、`JedecWriter`）、`builder/PinMap.java` | 输出文件与参考测试（`src/test/resources/testGAL` 中 `GALTest.jed`/`GAL22v10_Pin13.jed` 等）结构一致；JEDEC 校验和（传输校验和/熔丝图）正确；CUPL 模板可编译语义；引脚分配算法对拍。 | P2 | M3 | digital-analysis |
| ANALYSE-09 | ATF150x 导出：ATF1502/1504/1508 各封装（PLCC44/TQFP44/PLCC84/TQFP100/PQFP100/PQFP160）的 CUPL、CHN（ATMISP 工程）、PL 引脚列表、TT2 文件与外部 fitter 调用（`StartATF150xFitter`、`ATFDialog`、`OSExecute`） | `builder/ATF150x/*`、`builder/tt2/*`、`gui/components/table/GenerateCUPL.java`、`GenerateFile.java` | 各器件/封装选项与引脚数正确；生成的 `.chn`/`.tt2`/`.cupl` 结构与参考一致；外部 fitter 存在时调用并展示结果，不存在时报错可读。 | P2 | M3 | digital-analysis |
| ANALYSE-10 | 其他分析：`DependencyAnalyser`（依赖图/环路）、`CycleDetector`、`PathLenAnalyser`（最长路径，`menu_calcMaxPathLen`，v0.31 修复）、`LabelNumbering`（标签命名规则）、`SplitPinString`（逗号分隔引脚号→位） | `analyse/DependencyAnalyser.java`、`CycleDetector.java`、`PathLenAnalyser.java`、`LabelNumbering.java`、`SplitPinString.java` | 最长路径的"门延迟"按原版单位与算法；环路检测报错文本类别一致；逗号引脚号解析（如 `1,2,3` 多比特 IO）正确。 | P2 | M2 | digital-analysis |
| ANALYSE-11 | 电路统计（`Statistics`/`StatsDialog`）与速度测试 | 见 SIM-09 | 见 SIM-09。 | P2 | M2 | digital-analysis |

---

## 8. 有限状态机编辑器（FSM）

| ID | 功能 | 源码依据 | 验收要点 | 优先级 | 里程碑 | Crate |
|---|---|---|---|---|---|---|
| FSM-01 | FSM 编辑器窗口：新建/打开/保存/另存 `.fsm`、最近文件、导出 SVG、缩放（`F1`、`Ctrl +/-`）、平移、帮助（`msg_fsmHelp` HTML） | `fsm/gui/FSMFrame.java`、`FSMComponent.java`、`FSMDemos.java` | 状态（圆/半径/初始状态箭头/名称/输出赋值 `values`）、迁移（条件表达式、折线路径、目标、自环）、移动（`fsm_moveStates`/`fsm_moveTrans`/`fsm_noMove` 三种拖动模式）；右键新建状态、拖动创建迁移等交互与 `msg_fsmHelp` 描述一致。 | P1 | M2 | digital-fsm / digital-ui |
| FSM-02 | 状态赋值与条件解析：`State`（`values` 如 `R=1,Y=1`、`isInitial`）、`Transition`（条件表达式）、`ValueParser`、`TransitionTableCreator`（生成状态迁移表） | `fsm/ValueParser.java`、`TransitionTableCreator.java`、`State.java`、`Transition.java` | 输出值名自动收集为信号；条件表达式支持 `&`、`\|`、`!`、`==`、`!=` 等（与 `ValueParser` 一致）；Moore（状态输出）、Mealy 与 Medwedew 风格（9 个示例覆盖：trafficLightMoore/Mealy/Medwedew、counter10、SevenSegCounter、rotDecoder*、stepper*）均可建表。 | P1 | M2 | digital-fsm |
| FSM-03 | 由 FSM 生成：状态迁移表（`menu_fsm_create_table` → `TableDialog` 的时序真值表）、计数器电路（`menu_fsm_create_counter`，每状态 1 位或二进制编码 `oneBitPerState`）、状态编号优化（`Optimizer`/`Permute`/`OptimizerDialog`，多线程 `WaitGroup`） | `fsm/Optimizer.java`、`fsm/gui/OptimizerDialog.java`、`fsm/Permute.java` | 迁移表输入到 `TableDialog` 后可继续最小化/生成电路（"一小块电路实现 FSM" 完整链路）；优化器给出初始复杂度/当前最优并可选编号方案；大状态数时不冻结 UI（可取消）。 | P1 | M2 | digital-fsm |
| FSM-04 | 运行中联动：电路中 `Probe` 标签以 `.fsm` 结尾时，打开 FSM 编辑器加载对应文件；v0.31 起 FSM 编辑器在仿真运行时高亮当前状态/迁移（`CircuitRepresentation`） | `fsm/CircuitRepresentation.java`、`Main.java` 1286–1303、`FSMComponent` | 通过探针值匹配状态输出识别当前状态并高亮；`FSMComponent` 的 `stateChanged` 监听在仿真步进时更新；无匹配时不崩溃。 | P2 | M2 | digital-fsm / digital-ui |
| FSM-05 | FSM 与测试：`Transitions`（所有状态迁移对）、`UnitTester`、`FolderTestRunner` 联动 | `testing/Transitions.java`、`testing/UnitTester.java` | 为 FSM 生成覆盖全部迁移的测试序列，供测试框架执行。 | P2 | M2 | digital-fsm / digital-core |

---

## 9. HDL（硬件描述语言）

| ID | 功能 | 源码依据 | 验收要点 | 优先级 | 里程碑 | Crate |
|---|---|---|---|---|---|---|
| HDL-01 | 电路 → HDL 模型：`HDLModel`/`HDLCircuit`/`HDLNet`/`HDLNode*`、层级子电路展开、位宽推导、网络命名与去重（`VHDLRenaming`/`VerilogRenaming`）、优化管线（`InlineManyToOne`、`MergeAssignments`、`MergeConstants`、`NameConstantSignals`、`NodeSorterExpressionBased`、`OptimizeExpressions`、`RemoveConstantSignals`、`ReplaceOneToMany`） | `hdl/model2/*`、`hdl/model2/optimizations/*`、`hdl/model2/expression/*` | 每个元件在 HDL 模型中的映射与优化结果在原版测试集（`VHDLSimulatorTest`/`VerilogSimulatorTest` 对拍文件、`src/test/resources` 中的 `.v`/`.tem` 模板 34/35 个）上等价；位宽/有符号/比较/加减乘除/桶式移位/触发器/存储器的 HDL 模板（`VHDLLibrary`、`VerilogLibrary`、`hdl/*/lib`）完整移植。 | P1 | M3 | digital-hdl |
| HDL-02 | VHDL 导出（单个 `.vhdl` 文件，多实体）：`VHDLGenerator`、`VHDLCreator`；自动生成 testbench（`VHDLTestBenchCreator`，带 Testcase 时）；不支持集中式 ROM 管理器（报 `err_centralDefinedRomsAreNotSupported`） | `hdl/vhdl2/*` | 导出文件被 GHDL 编译通过（CI 安装 ghdl 时对比）；testbench 用 ghdl 跑出的结果与 Digital 内测试一致；导出前模型校验（`msg_modelHasErrors`）。 | P1 | M3 | digital-hdl |
| HDL-03 | Verilog 导出（`.v`）：`VerilogGenerator`、`VerilogCreator`、`VerilogTestBenchCreator` | `hdl/verilog2/*` | 导出文件被 iverilog 编译通过；testbench 运行结果与 Digital 内测试一致；含空格文件名修复（v0.29）保持。 | P1 | M3 | digital-hdl |
| HDL-04 | 跳过子电路（v0.28）：允许把某个子电路排除在 HDL 生成之外，由手写 HDL 实现（避免重名/自定义实现） | `hdl/model2/HDLCircuit.java`、`Keys` 中相关属性 | 属性语义与原版一致：被跳过子电路在生成的 HDL 中以实体/模块引用形式出现；testbench 同样跳过。 | P2 | M3 | digital-hdl |
| HDL-05 | 时钟集成：`ClockIntegratorGeneric`（按频率自动生成分频器，不适合真实硬件但便于仿真）与板级 `HDLClockIntegrator`（由 toolchain 配置注入） | `hdl/model2/clock/*` | 导出电路的时钟处理与工具链配置一致；`clockGenerator` 模板钩子可用。 | P2 | M3 | digital-hdl |
| HDL-06 | HGS 脚本引擎（"Digital HDL Generator Script"）：`hdl/hgs/*`（Parser、Tokenizer、Statements、Expression、HGSMap、HGSArray、Value、Context、内建函数 `hdl/hgs/function/*`、引用 `refs/*`）；驱动导出模板/参数化模板 | `hdl/hgs/**`、`hdl/vhdl2/entities/*`、`hdl/verilog2/lib/*` | 能解析并求值模板文件与 toolchain 配置文件（`BASYS3.config`、`TinyFPGA_BX.config`、`VerilogClockExample.config`）中的脚本；内置函数（`bitsNeededFor`、`log` 等）与 Java 语义一致；同一脚本在同一输入下输出一致。 | P2 | M3 | digital-hdl |
| HDL-07 | 外部 HDL 元件：`External`（内嵌 VHDL/Verilog 代码）与 `ExternalFile`（外链文件，v0.28）；`PortDefinition`/`Port`/`Options`；`VHDLTokenizer`/`VerilogTokenizer` 解析实体/模块端口；通过 GHDL/iverilog 以 std IO 协议协同仿真（`Application*`、`ProcessStarter`、`StdIOInterface`） | `core/extern/*`、`core/extern/handler/*` | 端口定义解析（VHDL entity / Verilog module）正确；用 ghdl/iverilog 生成包装并逐步交换位值；外部工具缺失/超时/报错时错误信息可读；外部元件在 HDL 导出中以对应 HDL 片段/引用生成。 | P2 | M3 | digital-hdl |
| HDL-08 | 工具链配置与 IDE 集成：`toolchain/Configuration`（XStream XML `<toolchain name= clockGenerator= params= files= commands= …>` + HGS 模板）、菜单注入（`checkIDEIntegration` → `createMenu`）、`FileToCreate`（`overwrite`/`filter`/`lookAt`/`ref`/`id`）、`Command`（`requires`/`filter`/`timeout`/`args`）、`ConfigCache` | `toolchain/*`、`examples/hdl/*.config`、`HowTo.md` | 载入 `.config` 后在菜单栏出现同名菜单与命令，按需生成文件并执行外部命令（如 Vivado）；`HowTo.md` 描述的编写方式可用；解析错误报 `msg_errorReadingToolchainConfig_N`。 | P2 | M3 | digital-hdl |
| HDL-09 | 代码打印器 `CodePrinter`/`CodePrinterStr`（缩进、括号、行宽） | `hdl/printer/*` | 生成的 VHDL/Verilog 排版稳定、可读（格式不必逐字符一致，但需可编译且测试对拍通过）。 | P2 | M3 | digital-hdl |

---

## 10. 外部工具与扩展（EXT）

| ID | 功能 | 源码依据 | 验收要点 | 优先级 | 里程碑 | Crate |
|---|---|---|---|---|---|---|
| EXT-01 | GHDL 集成（VHDL 外部元件协同仿真、VHDL 导出验证） | `core/extern/ApplicationGHDL.java`、`ApplicationVHDLStdIO.java`、`Keys.SETTINGS_GHDL_PATH` | 设置项指向 ghdl 可执行文件；调用参数与原版一致（VHDL-2008）；缺失时提示；用于 CI 的可选集成测试。 | P2 | M3 | digital-hdl |
| EXT-02 | Icarus Verilog 集成（Verilog 外部元件、导出验证） | `core/extern/ApplicationIVerilog.java`、`ApplicationVerilogStdIO.java`、`Keys.SETTINGS_IVERILOG_PATH` | 同上（iverilog + vvp）。 | P2 | M3 | digital-hdl |
| EXT-03 | ATF150x 外部 fitter 与 ATMISP | `builder/tt2/StartATF150xFitter.java`、`OSExecute.java`、`ATFDialog.java`、`Keys.SETTINGS_ATF1502_FITTER`、`Keys.SETTINGS_ATMISP` | 调用外部 fitter 生成 JEDEC/CHN，展示其输出；路径未配置时给出设置引导。 | P2 | M3 | digital-analysis |
| EXT-04 | 通用外部程序执行 `ProcessStarter`/`ApplicationGeneric`（代码即程序名） | `core/extern/ApplicationGeneric.java`、`ProcessStarter.java` | 与 `External` 元件的"自定义应用"选项一致：把生成代码写入临时文件并运行指定命令，std IO 协议交互。 | P2 | M3 | digital-hdl |
| EXT-05 | 内置元件以 HDL 模板描述（`hdl/verilog2/lib`、`hdl/vhdl2/entities` 的 `.tem` 模板 + `.v` 库文件 34 个） | `hdl/*/lib/*.tem` | 模板文件作为数据迁移并保持可在 HGS 引擎下求值；每个模板的端口/行为与元件一致。 | P2 | M3 | digital-hdl |
| EXT-06 | **WASM 插件 ABI**（取代 Java 元件 jar；见 §15） | 取代 `draw/library/JarComponentManager.java`、`CustomElement.java`、`ElementTypeDescriptionCustom.java`、`CustomCircuitShapeType` 的 jar 路径 | 插件清单（名称/版本/作者/能力声明：文件系统、网络、时钟）；沙箱化执行（wasmtime 或同类运行时）；元件求值/时序回调接口；插件管理器 UI（设置 → 插件）；示例插件仓库与文档。 | P2 | M3 | digital-plugin-host |

---

## 11. 命令行（CLI）

细目、参数、输出格式、退出码与示例见 [`cli.md`](cli.md)，此处仅列功能项。

| ID | 功能 | 源码依据 | 验收要点 | 优先级 | 里程碑 | Crate |
|---|---|---|---|---|---|---|
| CLI-01 | `digital-rs CLI test -circ <file> [-tests <file>] [-allowMissingInputs] [-verbose]`（`-circ` 亦可按位置参数省略；v0.25 起测试入口由旧的 `CLI test [file]` 迁到 `CLI` 子命令体系，位置写法仍受支持） | `cli/Main.java`、`cli/CommandLineTester.java`、`cli/cli/*` | 参数解析（`-name value` / `-flag`、按位置的可选/必选参数）、输出文本逐类一致、退出码一致（失败数 / 100 / 101 / 104 / 105 / 106 / 200 / 203）。 | P0 | M2 | digital-cli |
| CLI-02 | `CLI svg -dig <file> [-svg <file>] [-ieee] [-LaTeX] [-pinsInMathMode] [-hideTest] [-noShapeFilling] [-smallIO] [-noPinMarker] [-thinnerLines] [-highContrast] [-monochrome]` | `cli/SVGExport.java`、`SVGSettings.createKeyList()` | 省略 `-svg` 时输出 `<dig>.svg`；SVG 与 GUI 导出同一实现；`-ieee` 决定符号库（IEEE/德式）。 | P1 | M3 | digital-cli |
| CLI-03 | `CLI stats -dig <file> [-csv <file>]` | `cli/StatsExport.java`、`core/stats/Statistics.java`、`cli/CSVWriter.java` | 省略 `-csv` 时写标准输出；CSV 列为元件类型/数量（以原版输出对拍 `cli.md` 中的样例）。 | P2 | M2 | digital-cli |
| CLI-04 | `CLI run -dig <file>`（v0.31 新增，无界面运行电路：实时时钟线程驱动直至窗口关闭/进程结束） | `cli/Runner.java`、`draw/model/RealTimeClock.java` | 无时钟/多个快速时钟/预加载程序（`PRELOAD_PROGRAM`）行为与报错 `cli_run_noClock`、`err_moreThanOneFastClock` 一致；退出码 200 于运行异常。 | P2 | M3 | digital-cli |
| CLI-05 | 帮助与错误输出（无参数/未知子命令/缺参数时打印子命令描述并退出） | `cli/cli/BasicCommand.java`、`Muxer.java`、`CLIException.java` | 结构化帮助文本（命令、参数、默认值、描述），语言随 locale；`hideHelp()` 的错误不打印帮助。 | P1 | M2 | digital-cli |
| CLI-06 | 独立无 GUI 进程：CLI 不初始化窗口系统/图形，可在服务器/CI 运行 | `cli/Main.java`（`CLI` 入口类）、`TestLicenseNotice` | `digital-rs CLI ...` 不弹窗口、不依赖 GPU；可在 Windows/Linux/macOS 无显示环境运行。 | P0 | M2 | digital-cli |

---

## 12. GUI 外壳与对话框（GUI）

| ID | 功能 | 源码依据 | 验收要点 | 优先级 | 里程碑 | Crate |
|---|---|---|---|---|---|---|
| GUI-01 | 主窗口与菜单栏：**File / Edit / View / Simulation / Analysis / Special 74xx Functions / Windows / Help**（+ toolchain 注入菜单）；全部菜单项（约 110 个，`lang_menu.tsv` 有 233 条含 `_tt`）及启用/置灰条件 | `gui/Main.java`、`lang_menu.tsv` | 原版每个菜单动作在新 UI 中有可达入口（菜单或 `Ctrl+K` 命令面板），启用条件（是否运行中、是否有选中、是否锁定）语义一致。 | P0 | M1 | digital-ui |
| GUI-02 | 工具栏：新建/打开/保存、撤销/重做、仿真控制区（启动/停止、单步、微步、快进到断点、运行到断点）、测试（F8）、数据表（F6）、数据图、分析（F9）、视图缩放/适应、演示模式（F4）、元件树开关（F5） | `Main.java` 137–460、`gui/state/StateManager.java`、`StatusInterface` | 按钮图标/提示/禁用态随 `State` 联动；新设计按设计 brief §4 的工具栏布局（`原理图 / 波形 / 测试` 视图分段控件 + 仿真控制组）。 | P0 | M1 | digital-ui |
| GUI-03 | 元件树面板（Library Tree）：按 `lib_path` 分组的树、搜索过滤、`defaultTreeSelect` 设置、双击/回车插入、拖拽、键盘导航、图标；节点标签本地化（`lib_*` 键 18 个） | `gui/components/tree/*`、`LibrarySelector.java`、`TextSearchFilter.java`、`lang_flat.tsv` `lib_*` | 与原版树结构一致（见 `_lib_tree.txt`：9 个一级组、IO 下 4 个子组、Memory 下 2 个子组、Misc 下 3 个子组）；`lib/` 中新增 `.dig` 立即出现在树中。 | P0 | M1 | digital-ui |
| GUI-04 | 状态栏与错误提示：状态文本（`StatusInterface`：运行/停止/测试进度/错误）、端口占用提示、`InfoDialog`、`ErrorMessage`（可复制异常栈）、`ConfirmDialogBuilder`、`DigitalUncaughtExceptionHandler`（未捕获异常对话框 + 日志） | `StatusInterface.java`、`de.neemann.gui.ErrorMessage`、`InfoDialog`、`ConfirmDialogBuilder`、`DigitalUncaughtExceptionHandler.java` | 长任务（测试、构建、优化、HDL 导出）有进度提示；错误对话框可展开细节/复制；崩溃写入日志并可定位。 | P1 | M1 | digital-ui |
| GUI-05 | 设置对话框（原版入口为菜单 Edit → Settings，**原版无快捷键**；新设计增补 `Ctrl+,`，见 `shortcuts.md` §8）：外观（主题/字体缩放/网格/IEEE 形状/表达式格式/数字格式/连线提示/线宽显示）、仿真（最大步数、振荡恢复）、编辑器（滚轮/标签重命名/隧道重命名/`=` 作 `+`、默认树选择）、语言、工具链（库路径、GHDL、iverilog、ATF fitter、ATMISP、toolchain 配置）、远程（开关+端口）、插件、关于 | `gui/Settings.java`、`Keys.SETTINGS_*`（25 项） | 原版 25 个设置键全部有对应控件并持久化；原版"需重启"项（语言、IEEE 形状、远程端口等）在新架构下尽量即时生效，无法即时的明确提示。设计 brief §10 的六页签结构。 | P1 | M1 | digital-ui |
| GUI-06 | 多窗口：新建窗口、在新窗口打开（`menu_openWin`）、打开最近文件到新窗口、`menu_newSub`（新建嵌入电路）、`menu_insertAsNew`（粘贴到新窗口）；窗口位置/尺寸记忆 | `Main.java` 551–603、`WindowSizeStorage`、`MainBuilder` | 多窗口同开互不影响（各自独立仿真上下文/撤销栈）；子窗口偏移 20px 级联。 | P1 | M2 | digital-ui |
| GUI-07 | 对话框全集（逐个核对存在性与行为）：属性 `AttributeDialog`、元件帮助 `ElementHelpDialog`、`DataEditor`、`ROMEditorDialog`、`ProbeDialog`、`SingleValueDialog`、`NumberingWizard`、`StatsDialog`、`ItemPicker`、`ExpressionDialog`、`GraphDialog`、`TableDialog`、`KarnaughMapDialog`、`AllSolutionsDialog`、`ShowStringDialog`、`ProgressDialog`、`FSMFrame`/`OptimizerDialog`、`ValueTableDialog`、`TestAllDialog`、`TestCaseDescriptionDialog`、`TerminalDialog`、`KeyboardDialog`、`VGADialog`、`LedMatrixDialog`、`GraphicDialog`、`ATFDialog`、`GifExporter`、`InitialTutorial`、`BehavioralFixtureCreator`、`CustomShapeEditor`、`ColorSchemeEditor`、`CheckForNewRelease` | `gui_classes.tsv`（48 个含对话框/窗口的类）、`_ctx_*` | 每个对话框在新 UI 中有明确归宿（模态/面板/浮窗，见设计 brief §9 组件状态表）；无遗漏功能。 | P0 | M1（编辑类）→ M2（测量/分析/外设）→ M3（HDL/PLD） | digital-ui |
| GUI-08 | 交互式教程 `InitialTutorial`（首次启动 `SETTINGS_SHOW_TUTORIAL` 或 Help → Start Tutorial）：逐步讲解新建电路、放置元件、连线、输入、仿真、测试 | `gui/tutorial/InitialTutorial.java`、`lang_*.xml` `tutorial*` 键 | 新设计下重写文案与高亮引导（中文优先），步骤覆盖原教程全部知识点；可跳过并记住。 | P2 | M3 | digital-ui |
| GUI-09 | 检查更新（Help → Update，`CheckForNewRelease`/`ReleaseInfo`）：联网查询最新版本并提示 | `gui/release/*`、`keys` 中 update 地址 | 可配置/可关闭；网络失败静默或温和提示；**更新源指向本仓库 Releases**，不再连原版服务器。 | P2 | M4 | digital-app |
| GUI-10 | 远程控制 TCP 服务器（默认关闭，设置中开启；默认端口 41114）：`DataInputStream.readUTF`/`writeUTF` 帧；命令 `step` `clock` `start:<file>` `debug:<file>` `run` `stop` `measure`；返回 `ok` / `ok:<payload>` / 错误文本；`measure` 返回 `{"信号":值,...}`；`AddressPicker` 与 `ProgramCounter` 寄存器（远程寻址）联动 | `gui/remote/*`、`gui/DigitalRemoteInterface.java`、`Main.java` 1100+、`ProgramCounter.java` | 协议帧格式与命令集一致（Java `readUTF` 为 2 字节长度前缀的 modified UTF-8）；对外行为与原版 `DigitalRemoteInterface` 对拍；含安全提示（仅监听本机或按原版监听全部接口）。 | P2 | M3 | digital-app |
| GUI-11 | 文档与帮助入口：Help → Documentation/Open PDF（按语言打开 `docu/Documentation_<lang>.pdf`）、Help → Components、Help Dialog；`DocumentationLocator` | `Main.java` 251–330、`gui/DocumentationLocator.java` | 入口存在；新 UI 改为内置/在线帮助中心（中文），并保留打开本地 PDF 的能力（若随包附带）。 | P2 | M3 | digital-app |
| GUI-12 | 画布滚动条与平移导航：滚动条（v0.23 加入）、中键/右键拖动画布、`Ctrl+`滚轮缩放、拖动时自动滚动、`fitCircuit`（F1） | `CircuitScrollPanel.java`、`CircuitComponent.java`、`de.neemann.gui.Mouse` | 大电路（如 6000 节点）平移/缩放流畅；滚动条与画布变换同步；新 UI 保留滚动条并按设计 brief 动效平滑缩放。 | P1 | M1 | digital-ui |
| GUI-13 | 颜色方案（原版 `ColorScheme` 预设含色盲友好方案 + `ColorSchemeEditor` 自定义） | `draw/graphics/ColorScheme.java`、`ColorStyleHighContrast`、`ColorStyleMonochrome`、`gui/components/ColorSchemeEditor.java` | 新设计以四主题（墨线/石墨/蓝图/荧光）取代原版配色方案与自定义配色编辑器；导出（SVG/PNG）的 `-highContrast`/`-monochrome` 样式保留。**列为设计决策偏差（呈现层），待确认是否需要自定义配色**。 | P2 | M1（主题） | digital-ui |
| GUI-14 | 拖放打开文件、窗口标题显示文件名+修改标记、关闭前保存确认 | `Main.java`、`ClosingWindowListener`、`SaveAsHelper` | 行为一致（新 UI 增加未保存圆点标记）。 | P1 | M1 | digital-ui |
| GUI-15 | 鼠标交互全集：左键选择/拖动、右键/中键拖动平移、鼠标滚轮以指针为锚缩放、拖动导线端点、点击引脚开始连线、悬停提示、`SETTINGS_MAC_MOUSE`（Ctrl-左键代替右键、Shift 作为点击修饰键） | `de.neemann.gui.Mouse`、`CircuitComponent.java` 的 `MouseController*`（Select、Move、Wire、Insert、Pipette、Run 等） | 逐项见 `shortcuts.md` 的鼠标交互表；`macMouse` 选项含义一致。 | P0 | M1 | digital-ui |

---

## 13. 国际化与外观（I18N / LOOK）

| ID | 功能 | 源码依据 | 验收要点 | 优先级 | 里程碑 | Crate |
|---|---|---|---|---|---|---|
| I18N-01 | 7 语言字符串外部化（en 1634 / de 1634 / es 1619 / fr 1616 / it 1535 / pt 1619 / zh 1615 键），`Lang.get(key, args...)` 带 `MessageFormat` 占位符 | `src/main/resources/lang/lang_*.xml`、`lang/Lang.java`、`lang_flat.tsv`、`lang_menu.tsv` | 所有界面文案来自资源文件，无硬编码；占位符 `{0}` 等与参数顺序一致；缺键回退英文并记录告警（原版 `TestLang` 保证 en 完整）。 | P0 | M1（zh/en）→ M3（其余 5 种） | digital-ui |
| I18N-02 | 中文优先与中文补全 | `lang_missing.tsv`（en 有而 zh 无的 19 键：6 `key_*`、5 `msg_*`、4 `cli_*`、2 `menu_*`、1 `elem_RegisterFile`、1 `err_*`） | 19 个缺失键全部补译（`RegisterFile` 名称、`run` CLI 帮助、`recoverFromOscillation` 等）；新 UI 新文案直接以中文撰写并同步英文；术语表统一（元件/仿真/隧道/导线…）。 | P0 | M1 | digital-ui |
| I18N-03 | 其余语言（de/es/fr/it/pt）迁移 | `lang_*.xml`、`lang_*_ref.xml`（原版用 `LanguageUpdater` 维护的 diff 文件） | 以 master 的 en 键集合为基准迁移 5 种语言；新增键回退英文；提供 `scripts/check_lang.py` 校验键对齐与占位符一致。 | P2 | M3 | digital-ui |
| I18N-04 | 四主题外观（墨线 / 石墨 / 蓝图 / 荧光）：token 化、即时切换、持久化、对比度校验 | `docs/design/tokens.json`、`scripts/gen_tokens.py`、`docs/design/design-brief.md` | 所有界面与画布颜色取自主题 token（禁止硬编码色值）；切换即时生效并记忆；文字对比度全部通过校验（见 `tokens.css` 生成日志）。原版单一 Swing Metal 外观 + 配色方案不再保留。 | P0 | M1 | digital-ui |
| I18N-05 | 字体与 DPI 缩放：UI 字体（Segoe UI Variable Text / Microsoft YaHei UI）、显示字体（Bahnschrift）、等宽（Cascadia Mono）；`SETTINGS_FONT_SCALING`（100–200%）与系统 DPI | `Screen.java`、`Keys.SETTINGS_FONT_SCALING`、设计 brief §5 | 100%/125%/150%/200% 字体缩放与系统 DPI 1.0–2.0 下布局不破、文字不截断；所有文字 ≥12px（设计 brief 约束）。 | P1 | M1 | digital-ui |
| I18N-06 | 文本格式化引擎（标签上下标/上划线/LaTeX） | 同 EDIT-20 | 同 EDIT-20。 | P1 | M2 | digital-scene |
| I18N-07 | 数值显示格式：`IntFormat`（二/八/十/十六进制、有符号、定点、浮点）与 `ValueFormatter` 输出 | `core/ValueFormatter.java`、`IntFormat.java` | 二/八/十/十六进制、有符号、定点、浮点（v0.27 新增）格式输出与 `SETTINGS_EXPRESSION_FORMAT` 对拍。 | P1 | M2 | digital-core / digital-ui |

---

## 14. 平台与发布（PLAT）

| ID | 功能 | 源码依据 | 验收要点 | 优先级 | 里程碑 | Crate |
|---|---|---|---|---|---|---|
| PLAT-01 | Windows：NSIS 按用户安装包（无需管理员）+ 便携 zip；release 版 `windows_subsystem = "windows"` 不弹控制台；应用图标、开始菜单、卸载、可选文件关联 | `.github/workflows/ci.yml`（草稿）、`crates/app/src/main.rs` | 在干净 Windows 10/11 x64 上：安装→首次启动→打开示例→仿真→卸载全流程通过；便携 zip 解压即用；双击 `.dig` 可打开（若启用关联）。 | P0 | M1（debug 自用）→ M4（安装包） | digital-app (packaging) |
| PLAT-02 | macOS：`.app`（arm64 + x86_64，或 universal）、ad-hoc/开发者签名与公证说明 | 待建 | **暂缓（用户 2026-12-22：先只做 Windows）**——非功能缺失，待用户后续恢复 macOS 交付时按本行验收要点执行（原计划：GitHub Actions `macos-latest` 构建 `.app`/`.dmg`；无签名时给 Gatekeeper 绕过说明，拿到证书后启用签名+公证）。 | P1 | 暂缓（原 M4） | packaging |
| PLAT-03 | Linux：`.tar.gz`/AppImage（+ 可选 `.deb`） | 待建 | **暂缓（用户 2026-12-22：先只做 Windows）**——非功能缺失，待用户后续恢复 Linux 交付时执行（原计划：`ubuntu-latest` 构建、在 glibc 基线发行版上冒烟通过）。 | P1 | 暂缓（原 M4） | packaging |
| PLAT-04 | GitHub Actions CI：fmt/clippy/test（workspace）+ Windows 打包 + 产物上传 | `.github/workflows/ci.yml` | 当前仅 Windows 任务（`windows-latest`）；待用户提供仓库 URL 后推送验证；CI 使用默认 target 目录，Windows 任务通过 `scripts/fetch-fxc.ps1` 准备 `fxc.exe`。macOS/Linux 任务随 PLAT-02/03 暂缓。 | P0 | M1 起持续 | — |
| PLAT-05 | 随包数据：`examples/`（v0.31 189 个示例 + master 增补 10 个 − `BASYS3_IOs.dig`，见 §16）、`lib/`（132 个库文件）、`docu/`（7 语言 PDF 105 页）、`LICENSE`/`NOTICE`/`README` | `D:\digital-ref\Digital-v0.31\Digital\*` | 首次启动即可在元件树看到全部库、在"打开示例"看到示例；GPL-3.0 许可证与 NOTICE 随包分发（原版文档 PDF 的许可证需核对后再决定是否随包，见 §17）。 | P1 | M1（lib）→ M4（完整） | digital-app |
| PLAT-06 | 配置/缓存目录：Windows `%APPDATA%\digital-rs`、macOS `~/Library/Application Support/…`、Linux `$XDG_CONFIG_HOME`/`~/.config`；日志目录 | 原版 `Settings.java`、`XDG_CONFIG_HOME`（v0.31） | 配置可移植（纯文本）、损坏可恢复；不写入安装目录（便携模式 `--portable` 列为待确认项）。 | P1 | M1 | digital-app |
| PLAT-07 | 发布流程：版本号（SemVer，GPL-3.0 声明、源代码归档）、Release Notes、变更日志、发布脚本（`cargo dist` 或自写脚本） | 待建 | 每个 M 里程碑打 tag 并出预发布包。 | P1 | M4 | — |

---

## 15. 有意偏差登记（Intentional Deviations）

**唯一的功能性偏差：Java 元件 jar（`JarComponentManager` / `CustomElement` / `ElementTypeDescriptionCustom`）由 WASM 插件 ABI 取代。**

| 维度 | 原版 Digital | digital-rs | 影响与缓解 |
|---|---|---|---|
| 扩展形式 | 用户编写 Java 类实现 `CustomElement`/`Element`，打包为 jar，在设置 `jarPath` 指定路径后由 `JarComponentManager` 扫描加载；可在自定义元件中实现 HDL 生成（v0.24） | 插件为 `.wasm` 组件（WASI 预览 1 子集 + 自定义 `digital:element` 接口），带 `plugin.toml` 清单；在设置 → 插件 中安装/启用/卸载；沙箱化（无隐式网络/文件系统，能力需声明并由用户确认） | 现有 Java jar 元件**不能直接加载**；提供从 Java 元件到 WASM 的迁移指南与 1–2 个官方示例插件（如自定义门 + 带 HDL 模板的元件）。原版内置元件不受影响（全部用 Rust 原生实现）。 |
| 加载时机 | 启动时/设置变更后（`jarPath` 需重启） | 插件管理器安装后即时注册到元件树/命令 | 更严格的能力披露与版本校验（ABI 版本不匹配拒绝加载并说明） |
| 安全模型 | 与主程序同权限（JVM 内任意代码） | WASM 沙箱 + 能力声明；失败/超时/无限循环可被宿主终止 | 复杂度上升，但这是唯一需要偏离原架构的地方，已在计划中批准 |
| HDL 导出 | Java 元件可返回 HDL 模板 | ABI 提供 `hdl_template(kind)` 导出函数（VHDL/Verilog 模板 + HGS 兼容占位符） | M3 交付最小 ABI + 文档；未实现 HDL 能力的插件在导出时给出明确错误 |
| 状态 | — | M1 定义 ABI 草案；M3 实现宿主与插件管理器 UI | 在 `parity-matrix.md` 的 DEVIATION-01 跟踪 |

**以下为呈现层/工程层变化，不构成功能缺失（记录以免评审时误判为偏差）：**

1. UI 全面重设计（GPUI 原生、四主题、命令面板 `Ctrl+K`、新设置对话框、`[原理图|波形|测试]` 视图分段控件、动效规范、中文优先）——所有原版功能在新 UI 中均有对应入口，见 `docs/design/design-brief.md`。
2. 不使用 Swing/AWT/Java；配置文件格式改为纯文本（不读取 Java `Preferences` 二进制与旧 `.digital.cfg`；可选提供导入工具，见 §17）。
3. 图标与视觉资产重新绘制（不复制原版 Swing 图标）。
4. 报错文案重新撰写（中文优先，英文同步）；错误**类别**与定位信息保持等价。
5. 远程控制/插件/CLI 帮助文本的排版与措辞可读性优化（协议帧与退出码保持兼容）。
6. 更新检查指向本仓库发布源，而非原版 GitHub 仓库。

---

## 16. 基线版本核对：v0.31 发行版 → master `d4f2825`

| 维度 | v0.31（2024-09-03） | master `d4f2825`（2026-11-20） | 结论 |
|---|---|---|---|
| 顶层类 | 750 | 840（+90 = 89 个 `package-info` + `CLI` 启动类） | 无新增功能类；`LICENSE`/包文档补齐 |
| 元件声明 | 109 | 109（`inventory.json`） | 无变化 |
| 库 `.dig` | 132 | 132 | **逐字节一致**（`lib_diff`：only_v31=0，only_master=0） |
| 主示例 `.dig` | 189（`examples/`，不含 lib） | 198（`src/main/dig` 不含 lib）：多 10 个（`graphicRam/mandelbrot/*.dig` 5 个、`test/*.dig` 5 个），少 `hdl/BASYS3_IOs.dig` 1 个 | 以 master 为准；示例语料合并两者 |
| 测试资源 `.dig` | — | 390（`src/test/resources`） | 作为测试与对拍语料 |
| lang_en 键 | — | 1634 | 以 master 为准；zh 补 19 键 |
| 文档 | `docu/Documentation_{en,zh,de,es,fr,id,it,pt}.pdf` | 源码 `src/main/resources/lang/howTo.md` 等 | 功能参考以 master 源码 + v0.31 105 页英文文档为准 |

**对测试语料的含义**：v0.31 `Digital.jar` 可以作为 master 行为基线（无新增功能类、库文件逐字节一致），所以 `test_baseline*.json` 用 v0.31 jar 采集的结果对 master 目标有效；master 独有的 10 个示例在 M2 用 `digital-rs` 自测（`test_baseline_dig_test.json` 用 master 的 `src/test/resources/dig/test` 采集）。

---

## 17. 开放问题与待确认决策

| # | 问题 | 当前建议 | 阻塞 |
|---|---|---|---|
| Q1 | 应用显示名与可执行文件名（`digital-rs` / "Digital RS" / 其他）、包标识（`dev.zsf0201.digital-rs` 或自定）、发布者名（NSIS/签名用） | 显示名 `Digital RS`，可执行文件 `digital-rs.exe`，包标识 `dev.zsf0201.digital-rs` | 影响 NSIS、文件关联、图标、关于页；M1 内可先用占位 |
| Q2 | 是否保留原版 `ColorScheme` 预设/自定义配色（超出四主题） | 四主题取代；SVG/PNG 导出的 `-highContrast`/`-monochrome` 保留；自定义配色不进 M1–M4 | 仅影响 GUI-13 标记 |
| Q3 | 是否需要读取旧 `.digital.cfg`/Java Preferences 迁移设置 | 不读取；M3 可加"导入 Java 设置"工具（低优先级） | 无 |
| Q4 | `experimental` 模式（动画 GIF 导出）是否保留 | 保留在 CLI 标志/隐藏开关中，M4 补齐 | 影响 FILE-10 排期 |
| Q5 | MIDI / Telnet 平台后端优先级与许可 | Telnet 用纯 Rust 标准库（无额外依赖）；MIDI 用 `midir`（MIT）或延后到 M4 | 影响 PERIPH-05/06 |
| Q6 | 是否在 CI 中安装 JRE 下载 v0.31 `Digital.jar` 作为对拍 oracle | 不上传 jar 到仓库；CI 可选 job 用 `DIGITAL_REF_JAR` secret/缓存；默认 `cargo test` 只跑内嵌黄金用例 | 影响 PLAT-04 与 test-corpus 对拍 |
| Q7 | macOS 签名/公证证书与 Linux 发行格式（AppImage / deb / tar.gz / rpm） | **已确认（用户 2026-12-22）：先只做 Windows**；macOS/Linux 打包与 CI 暂缓（PLAT-02/03），待用户后续指示再恢复，届时再定签名证书与发行格式 | 已关闭（暂缓，非偏差） |
| Q8 | 是否随包分发原版 `docu/*.pdf`（许可证核对）与 189 个示例（GPL-3.0 数据） | 示例与 lib 随包（GPL-3.0，保留 NOTICE）；PDF 若许可证允许也随包，并在帮助中心提供中文重写版 | 影响 PLAT-05 与 GUI-11 |
| Q9 | 高对比度/紧凑密度等附加主题是否在四主题之外另做 | 不做；四主题已含浅色/深色各二，对比度全部通过 | 影响 I18N-04 范围 |
| Q10 | GitHub 仓库 URL（推送与 CI 验证用） | 待提供 | 阻塞 PLAT-04 实际运行 |

---

## 18. 参考索引

- 源码：`D:\digital-ref\Digital\src\main\java\de\neemann\digital\`（master `d4f2825`）
- 发行包：`D:\digital-ref\Digital-v0.31\Digital\{Digital.jar, examples, lib, docu, ReleaseNotes.txt}`
- 原始数据：`docs/parity/tools/`
  - `inventory.json` / `inventory.py` / `DumpLib.java` — 元件清单、库树、`.dig` 用量
  - `keys.tsv`、`keys_full.tsv` — `Keys` 属性键（138 个）
  - `shortcut_scan.txt` + `shortcut_scan.py` — 源码快捷键扫描（`shortcuts.md` 的底稿）
  - `lang_flat.tsv`、`lang_menu.tsv`、`lang_missing.tsv` — 语言键（en/zh）
  - `test_baseline.json/.csv`、`test_baseline_dig_test.json/.csv`、`test_run_baseline.py`、`test_scan_corpus.py` — 测试语料扫描与 v0.31 jar 基线
  - `api_docs.txt` / `api_dump.txt`、`pkg_tree.txt`、`gui_classes.tsv` — 包/类/文档清单
  - `v031_diff.txt`、`compare_v031.py`、`lib_v031.tsv` — 版本差异与库一致性
  - `gen_components_csv.py` — 重新生成 `components.csv`
  - 临时源码摘录（原 `_ctx_*.txt` 等）已清理；追溯请直接查上述参考树并按各条"源码依据"列定位
- 设计：`docs/design/design-brief.md`、`docs/design/tokens.json`、`docs/design/mockups/shots/`（24 张）
- 对等矩阵：`docs/parity/parity-matrix.md`

