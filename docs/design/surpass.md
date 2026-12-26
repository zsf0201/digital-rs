# 超越清单：原版 Digital 缺陷研究与 Rust/GPUI 超越设计（Surpass）

> 版本 0.1（2026-12-22，M0）· 依据：Digital master `d4f2825` 源码 + v0.31 发行包在本机实测 · 关联：[`PROJECT.md`](../PROJECT.md)、[`design-brief.md`](design-brief.md)、[`parity-matrix.md`](../parity/parity-matrix.md)
>
> 用户 2026-12-22 指示：**"功能上一个不落下"不等于无脑照搬**——要深入研究原版 Digital 的功能与实现方式有哪些缺点，并用 Rust/GPUI 换一种方式**完全超越**。本文档是这项研究的结论与验收契约。

## 1. 原则：功能下限，体验上限

- **146 个 parity ID 是功能下限**（[`feature-audit.md`](../parity/feature-audit.md)）：原版有的功能一个不能少，`.dig`/测试向量/CLI 的**可观察语义**必须对等，包括 [§10.2](../PROJECT.md#102-原版行为修正与怪癖不要修正对等优先) 列出的原版怪癖。
- **SUP 清单是体验上限**：针对原版实现的可证实缺陷，在性能、可靠性、可观测性、可用性、扩展性上做"换一种做法"的超越。原版是功能规格，不是实现范本。
- 三条边界（任何 SUP 都不得违反）：
  1. **旧协议冻结**：`.dig`/`.fsm`/`.tru` 文件格式、默认 CLI 输出与退出码、测试向量执行语义、GUI 既有快捷键与鼠标手势，一律按对等文档保持。
  2. **同语义重实现或纯增补**：内部数据结构/调度/渲染可以彻底换（用对拍与差分测试证明等价）；新能力只能"加开关、加参数、加视图、加导出格式"，默认不改变旧行为。
  3. **改旧行为 = 偏差**：任何会改变旧可观察结果的改进，都必须降级为可选开关，或按 [`parity-matrix.md`](../parity/parity-matrix.md) §3 登记为 `DEVIATION-02…` 并经用户确认。
- SUP 编号（`SUP-01`…`SUP-18`）独立于 146 个功能 ID，不计入对等完成度；它是 M1–M4 的**附加交付目标**。验收指标一栏现在都是"目标值"，M4 用同一台机器、同一份数据实测后回填（见 §4.2）。

## 2. 原版实现速写与证据

原版是 Java 8+ / Swing 应用：`Model` 用对象图与同步双缓冲传播值；GUI 以 `Main`（JFrame）为单文档窗口；文件读写走 XStream 反射映射 XML；测量与波形是 `ValueTable` + `DataPlotter` + Swing `GraphDialog`；元件扩展靠 Java 组件 jar（`URLClassLoader`）；配置是 `~/.digital.cfg` + Java `Preferences`。用户可见的"慢、卡、怕丢、难查、扩展危险"大多来自这些实现选择，而不是功能本身。

### 2.1 本机实测基准（2026-12-22）

参考机器：Intel Core i5-10300H（4 核 8 线程）· 15.9 GB RAM · NVIDIA GeForce RTX 2060 Laptop（系统另有虚拟显示适配器，图形验收必须在物理显示输出上重测）· Windows · JDK 27（`D:\java\jdk27\bin\java.exe`）· Digital v0.31 `Digital.jar`，工作目录为 `examples/`。命令用 Python `subprocess` 墙钟计时，单次采样，只用于量级判断。

| 命令（`java -cp Digital.jar CLI …`） | 实测墙钟 | 退出码 / 说明 |
|---|---:|---|
| `java -version`（纯 JVM 启动参照） | 63 ms | 0 |
| `CLI`（无参数，只打印帮助） | 612 ms | 100；`bogus` 子命令 553 ms |
| `CLI test -circ does_not_exist.dig` | 1233 ms | 200；加载失败也先付出约 1 s 固定开销 |
| `CLI test -circ combinatorial/FullAdder.dig` | 1997 ms | 0；最小测试仍约 2 s |
| `CLI stats -dig combinatorial/FullAdder.dig` | 2002 ms | 0 |
| `CLI test -circ processor/ProcessorTest.dig` | 1984 ms | 0 |
| `CLI stats -dig sequential/conway/Conway.dig` | 2358 ms | 0；`Conway.dig` 3,087 KB、6,010 个 visualElement、14,554 条 wire |
| `CLI svg -dig sequential/conway/Conway.dig -svg <tmp>` | 3056 ms | 0；输出 SVG 5.73 MB |
| examples 基线（`docs/parity/tools/test_baseline.json`） | 79.6 s | 98/98 文件、414/414 用例通过；4 worker；文件耗时累计 315.0 s |
| `dig/test` 基线（`test_baseline_dig_test.json`） | 110.1 s | 176 文件通过 + 4 预期失败；4 worker；文件耗时累计 437.2 s |

### 2.2 源码证据索引（master `d4f2825`）

| 编号 | 位置 | 事实 |
|---|---|---|
| E01 | `core/Model.java:57,293-311` | 振荡阈值默认 1000；`stepWithCondition` 为 `synchronized`；超阈值后再跑 100 步（`COLLECTING_LOOP_COUNTER_OFFS`），把各步 `nodesToUpdateNext` 的**并集**收进 `oscillatingNodes` 后抛 `err_seemsToOscillate`（不是精确环） |
| E02 | `core/Model.java:334-357` | `doMicroStep` 为 `synchronized`；双 `ArrayList<Node>` 交换；无噪声时先全量 `readInputs` 再全量 `writeOutputs`；噪声时每微步 `Collections.shuffle(nodesToUpdateAct)`（默认 RNG，无种子） |
| E03 | `undo/UndoManager.java:58-67,107-124` | `apply` 首次修改前 `createDeepCopy()`；`undo()` 每次都从 `initial.createDeepCopy()` 重放前 `n-1` 条修改（O(历史长度)）；`fsm/` 包未使用 `UndoManager`（源码检索），FSM 编辑无撤销/重做 |
| E04 | `gui/Main.java:1848-1869`（`new Timer(100` 在 1855） | `UpdateViewPeriodic`：`new Timer(100, … circuitComponent.graphicHasChanged())`，实时仿真图形刷新上限 10 Hz；STARTED 启动、CLOSED/BREAK 停止 |
| E05 | `gui/components/CircuitComponent.java:897-958,936-937,239-250` | `paintComponent` 维护整窗 `BufferedImage`，`graphicHasChangedFlag` 时全量重画；重绘 >500 ms 自动 `antiAlias=false`，<50 ms 才恢复；滚轮缩放每步 `graphicHasChanged()` |
| E06 | `draw/elements/Circuit.java:303-333` | `drawTo` 先 `modelSync.read` 读取所有导线/元件观察值，随后遍历全部 `wires` 与 `visualElements` 逐个绘制；无可见区域裁剪 |
| E07 | `data/ValueTable.java:85-98` | 达到 `maxSize` 后每次 `add` 执行 `while (values.size() >= maxSize) values.remove(0)`（`ArrayList` 头部删除，O(n)/样本，长记录二次退化） |
| E08 | `data/DataPlotter.java:104-117` | 实时数据（`modelSync != NOSYNC`）每次绘制都在 `modelSync.read` 内 `new ValueTable(dataOriginal)` 克隆整张表 |
| E09 | `gui/components/data/GraphComponent.java:72-77` | `paintComponent` 固定 `Color.WHITE` 填充背景再绘制（不随主题）；交互只有滚轮缩放、拖动平移、适配 |
| E10 | `gui/components/CircuitTransferable.java:36-56,60-86` | 剪贴板唯一格式 `DataFlavor.stringFlavor`，内容为 XStream XML；粘贴把任意字符串直接交给 `xStream.fromXML` |
| E11 | `draw/elements/Circuit.java:182-197` | `save(File)` 直接 `save(new FileOutputStream(filename))`：先截断目标再写 UTF-8 XML；无临时文件、无备份、无自动保存/恢复（全源码检索无 autosave/recovery） |
| E12 | `gui/SettingsBase.java:34-66,90-98` | 设置 XML 默认写 `~/.digital.cfg`（非 Windows 可用 `XDG_CONFIG_HOME`）；解析异常 `printStackTrace()` 后静默使用默认值；任何属性变化都同步直接 `new FileOutputStream(filename)` 覆写，写入失败仅 `printStackTrace()` |
| E13 | `gui/FileHistory.java:23,44-56` | 最近文件最多 15 条，存 `Preferences.userRoot().node("dig").node("hist")`（Windows 下是注册表） |
| E14 | `gui/Main.java:2227`、`gui/release/CheckForNewRelease.java:21,35-66` | `main()` 启动即调用 `CheckForNewRelease.showReleaseDialog(main)`；距上次 ≥24 h 就新开线程联网检查，发现新版本弹提示（无需用户同意） |
| E15 | `draw/library/JarComponentManager.java:58-81` | 读 Manifest `Main-Class` → `new URLClassLoader(new URL[]{jar})`（默认父加载器）→ `loadClass`/`newInstance()` → 强转 `ComponentSource` → `registerComponents`；无沙箱、无卸载/重载、无资源限额、绑定 JVM |
| E16 | `hdl/hgs/Parser.java:121-133,365-370`、`hdl/hgs/HGSEvalException.java:44-48` | 语法错误 `newParserException` 只生成 `ParserException(message + " (file:line)")` 并抛出（单错即停，无列号/span/恢复）；求值错误只追加 `"; line N"` |
| E17 | `gui/components/ElementHelpDialog.java:90-125,164-…` | 每次打开帮助都调用 `writeFullHTMLDocumentation` / `exportHTMLDocumentation` 生成整份 HTML，再塞进 `JEditorPane("text/html")`；无搜索/筛选 |
| E18 | `resources/lang/lang_en.xml` vs `lang_zh.xml`（解析实测） | en 1634 键 / zh 1615 键；zh 缺 19 键，含 `msg_testVectorHelp`、`msg_fsmHelp`、`msg_expressionHelp`、`msg_testExp_N0_found_N1`、`key_recoverFromOscillation_tt` 等帮助与 FSM/CLI 文案（缺键回退英文）；`Keys.java:500` 语言键标 `setRequiresRestart()`，`Main.java:848-850` 改语言后弹 `msg_restartNeeded`（需重启） |
| E19 | `cli/CommandLineTester.java:72-87`、`testing/FolderTestRunner.java:63,202` | CLI 单文件内测试串行循环；目录测试跑在单个 `Thread` 内逐文件 `new TestExecutor(tc, circuit, library).execute()`；无并行/超时/结构化输出 |
| E20 | `draw/model/RealTimeClock.java:77-79,93-140,149-170` | 约 ≤500 kHz 用 `scheduleAtFixedRate` 定时翻时钟；更高频率起专门忙等线程反复 `model.modify(...)`（每次抢模型锁）；频率显示用 `System.currentTimeMillis()` |
| E21 | `gui/Main.java:93,554-561,594-601,1667-1675`、`lang_en.xml`（`menu_find_tt`） | `Main extends JFrame`；每个电路开一个新 `Main` 窗口（`new MainBuilder()…build().setVisible(true)`），无标签页；`Ctrl+F` 为输入框查找标签/网络名/引脚号 |
| E22 | `gui/Main.java:2166-2178`、源码检索 | 所有平台强制 `MetalLookAndFeel`；`gui/**` 中 `AccessibleContext`/`getAccessibleContext`/`setAccessibleName` 引用 0 处，`setMnemonic` 引用 0 处 |
| E23 | `draw/graphics/Style.java:32-130,191-193`、`draw/graphics/ColorScheme.java:144+` | 样式颜色常量是静态的，绘制时通过全局 `ColorScheme.getSelected()` 解析；配色是进程级可变全局状态，图表/对话框难独立主题化 |
| E24 | 本机实测（§2.1） | `CLI` 帮助 612 ms；FullAdder 测试 1997 ms；Conway stats 2358 ms；Conway SVG 3056 ms；JVM 启动参照 63 ms |
| E25 | `core/wiring/Splitter.java:266-268`、`core/ObservableValue.java:20-35`、`core/arithmetic/Mul.java:50-71` | 值以 `long` + 位掩码表示；Splitter 位宽 >64 抛 `err_spitterToManyBits`，`Mul` 输出 >64 位报错——64 位是原版信号宽度硬上限 |
| E26 | `draw/shapes/DataShape.java:34-98`、`gui/components/data/ValueTableObserver.java:36-62` | 数据图/示波器按 STEP 或 MICROSTEP 事件向 `ValueTable` 追加整行 `Value`；`maxSize` 来自 `Keys.MAX_STEP_COUNT`/`SETTINGS_MAX_STEP_COUNT`；每个样本分配 `Value[]` 与 `TestRow` |

## 3. 超越清单（SUP-01 … SUP-18）

**性质**：`内部重实现` = 换实现、可观察语义不变（须对拍证明）；`纯增补` = 加视图/参数/导出/开关，默认行为不变；`需确认` = 默认行为有可见变化或新语义，见 §5。**下面所有验收数字均为目标值**，M4 在同机实测后回填结果。

| 编号 | 主题 | 性质 | 里程碑 | 验收目标（摘要） |
|---|---|---|---|---|
| SUP-01 | 仿真内核编译化 + 事件驱动调度 | 内部重实现 | M1 / M4 | 最小 CLI 测试 ≤150 ms；examples 全量 ≤25 s；Conway stats ≤500 ms |
| SUP-02 | 确定性噪声种子 + 精确振荡定位 | 纯增补（可选开关） | M2 | 同 seed 10 次逐字节一致；构造环 100% 定位；默认报错文本不变 |
| SUP-03 | 持久化命令栈撤销/重做 + FSM 撤销 | 内部重实现 + 纯增补 | M1 / M2 | 1 万条历史后单次撤销 ≤16 ms；FSM 支持 Ctrl+Z/Ctrl+Y |
| SUP-04 | 波形/数据列存环形缓冲 + 零拷贝快照 | 内部重实现 | M2 | 100 万样本采样开销 <5%；重绘 0 次整表克隆；1000 万样本 <16 ms/帧 |
| SUP-05 | 双光标测量、事件表与主题化图表 | 纯增补 | M2 | Δt/ΔV 正确；四主题对比度 ≥4.5:1；导出图与屏幕一致 |
| SUP-06 | 视口裁剪 + 缓存 + 显示器刷新率渲染 | 内部重实现 | M1 / M4 | Conway 1080p 平移缩放 ≥60 fps；5000/5000 实时高亮 ≥60 fps；冷开 ≤500 ms |
| SUP-07 | 原子保存 + 自动保存 + 崩溃恢复 | 内部重实现 + 增补 | M1 / M2 | 故障注入 1000 次 0 损坏；3 MB 保存 ≤50 ms；崩溃恢复 100% 成功 |
| SUP-08 | 强校验配置 + 原子写 + 不写注册表 | 内部重实现 + 增补 | M1 / M2 | 20 种损坏样本 0 崩溃且有可见提示；1000 次强杀写不损坏；0 注册表写入 |
| SUP-09 | 多格式剪贴板 + 安全粘贴校验 | 纯增补 | M1 / M2 | 三向复制粘贴往返一致；20 例恶意/随机文本 0 panic |
| SUP-10 | WASM 插件能力沙箱 + 热重载 | 纯增补（DEVIATION-01 内） | M3 | 死循环插件 ≤100 ms 中止且 UI 不卡；卸载内存回落；10 次热重载无泄漏 |
| SUP-11 | 多错诊断 + 精确 span + JSON 输出 | 纯增补 | M2 / M3 | 10 处语法错误一次报 ≥8 处；JSON 过 schema；默认文本黄金测试 100% 一致 |
| SUP-12 | 离线帮助索引 + 上下文帮助 + 搜索 | 纯增补 | M3 | 打开 ≤50 ms；241 元件搜索首结果 ≤20 ms；0 空条目 |
| SUP-13 | i18n 键完整性门禁 + 运行时切换 | 内部重实现 + 需确认 | M1 / M3 | 7 语言占位符 0 缺失；切换后 5 屏无残留；zh 无英文回退 |
| SUP-14 | 测试运行器并行 + 超时 + 结构化报告 | 内部重实现 + 纯增补 | M1 末 / M2 | examples ≤10 s；dig/test ≤15 s；默认 stdout 与 oracle 100% 一致；超时用例 2 s 中止 |
| SUP-15 | 实时时钟单调调度与低开销高频 | 内部重实现 | M2 / M4 | 1 kHz 误差 ≤0.1%，1 MHz ≤1%；高频线程 CPU ≤5%；休眠恢复不假振荡 |
| SUP-16 | 标签页/会话恢复/命令面板/查找替换 + 手动更新检查 | 纯增补 + 需确认 | M1 / M2 | 10 个电路标签切换 ≤30 ms；会话 100% 恢复；冷启动 0 网络连接 |
| SUP-17 | 全键盘可达、高对比/色弱冗余、IME 正确 | 纯增补 | M1 / M4 | 纯键盘完成编辑-保存-测试全流程；微软拼音 0 误触发；200% DPI 无截断 |
| SUP-18 | 宽位宽信号（>64 位，opt-in）与大电路编辑 | 需确认（默认关闭） | M3–M4 | opt-in 下 128 位算术/寄存器测试通过；默认 64 位上限行为逐项保持 |

### SUP-01 仿真内核：编译化求值 + 事件驱动调度

- **原版证据 / 缺陷**：E01、E02、E24。对象图逐节点虚调用传播，`stepWithCondition` / `doMicroStep` 全程 `synchronized`；每个 CLI 调用先付 0.6–2 s JVM 与反射开销（最小用例 `FullAdder.dig` 1.997 s，`examples` 全量 79.6 s）。
- **超越方案**：`digital-core` 把电路"编译"为扁平节点表（SoA：类型码、输入/输出槽、位宽、掩码），按拓扑分层并用 dirty 队列只重算受影响的节点。**无噪声时严格保持原版语义**：先对当前待更新集合全部 `readInputs` 再全部 `writeOutputs`（零延迟组合环的步进顺序对拍逐值一致）；噪声点保留原版洗牌语义（见 SUP-02）。求值器不带锁，UI 通过版本号快照读取；CLI 与 GUI 共用同一实现，CLI 冷启动不初始化 GPU/GPUI。
- **验收目标**：`CLI test -circ combinatorial/FullAdder.dig` 墙钟 ≤150 ms（原 1.997 s）；`examples` 全量 `CLI test` ≤25 s（原 79.6 s）；`stats Conway.dig` ≤500 ms（原 2.358 s）；release 内核稳定吞吐 ≥10 M 节点更新/秒（i5-10300H 单线程）。
- **兼容风险**：低——以全语料差分对拍 + 245 个原版 Java 测试类移植中的仿真相关用例证明逐值等价；零延迟竞争与噪声顺序为专项回归。
- **里程碑 / 工作流**：M1 基础模型与调度（A）；M4 性能实测（A + E）。

### SUP-02 确定性噪声种子与精确振荡诊断

- **原版证据 / 缺陷**：E01、E02。噪声仿真每微步 `Collections.shuffle(nodesToUpdateAct)` 用默认 RNG、无种子，竞争类电路（多驱动、非确定振荡）不可复现；振荡检测把最后 100 步的待更新节点**并集**上报（`oscillatingNodes.addAll(...)`），既不是最小环也不给周期，用户只能看到 `err_seemsToOscillate`。
- **超越方案**：新增可选"确定性噪声"模式：显式 PRNG（SplitMix64/Xoshiro，种子首步记录并在状态栏/日志展示），同一 seed 可重放；CLI 新增 `--noise-seed <u64>`（纯增补，不改变默认路径）。振荡诊断在抛错时附带结构化报告：检测到的状态重复周期、稳定环成员（交集去噪）、单调增长节点、最后一次值摘要；GUI 高亮候选环、允许一键展开波形并跳到振荡起点。默认错误文案与阈值保持原样。
- **验收目标**：同一 seed 连续 10 次运行结果逐字节一致；3 个手工构造环（反相器环、两节点奇环、带分支的伪振荡）全部 100% 定位到精确环成员与周期；默认（未指定 seed）行为与原版一致（黄金测试）。
- **兼容风险**：低（纯增补：默认仍每次随机，仅额外记录种子并允许可选重放/固定种子，无需偏差确认；§5 脚注）。
- **里程碑 / 工作流**：M2（A 内核 + B 诊断呈现）。

### SUP-03 持久化命令栈撤销/重做 + FSM 撤销

- **原版证据 / 缺陷**：E03。`UndoManager.apply` 在任何修改前对整份电路做 `createDeepCopy()`；`undo()` 每次都从 `initial` 深拷贝并**重放前 n-1 条修改**，单次撤销 O(历史长度)；`fsm/` 包完全没有接入撤销；`TableDialog` 等各自持有独立 UndoManager，跨对话框不连续。
- **超越方案**：统一文档级命令总线（`Action` 即命令，含 `apply`/`invert` 或结构共享快照），电路与 FSM 编辑器共享同一撤销栈；连续拖动/输入合并为一条；历史按内存预算淘汰最旧条目而非无限增长；撤销栈随自动保存落盘（崩溃后仍可撤销）。视图只发命令（与设计 brief §9 的 `Action` 统一入口合一）。
- **验收目标**：10,000 条历史后单次撤销/重做 ≤16 ms（原版随历史长度线性劣化）；1,000 步撤销/重做后进程内存增量 ≤50 MB；FSM 编辑器的 Ctrl+Z / Ctrl+Y / Ctrl+Shift+Z 与主窗口一致；崩溃恢复后撤销栈可继续使用。
- **兼容风险**：低（内部重实现；FSM 撤销是原版没有的增补）。撤销粒度与原版可能有细微差异（合并不改变结果，只改变步数）——M2 用操作序列快照测试约束。
- **里程碑 / 工作流**：M1 主编辑器（B）；M2 FSM 接入（D + B）。

### SUP-04 波形/数据记录：O(1) 列存环形缓冲 + 零拷贝快照

- **原版证据 / 缺陷**：E07、E08、E26。`ValueTable.add` 满容量后每样本 `while (values.size() >= maxSize) values.remove(0)`，`ArrayList` 头部删除 O(n)，长记录呈二次退化；`DataPlotter.drawTo` 每次重绘在 `modelSync.read` 内 `new ValueTable(dataOriginal)` 克隆整张表；每个样本分配 `Value[]`/`TestRow`。
- **超越方案**：示波器/数据图/测量表统一走 `digital-core` 的列式记录器：时间戳列 + 每信号一列（内联 64 位字 + 位宽/W 掩码，宽信号走 SUP-18 的大整数列），定长分块环形缓冲，满容量 O(1) 覆盖；跟踪/触发（`ScopeTrigger`、`Record`）在写入路径上以位掩码过滤，不产生额外对象；渲染通过"读快照版本号 + 区间切片"访问，不持模型锁、不复制整表；`maxSize` 只决定保留窗口，不再决定每次采样成本。
- **验收目标**：`maxSize` 设为 100 万并录满 100 万样本，采样路径相对无记录开销 <5%（原版随样本数线性上升）；10 万样本记录期间触发 100 次重绘，整表克隆/大块分配次数 = 0（分配计数器测试）；1000 万样本滚动窗口下单帧上屏 ≤16 ms；记录内容与原版 `ValueTable` 逐样本一致（差分测试）。
- **兼容风险**：低（只换内存与同步方式；`-verbose` 值表输出与测试结果逐字节对拍）。
- **里程碑 / 工作流**：M2（A 记录器 + B 波形视图）。

### SUP-05 双光标测量、事件表与主题化图表

- **原版证据 / 缺陷**：E09 与 §2.2 研究记录。`GraphComponent.paintComponent` 固定 `Color.WHITE` 填充背景，深色主题下刺眼且不随设置；`GraphDialog` 只有缩放/平移/适配/导出 SVG/数据表，没有光标、Δ 测量、边沿或周期读数；数据图与符号/对话框主题割裂。
- **超越方案**：波形与数据图全部走主题令牌（四主题各自的地面/网格/波形色，对比度继续由 `gen_tokens.py` 校验）；双光标 A/B（鼠标拖动或键盘 `[`/`]` 移动、`Shift` 联动），显示 Δt 与每信号 Δ 值（按信号格式：十进制/二进制/十六进制，设计稿示例 31.5 ns）；单信号读数（当前值、边沿计数、周期/频率、占空比）；事件表列出跳变（时间、信号、旧值→新值），点击定位光标；书签/注释；导出 PNG/SVG 跟随当前主题并保持与屏幕一致；值表、真值表、卡诺图同样主题化。
- **验收目标**：在 `trafficLight` / UART 示例波形上两光标测得 Δt 与手算一致（含设计稿 31.5 ns 样例）；四主题下图表文字与波形对比度 ≥4.5:1（`gen_tokens.py --check` + 目检）；事件表 10 万事件滚动流畅（≤16 ms/帧）；导出 PNG 与屏幕像素级一致（同 DPI）。
- **兼容风险**：低（纯增补；原版 `GraphComponent` 的缩放/平移/适配手势保持，见 shortcuts）。
- **里程碑 / 工作流**：M2（B + A 事件流）。

### SUP-06 画布渲染：视口裁剪 + 缓存 + 跟随显示器刷新

- **原版证据 / 缺陷**：E04、E05、E06。`paintComponent` 维护整窗 `BufferedImage`，任何变化全量重画；`Circuit.drawTo` 遍历全部 `wires` 与 `visualElements`，无可见区域裁剪；耗时 >500 ms 悄悄关抗锯齿、<50 ms 才恢复；滚轮缩放每一步触发整图重绘；实时仿真由 `new Timer(100, …)` 以 10 Hz 固定重画整图。
- **超越方案**：复用并演进 `crates/scene` 的相机/AABB 裁剪/LOD/DrawList；静态电路按瓦片（如 256×256 场景单位）光栅化缓存，平移只合成、缩放只重算可见瓦片；仿真值高亮、悬停、选择、测量标注走独立叠加层，不触发静态图重绘；模型版本号驱动重绘，合并到显示器刷新（vsync/帧调度），而不是 10 Hz 定时器；电平标签按 LOD 简化但文字不模糊；抗锯齿策略稳定（不按耗时偷偷开关），小字号文本始终走字形图集缓存。
- **验收目标**：`Conway.dig`（6,010 个 visualElement、14,554 条 wire）在 1920×1080 下平移/缩放稳定 ≥60 fps（帧时间 p95 ≤16.7 ms）；5000 元件 / 5000 导线实时仿真高亮 ≥60 fps（真机、物理显示输出）；冷开 Conway 到首帧 ≤500 ms；连续 10 s 实时仿真无 >1 帧卡顿（帧时间序列记录在验收工具中）。
- **兼容风险**：低（纯呈现层；`crates/scene` 已有 8 个几何/裁剪测试为基）。注意本机有虚拟显示适配器，60 fps 必须在 NVIDIA 物理输出上重测（§4）。
- **里程碑 / 工作流**：M1 基础画布（B）；M4 真机性能验收（B + E）。

### SUP-07 原子保存、备份与崩溃恢复

- **原版证据 / 缺陷**：E11。`Circuit.save(File)` 直接 `new FileOutputStream(filename)`：先截断旧文件再写 UTF-8 XML，写到一半崩溃/断电/磁盘满就同时失去新旧两份；全源码检索无自动保存、无恢复、无备份。
- **超越方案**：保存协议 = 写同目录临时文件（`<name>.dig.tmp-<pid>`）→ 写透 + fsync → 原子替换（Windows `ReplaceFileW`/`MoveFileEx(MOVEFILE_REPLACE_EXISTING)` 封装，杀毒/索引器占用时退避重试）→ 失败时保留旧文件并给可操作错误；可选轮转备份（最近 N 份，默认关，见 §5）；周期性自动保存与命令日志写入 `%LOCALAPPDATA%\Digital-RS\recovery\`（不污染用户目录），仅对未保存修改的文档；正常关闭清理；启动时发现残留恢复记录 → 恢复面板（逐文档显示时间、来源、差异预览：恢复 / 另存 / 丢弃）；恢复器永不自动覆盖用户文件。`.dig` 内容与字节格式完全不变（原版仍可打开）。
- **验收目标**：故障注入测试（保存各阶段 `TerminateProcess` 与可注入 I/O 错误）1,000 次后目标文件 100% 为"旧完整版"或"新完整版"，0 次半截文件；保存 3 MB 的 `Conway.dig` ≤50 ms（NTFS SSD）；强杀进程后重启 100% 检出恢复并还原到最后一条已确认命令；恢复日志默认上限 100 MB 并自动清理。
- **兼容风险**：低（文件语义不变；新增恢复区目录与临时文件命名需加入 `.gitignore` 建议）。自动保存/恢复默认开启属增补（§5 D-03），轮转 `.bak` 默认关。
- **里程碑 / 工作流**：M1 保存基础（C）；M2 自动保存与恢复面板（C + B）。

### SUP-08 配置系统：强校验 + 原子写 + 不写注册表

- **原版证据 / 缺陷**：E12、E13。`SettingsBase` 读 `~/.digital.cfg`（XStream XML），解析异常只 `printStackTrace()` 后静默用默认值——用户配置损坏毫无提示；任何属性变化都同步 `new FileOutputStream(filename)` 覆盖写、失败也只打栈；最近文件/更新检查时间写 Windows 注册表 `Preferences`。
- **超越方案**：纯文本配置（`config.toml`，schema 版本号），Windows 位置 `%APPDATA%\Digital-RS\`（路径抽象保留跨平台边界）；逐键类型/范围校验 + 未知键原样保留（向前兼容）；解析失败时不静默：损坏文件改名保留为 `config.corrupt-<时间戳>.toml`，用默认值启动，并在设置页顶部显示可关闭的横幅说明哪一行出错；写入去抖 300 ms + 临时文件原子替换 + 写入失败 Toast 提示；最近文件、窗口位置、会话、主题全部进同一配置/会话文件，**macOS/Windows 均不写注册表**；"导入 Java 设置"仅为用户点击的显式工具（Q3 默认不自动读 `.digital.cfg`）。
- **验收目标**：20 种损坏配置（截断、非法 UTF-8、错误类型、超大值、未知键、只读文件）逐一启动：0 崩溃、0 静默丢失、设置页可见错误说明；1000 次强杀下的配置写入 0 次损坏；主题/窗口尺寸/最近文件/缩放重启后 100% 恢复；Process Monitor 验证启动到退出对注册表 0 写入（仅限应用自身键位）。
- **兼容风险**：低（工程层非偏差，见 parity-matrix §3 非偏差第 2 条；Q3 仍待确认）。不读取旧 `.digital.cfg` 意味着老用户首次启动为默认设置——由"导入 Java 设置"工具兜底。
- **里程碑 / 工作流**：M1 基础（E）；M2 校验/导入工具（E + C）。

### SUP-09 剪贴板：多格式互操作 + 安全粘贴

- **原版证据 / 缺陷**：E10。`CircuitTransferable` 只提供 `DataFlavor.stringFlavor`，内容为 XStream XML；粘贴时把剪贴板里任意字符串直接交给 `xStream.fromXML`——与外部应用只能交换一大段 XML 文本，且恶意/损坏 XML 会在反序列化层报错甚至消耗大量内存。
- **超越方案**：一次复制同时写入多种格式：内部无损格式（`application/x-digital-rs-circuit+json`，保留未知属性与顺序）+ **与原版兼容的 XStream XML 文本**（原版 Digital 仍可粘贴）+ SVG（矢量）与 PNG（位图，给文档/聊天工具）；粘贴按优先级选择，外部文本进入严格的解析前端（等价于原版 `XStreamValid` 的白名单：仅允许 `de.neemann.*` 已知类型、禁用任意类/外部实体/超大深度与节点数），失败给"剪贴板内容不是 Digital 电路"提示而非异常弹窗；粘贴成一个撤销步骤，大粘贴显示进度并可取消。
- **验收目标**：Rust↔Rust、Rust→原版 Digital、原版 Digital→Rust 三向往返后电路语义相等且测试结果一致（对拍脚本覆盖 10 个示例电路）；20 例恶意/畸形输入（XXE、深层嵌套、超长字符串、随机二进制、任意 Java 类名）0 panic、0 外部读取、0 超时；从浏览器复制的普通代码/从截图工具复制的 PNG 不会误触发电路导入。
- **兼容风险**：低（文本 XML 格式保持原样；其余为增补格式）。安全解析器的白名单须在 M1 对齐 `XStreamValid` 的允许类型清单。
- **里程碑 / 工作流**：M1 内部格式 + 文本 XML（C + B）；M2 SVG/PNG 与安全加固（B + C）。

### SUP-10 WASM 插件：能力沙箱 + 热重载

- **原版证据 / 缺陷**：E15。`JarComponentManager.loadJar` 读 Manifest `Main-Class`，用默认父加载器的 `URLClassLoader` 加载并 `newInstance()`，插件拥有完整 JVM 权限；没有卸载、重载、资源限额或故障隔离，加载即常驻进程。`DEVIATION-01` 已用 WASM 插件 ABI 取代 Java jar（`digital-plugin-host`，M3）。
- **超越方案**：在 DEVIATION-01 的 ABI 之上补齐可验证的沙箱契约：基于 wasmtime 组件模型/WASI 预览 1 子集；fuel 与 epoch 双超时（默认单次求值 100 ms，可配），内存上限，文件/网络/时钟能力默认全部拒绝、由 `plugin.toml` 声明能力并在插件管理器里由用户逐项授权；插件陷阱/超时只让对应元件实例返回错误值并写入诊断日志，不波及 UI 线程；支持安装、启用/禁用、卸载、升级、热重载（无需重启）；管理器显示插件 SHA-256、ABI 版本、权限、日志与示例插件（自定义门、带 HDL 模板的元件）。
- **验收目标**：死循环插件在 ≤100 ms 被中止、界面交互帧率保持 ≥30 fps、状态栏出现可读错误；声明 64 MB 上限后申请更多内存返回限额错误而非崩溃；卸载后进程内存回落至 ±5 MB 以内；连续 10 次热重载无内存/句柄泄漏；无文件/网络授权的插件在 20 例逃逸测试中 0 次越权。
- **兼容风险**：中——Java jar 不兼容已是已批准的 DEVIATION-01；超时/内存限额会改变"恶意或死循环插件"的表现，属预期的安全增强而非新偏差。M1 只冻结 ABI 草案，实现与实测在 M3。
- **里程碑 / 工作流**：M1 ABI 草案（E）；M3 宿主、沙箱与插件管理器（E + B）。

### SUP-11 诊断：多错报告 + 精确 span + 结构化输出

- **原版证据 / 缺陷**：E16。`Parser.newParserException` 只生成 `message + " (file:line)"` 的 `ParserException` 并立即抛出——单错即停、没有列号/区间、没有错误恢复；`HGSEvalException` 只追加 `"; line N"`；编辑器无波浪线/错误面板，测试向量语法错误定位同样只有行号。
- **超越方案**：为 HGS/HDL 导出脚本、测试向量语言与 `.dig` 加载器实现带字节区间（行、列、长度）的诊断类型 `Diagnostic { severity, code, message, span, notes, fixes }`：递归下降解析器在同步点恢复并一次报告多处错误；GUI 在代码编辑器/测试编辑器中画波浪线、悬停说明、错误列表（F8 下一个/Shift+F8 上一个，点击跳到精确列），可提供安全快速修复（拼写建议、补全关键字）；CLI 默认输出**保持原版文本格式**（`cli.md` 黄金快照），新增 `--diagnostics=json` 输出 LSP 风格结构（数组/行列 0 基或 1 基在文档中固定并测试）。
- **验收目标**：在 HGS 脚本、测试向量、VHDL/Verilog 模板中注入 10 处语法错误，一次解析报出 ≥8 处且每处行列正确（原版报 1 处）；错误恢复后仍能完成语义检查（不因第一处错误丢失后续未定义标识符等提示）；`--diagnostics=json` 通过 JSON Schema 校验；原版错误消息与行号在黄金测试中 100% 一致；10 万行 HDL 解析 ≤200 ms。
- **兼容风险**：低（默认错误文本与退出码不变；多错报告与 JSON 为新模式）。`ParserException` 的公开文本只增不改。
- **里程碑 / 工作流**：M2 测试向量/电路加载（A/C + D）；M3 HGS 与 HDL（E）。

### SUP-12 离线帮助中心：全量索引 + 上下文帮助 + 搜索

- **原版证据 / 缺陷**：E17。`ElementHelpDialog` 每次打开都调用 `writeFullHTMLDocumentation` / `exportHTMLDocumentation` 现场生成整份 HTML 文档再塞进 `JEditorPane("text/html")`，没有搜索/筛选，也只覆盖元件帮助；其他对话框/错误信息没有上下文帮助。
- **超越方案**：构建期把 241 个元件帮助、对话框/快捷键/CLI/测试向量语言说明生成为结构化内容 + 全文搜索索引（中文分词/别名/英文名/引脚名），随二进制嵌入；帮助面板按需渲染、毫秒级打开；`F1` 打开上下文帮助（优先：焦点所在元件 > 对话框 > 当前视图）；帮助面板内 `Ctrl+F` 搜索 + 命令面板"帮助：搜索所有内容"；错误代码/CLI 错误消息可直接跳转到对应帮助条目；原版 HTML 导出保留（菜单与 CLI，输出兼容原版布局）。
- **验收目标**：帮助面板任一条目打开到可交互 ≤50 ms（原版每次现场生成 HTML）；241 个元件全文搜索首结果 ≤20 ms；en/zh 帮助条目 0 空、0 缺键（与 SUP-13 同一门禁）；帮助面板所有操作可纯键盘完成；原有 HTML 导出文件可被原版/浏览器正常打开。
- **兼容风险**：低（呈现层增补；原版帮助内容与 HTML 导出保留）。帮助文本为独立重写内容时，元件帮助须与 `components.csv` 的验收要点逐项核对。
- **里程碑 / 工作流**：M1 搜索索引基础（B）；M3 全量帮助内容与导出（E）。

### SUP-13 国际化：键完整性门禁 + 运行时切换 + 术语表

- **原版证据 / 缺陷**：E18。`lang_en.xml` 1634 键、`lang_zh.xml` 仅 1615 键，缺 19 个（帮助、FSM 合成、表达式错误、CLI 帮助等），中文界面在这些位置回退英文；语言加载为启动期静态，切换需重启；无占位符校验（多余/缺失 `{}` 运行期才暴露）。
- **超越方案**：键集合门禁 `check_i18n`（en 为基准，zh 必须 100% 覆盖，其余 5 语言报告差集；占位符/重数按 `lang` 类型校验）；补齐 zh 的 19 个缺键（§5 D-01）并统一术语表（元件/信号/网络/引脚/隧道/测试向量/状态机等中英对照）；语言切换无需重启（界面、菜单、CLI 提示模板即时刷新，`Theme` 同级 `Global` 状态）；`digital-rs --lang`/`DIGITAL_LANG` 覆盖系统语言；保留 7 语言资源与 `Lang` 的编码/转义约定（`\\n` 等），并加入占位符审计测试防止回归。
- **验收目标**：`check_i18n` 通过：en 1634 = zh 1634（或 ≥），7 语言占位符差异 = 0；运行时切换语言后连续检查 5 个屏幕无残留旧语言；中文界面 0 处英文回退（专有名词/型号除外）；CLI 在 `-Duser.language=en` 或 `--lang en` 下输出与原版黄金快照一致。
- **兼容风险**：中低——那 19 个 zh 缺键由"英文回退"变为"中文显示"（§5 D-01）；其余为增补。语言包结构可沿用原版 XML 键名以最大程度复用译文（注意 GPL 文本复用与 NOTICE 声明）。
- **里程碑 / 工作流**：M1 zh/en 框架与门禁（E + B）；M3 其余 5 语言与全量帮助（E）。

### SUP-14 测试运行器：并行、超时与结构化报告

- **原版证据 / 缺陷**：E19、E24。`CommandLineTester` 对单个文件的 `testCases` 串行循环；`FolderTestRunner` 把整个目录测试塞进**一个** `Thread` 里逐文件串行执行，无并行、无超时、无结构化报告；本机 4 并发基线 `examples` 79.6 s（文件耗时累计 315.0 s）、`dig/test` 110.1 s（累计 437.2 s），其余时间主要是 JVM 启动与冷类加载。
- **超越方案**：`digital-cli test` 与 GUI `F11` 共用 `digital-core::testing` 执行器；文件间并行（`--jobs N`，默认 = 可用核数，`1` 可强制串行），单文件内多个独立用例可按配置并行；**默认 stdout 文本、顺序与退出码逐字节保持原版**（结果按输入顺序汇总输出，并行只改变墙钟时间）；新增 `--timeout <秒>`（默认不启用；启用后超时用例按失败报告并继续其余用例）、`--report=json` / `--report=junit`、`--fail-fast`（可选）；单个用例 panic/异常被捕获为该用例失败而不终止整个运行；GUI 测试视图显示进度/用时/取消按钮。
- **验收目标**：`examples` 全量（98 文件 / 414 用例）≤10 s 墙钟（4–8 线程；原 79.6 s）；`dig/test`（176 过 + 4 预期失败）≤15 s（原 110.1 s）；默认 stdout 与 oracle 归一化后 100% 一致（含退出码与 4 个 `*Error` 行为）；注入死循环用例在 `--timeout 2` 下 2 s 内中止并判失败，其余用例不受影响；并行与串行结果集合、退出码一致（差分测试）。
- **兼容风险**：低（默认输出不变；并行只影响速度；超时与报告为增补）。测试向量里若有写文件副作用需在 `test-corpus.md` 标注（当前语料均为纯电路仿真）。
- **里程碑 / 工作流**：M1 末 CLI `test`（A + E）；M2 GUI 测试视图（D + B）。

### SUP-15 实时时钟与调度：单调时钟 + 低开销高频

- **原版证据 / 缺陷**：E20。`RealTimeClock` 在 ≤500 kHz 时用 `ScheduledExecutorService.scheduleAtFixedRate` 翻转时钟；更高频率起专门线程忙等并反复 `model.modify(...)`（每次抢模型锁）；频率显示基于 `System.currentTimeMillis()`（墙钟跳变会污染读数）。
- **超越方案**：内核统一虚拟时钟 + 单调时钟（Windows QPC / `Instant`）截止时间最小堆调度；多个时钟共享一个驱动线程，按截止时间批量推进（同截止点的翻转合并为一次模型修改）；高频时钟采用"周期唤醒 + 相位补偿 + 批量 ticks"而非忙等空转，挂起/休眠恢复后重置相位、不补步；频率/抖动显示用单调时钟滑动窗口；`stats`/状态栏给实测频率与抖动。
- **验收目标**：1 kHz 设置下 10 s 实测频率误差 ≤0.1%，1 MHz 下 ≤1%；1 MHz 高频模式驱动线程 CPU 占用 ≤5%（原版忙等线程约整核 100%）；休眠/恢复后不出现突发补步或假振荡；时钟元件产生的波形边沿顺序与原版对拍一致（功能等价）。
- **兼容风险**：低（调度与读数内部重实现；`RealTimeClock` 的外部行为——频率、启停、频率显示——对拍保持）。极端高频（>10 MHz）的实际翻转上限在文档中写明。
- **里程碑 / 工作流**：M2 时钟元件与调度（A）；M4 实测（A + E）。

### SUP-16 工作区：标签页、会话恢复、命令面板、查找替换与手动更新检查

- **原版证据 / 缺陷**：E14、E21。`Main extends JFrame`，每个电路 `new MainBuilder()…build().setVisible(true)` 开一个新窗口（无标签页、无会话恢复）；`Ctrl+F` 只是一个"查找标签/网络名/引脚号"的输入框对话框，无替换、无结果列表；启动即调用 `CheckForNewRelease.showReleaseDialog(main)`，距上次 ≥24 h 后自动联网请求并在发现新版本时弹窗（用户未主动要求）。
- **超越方案**：单主窗口标签工作区：标签可拖动重排、拖出成独立窗口或"在新窗口打开"（保留原版多窗口用法，窗口位置按文档记忆）；启动恢复上次会话（已开标签、每文档当前视图/缩放/滚动、选中项、波形光标与测试面板状态、未保存文档的恢复标记）；`Ctrl+K` 命令面板覆盖所有菜单动作并显示快捷键；`Ctrl+F` 打开查找条（结果列表 + 高亮 + 上/下一个），`Ctrl+H` 替换（新增），`Ctrl+Shift+F` 跨打开文档查找；标签有未保存星号与关闭确认；更新检查改为**默认不联网**：启动零网络请求，菜单"帮助 → 检查更新…"与关于页手动触发（仍指向本仓库发布源，满足 GUI-09），首次手动检查后可记住"启动时检查"的选择。
- **验收目标**：同时打开 10 个电路（含 Conway）标签切换 ≤30 ms；重启后 100% 恢复会话与未保存恢复标记；命令面板可触达 ≥95% 菜单动作、打开 ≤50 ms、输入过滤 ≤16 ms/键；在 10 万对象的电路/库中查找 ≤100 ms；冷启动到退出 0 次对外网络连接（资源监视器/Wireshark 验证）；手动检查更新在断网时给可读错误不卡 UI。
- **兼容风险**：中——标签页替代多窗口是设计 brief 已确认的呈现层变化；**去掉启动自动联网检查是用户可见的行为变化**（§5 D-02 需确认）；保留原版全部查找入口与手势。
- **里程碑 / 工作流**：M1 标签/命令面板/查找（B）；M2 替换/跨文档查找/会话恢复/更新检查（B + E）。

### SUP-17 无障碍与输入法：全键盘可达、冗余编码、IME 正确

- **原版证据 / 缺陷**：E22。所有平台强制 `MetalLookAndFeel`（源码注释提到 macOS 问题）；`gui/**` 中 `AccessibleContext`/`getAccessibleContext`/`setAccessibleName` 引用 0 处，`setMnemonic` 引用 0 处；信息大量仅靠颜色区分（信号 0/1/X/Z、选中、错误、高亮），无屏幕阅读器语义、无高对比选项。
- **超越方案**：所有菜单/工具栏/对话框/画布操作均可纯键盘完成，逻辑焦点顺序 + 1px 高对比焦点环 + 焦点不丢失；四主题继续受 `gen_tokens.py` 对比度门禁约束（正文/次要文字/强调色文字 ≥4.5:1，控件边界 ≥3:1），并补色觉缺陷模拟检查；高阻/未知/错误/选中除颜色外有形状、纹理或文字徽标冗余编码；所有文本输入走统一 `TextInput` 组件（微软拼音组合期间不触发单键快捷键、候选窗贴近光标、提交/取消不丢字）——这是 M4 真机验收项；GPUI 0.3 在 Windows 上的 UIA 树能力在 M1 做技术验证：若框架可暴露则填好控件名/角色/状态并接 Narrator 冒烟，若不能则在文档中登记差距并用应用内可读焦点/帮助兜底，不阻塞主线；遵循系统"减少动效"；100–200% DPI 缩放与窄窗口（≥1120×720）无重叠截断。
- **验收目标**：M4 真机：仅用键盘完成"新建电路 → 放置/连线 → 保存 → 运行测试"全流程；微软拼音输入中文标签、测试名、搜索词 0 断字/0 误触发快捷键；200% DPI 全屏截图无文字截断/重叠；四主题各过对比度校验 + 色觉模拟检查 0 信息丢失；Narrator 对主要区域与状态栏的朗读覆盖情况如实记入验收报告。
- **兼容风险**：低（呈现/交互增强，不改变文件/CLI/测试语义）。UIA 深度取决于 GPUI 0.3/Windows 平台能力，属如实记录项而非承诺全部控件可被朗读。
- **里程碑 / 工作流**：M1 基础组件与焦点规范（B）；M4 真机 IME/键盘/DPI 验收（B + E）。

### SUP-18 宽位宽信号（>64 位，opt-in）与大电路编辑

- **原版证据 / 缺陷**：E25。`ObservableValue` 以 `long value`/`long highZ` 表示，`Bits.signExtend` 在 `bits >= 64` 直接返回，`Splitter` 位宽 >64 抛 `err_spitterToManyBits`，`Mul` 输出 >64 位报错——64 位是贯穿全内核的硬上限；同时 `Conway.dig` 这类 6,010 元件 / 14,554 导线 / 3 MB 文件在编辑期每次修改都可能触发整图重建（E05/E06）。
- **超越方案**：值模型 `Value` 对 ≤64 位保持内联 `u64` 快速路径（不改变默认性能与语义），>64 位时按需扩展为 `SmallVec<[u64; 2]>`/`Box<[u64]>` 大整数列；`Digits`/`Bits` 运算、Splitter、多路器、寄存器/计数器/存储器、显示格式与波形列全部泛化到位宽；**默认关闭且保持原版 64 位上限与错误文本逐项一致**，仅在 `--wide-signals`（CLI）或电路设置"启用宽位宽信号（不兼容原版）"（GUI）下启用；启用后保存的 `.dig` 在标题栏/保存提示/文档中明确标注"含 >64 位信号，原版 Digital 无法仿真"；大电路方面解析/索引/布局增量构建，编辑操作不重建全图。
- **验收目标**：opt-in 下 128 位加法器（进位链）、256 位移位寄存器、128 位计数器/比较器的仿真与测试向量全部正确（含显示格式、符号扩展、截断）；关闭时 64 位上限的报错消息与原版逐项一致（黄金对比）；默认路径性能/内存不因大整数支持退化（基准波动 ≤2%）；Conway 级电路的编辑操作（移动/改属性/删线）≤16 ms；启用宽位宽保存的文件在原版打开时的失败行为在文档写明。
- **兼容风险**：高——属新增语义而非对等能力，必须用户确认后才实施（§5 D-04）；只在 opt-in 下生效，不进入 146 ID 对等验收，也不影响 `.dig` 反向兼容（默认关闭时写出的文件与原版语义一致）。
- **里程碑 / 工作流**：M3 评估原型 / M4 实现与验收（A + C），默认关闭，不影响主线排期。

## 4. 验收与测量方法

1. **同一台基准机**：i5-10300H（4 核 8 线程）/ 15.9 GB RAM / NVIDIA RTX 2060 Laptop；**图形与 60 fps 指标必须在物理显示输出上测**（当前系统枚举到两个虚拟显示适配器，不得作为依据）。CLI 指标用 Python `subprocess` 墙钟 + `std::time::Instant` 内部计时双记录，每项 ≥5 次取中位数并报告 p95。
2. **三层证据**（M4 统一采集，结果写入 `docs/design/` 下的实测结果文件并回填本文件 §3 与 `PROJECT.md` §9）：
   - **差分对拍**：Rust vs v0.31 oracle——`examples` 98 文件/414 用例、`dig/test` 176 过 + 4 预期失败、CLI stdout/退出码归一化快照；证明"内部重实现"语义不变。
   - **性能/资源基准**：同一输入下的墙钟、帧时间序列（≥600 帧）、分配计数（计数分配器或 DHAT）、内存峰值（RSS/工作集）、CPU 占用；原版数字取自 §2.1 或 M4 同机重测。
   - **故障注入与真机验收**：保存/配置写入各阶段的强杀与错误注入（脚本化 1,000 次）；IME、原生对话框、剪贴板三向往返、纯键盘流程、200% DPI 截图、Narrator 冒烟——清单化逐项打勾。
3. **门槛规则**：146 个 parity ID 的验收是本项目的硬门槛；SUP 目标为 M4 出口的附加项（不替代任何 ID）。若某项 SUP 在 M4 未达标，必须在 `PROJECT.md` §9 记录实测值、差距原因与后续计划，不得静默删项或改数字。
4. **回归保护**：任何 SUP 实现进入主线前，对应的差分/黄金测试先入库（如 SUP-01 的内核逐值快照、SUP-06 的帧时间基准、SUP-07 的原子保存故障注入、SUP-14 的默认输出快照）。

## 5. 需要用户确认的行为改变（偏差候选）

> 下列各项会带来用户可见的行为差异或扩展语义，按 [`parity-matrix.md`](../parity/parity-matrix.md) §3 的规则需你确认；未确认前 M1 可按"建议"列实现可选开关/基础设施，但默认值保持原版行为。其余 SUP（纯内部重实现或纯增补且默认关闭）无需确认。

| 编号 | 事项 | 原版行为 | 建议行为 | 影响与退路 |
|---|---|---|---|---|
| D-01 | zh 缺 19 键补齐（SUP-13） | 中文界面在这 19 处回退英文（`lang_zh.xml` 1615 键） | 补全中文译文，`check_i18n` 强制 en = zh | 仅影响那 19 条帮助/错误/CLI 文本的 zh 显示；若拒绝：默认保留英文回退，中文译文仅作可选语言包 |
| D-02 | 启动不自动联网检查更新（SUP-16 / GUI-09） | 启动后距上次 ≥24 h 自动开线程请求更新源，有新版本即弹窗 | 启动 0 网络；菜单/关于页手动"检查更新…"，可选记住"启动时检查" | 隐私与离线友好；若拒绝：设置中提供"启动时检查更新"默认开（不建议） |
| D-03 | 自动保存/崩溃恢复默认开启（SUP-07） | 无自动保存，崩溃即丢失未保存修改 | 默认开启：恢复数据写 `%LOCALAPPDATA%\Digital-RS\recovery\`，不写用户文档目录；轮转 `.bak` 默认关 | 纯增补但用户可见（新目录/恢复提示）；若拒绝：设置中默认关，仅保留手动保存的原子写 |
| D-04 | 宽位宽信号（>64 位）opt-in（SUP-18） | 位宽 >64 直接报错（`Splitter`/`Mul` 等） | 默认仍报错；新增 `--wide-signals`/电路设置启用 128/256 位，文件标注不兼容原版 | 属新增语义、投入较大；若拒绝：保留 64 位上限，SUP-18 改为"仅大电路编辑性能" |

> 注：确定性噪声（SUP-02）不在上表——默认仍每次随机洗牌以保持原版分布，仅**额外记录种子**并提供可选重放/固定种子（`--noise-seed`），属纯增补。若未来要把固定种子设为默认，则需另行确认。

**无需逐项确认（默认即做）**：SUP-01/03/04/06/15 的内部重实现（以对拍为证）、SUP-02 的可选 `--noise-seed` 与诊断报告、SUP-05 的双光标/事件表/主题化图表、SUP-08 的配置校验与去注册表、SUP-09 的多格式与安全粘贴、SUP-10 的沙箱与热重载（在已批准的 DEVIATION-01 范围内）、SUP-11 的多错与 `--diagnostics=json`、SUP-12 的帮助搜索、SUP-14 的并行/超时/报告、SUP-16 的标签页/命令面板/查找替换、SUP-17 的键盘/IME/冗余编码。

## 6. 与里程碑 / 工作流的映射

| 里程碑 | SUP 交付切片 | 主要工作流 |
|---|---|---|
| **M1**（wk3–6） | SUP-01 内核骨架与调度、SUP-03 主编辑器命令栈、SUP-06 基础画布（裁剪/缓存起步）、SUP-07 保存基础（原子写）、SUP-08 配置骨架、SUP-09 内部+文本剪贴板、SUP-10 ABI 草案、SUP-12 搜索基础、SUP-13 zh/en 框架与 `check_i18n`、SUP-14 CLI `test`、SUP-16 标签/命令面板/查找、SUP-17 基础组件与焦点；UIA 能力技术验证 | A / B / C / E |
| **M2**（wk7–12） | SUP-02 确定性噪声与振荡诊断、SUP-03 FSM 撤销、SUP-04 列存记录器、SUP-05 光标/事件表/主题化图表、SUP-07 自动保存与恢复面板、SUP-08 校验/导入工具、SUP-11 测试向量/加载器多错诊断、SUP-14 GUI 测试视图、SUP-15 单调时钟调度、SUP-16 替换/跨文档查找/会话恢复/手动更新检查 | A / B / C / D / E |
| **M3**（wk13–18） | SUP-10 插件宿主/沙箱/管理器、SUP-11 HGS 与 HDL 诊断、SUP-12 全量帮助内容与 HTML 导出、SUP-13 其余 5 语言；SUP-18 原型评估（若 D-04 批准） | E / B / A |
| **M4**（wk19–24） | 全部 SUP 目标同机实测与回填；SUP-06 真机 60 fps、SUP-14 全量计时、SUP-17 IME/键盘/DPI 真机验收、SUP-18 实现与验收（若 D-04 批准）；差分对拍全量通过 | A–E + QA |

> 本清单是活文档：实施中发现新的原版缺陷或更好的方案，按 `SUP-19…` 追加并保留旧编号；验收结果只在 §3 各条与 §4 记录中回填，不改写 §2 的历史证据。

## 7. 实测记录（2026-12-25）

> 基准机：Intel Core i5-10300H（4 核 8 线程）/ 15.9 GB RAM / Windows 11 22631 / Python 3.12.6；release 可执行文件 `E:/digital-rs-target/release/digital-rs.exe`（32.6 MB，2026-12-25T05:48:15Z 构建）。CLI 墙钟用 `scripts/bench.py`（`subprocess` 墙钟；单命令 warmup 1 + 5 次取中位数与 p95；语料 4 worker 并行 + 串行对照），内存为 Windows `GetProcessMemoryInfo` 峰值工作集。**本节只记录实测值，不改 §3 目标值；未测项在 §7.6 注明原因。**

### 7.1 SUP-01…18 实测总表

| 编号 | 验收指标（§3 目标） | 本次实测（2026-12-25） | 结论 / 说明 |
|---|---|---|---|
| SUP-01 | FullAdder test ≤150 ms；examples ≤25 s；Conway stats ≤500 ms；release 内核吞吐 ≥10 M 节点更新/秒 | FullAdder **71.0 ms**（p95 93.1）；examples **27.67 s**（jobs=4，98/98 通过）；Conway stats 修复前 405 ms 时因 `RS_FF` 未实现失败，第四轮补齐 `RS_FF` 后 release 中位数 **450.0 ms**（p95 561.8 ms，exit 0，与 Java 输出精确一致；`stats` 188/189 精确）；Adder8bit 吞吐 **14.78 M** 节点更新/秒（release，60 可计数元件，20 万步 812 ms） | FullAdder 达标；吞吐达标（按 `steps × stats_entries` 口径）；examples 未达 25 s（`processor/VGA/sync.dig` 单文件 22.26 s / 峰值 1.07 GB）；Conway stats 已由第四轮 `4fbbc63` 补齐 `RS_FF` 后通过 |
| SUP-02 | 同 seed 10 次逐字节一致；3 个构造环 100% 定位；默认行为不变 | `cargo test -p digital-core --test noise_oscillation` 6/6 通过（`seeded_noise_is_reproducible`、`inverter_ring_report_has_period_and_cycle`、`two_node_odd_ring_report_has_period_four`、`branch_that_joins_late_is_reported_as_growing`、`monotonic_counter_is_reported`、`splitmix64_matches_reference_sequence`）；CLI 尚无 `--noise-seed` 参数（源码检索 0 处） | 核心 API 与 3 类环诊断通过；CLI 开关未接线，默认路径未做 10 次逐字节 CLI 对拍 |
| SUP-03 | 1 万条历史后单次撤销 ≤16 ms；FSM 支持 Ctrl+Z/Ctrl+Y | `cargo test -p digital-rs --test sup_bench` 6/6 通过（debug）：10,000 次编辑（32 元件文档）后保留 200 条历史（`MAX_UNDO_DEPTH`），undo 中位 **0.35 ms** / p95 **0.43 ms** / max **0.88 ms**，redo 中位 **0.35 ms** / p95 **0.41 ms** / max **0.64 ms**；2,000 元件大文档 undo p95 **38.1 ms**（debug，超 16 ms；release 因 `release/digital-rs.exe` 被占用未复测） | 10k 历史单次撤销/重做达标（≤16 ms）；FSM 撤销缺口：`fsm_view.rs` 无撤销栈，`app.rs` 的 Ctrl+Z/Ctrl+Y 只调用 `doc.undo()/redo()`；大文档 debug 未达 16 ms |
| SUP-04 | 100 万样本采样开销 <5%；重绘 0 次整表克隆；1000 万样本 <16 ms/帧 | `cargo test -p digital-core --test sup_samples` 3/3 通过（debug + release）：10M×4 列全保留 debug 记录 **651 ms**（65 ns/样本）/ release **774 ms**（77 ns/样本；另次 552 ms），snapshot p95 **0.11/0.20 ms**，1920 样本帧读 p95 **0.57/0.85 ms**；10M 滚动 1M 窗口 debug **504 ms**（50 ns/样本）/ release **526 ms**（53 ns/样本），snapshot p95 **0.017/0.018 ms**，帧读 p95 **0.47/0.35 ms**；1M×4 snapshot **0.03 ms** vs 全量拷贝 **15.8 ms**（502×），100 次重绘 snapshot p95 **0.009 ms**；64 节点链 20k 步 3 列 `record_model` 开销 debug **0.17%** / release **0.15%** | 达标：采样开销 <5%、重绘 0 整表克隆（零拷贝/版本化）、10M 样本帧读 p95 <16 ms；端到端 with-recorder 计时受共享机器噪声影响仅作参考 |
| SUP-05 | Δt/ΔV 正确；四主题对比度 ≥4.5:1；导出图与屏幕一致 | `python scripts/gen_tokens.py --check` 通过（四主题对比度门禁）；`cargo test -p digital-scene` 48/48 通过（波形/光标/事件表） | 对比度与波形逻辑通过；导出 PNG 与屏幕像素一致未测（需 GUI 截图对比） |
| SUP-06 | Conway 1080p 平移缩放 ≥60 fps；5000/5000 实时高亮 ≥60 fps；冷开 ≤500 ms | 无头部分（S29，release 空载）：5000 元件+5000 导线场景构建 **6.4 ms**、可见裁剪 **0.025 ms**（可见 145/5000=2.9%）、裁剪后 draw list **0.23 ms**（1,695 命令）、fit-all **3.43 ms**（15,556 命令）、1000 次命中 **124 ms**（124 µs/次）；Conway 无头打开修复前 release 727.3 ms（`Simulation::new` 581.8 ms，其中 `compute_pin_names` 重复加载 1,200 个 `cellLUT.dig` 占 ~360–784 ms），主代理加缓存后 debug 复测 **399.8 ms**（`Simulation::new` 开销 3.4 ms），release 待重建复测；FullAdder 6.9 ms | 无头打开路径已定位并修复瓶颈（预计 release ~300–320 ms，满足 ≤500 ms）；60 fps 真机帧时间与首窗 260 ms 仍需物理显示输出验收 |
| SUP-07 | 故障注入 1000 次 0 损坏；3 MB 保存 ≤50 ms；崩溃恢复 100% | `cargo test -p digital-rs --test atomic_save` 12/12 通过；`python scripts/sup_kill_test.py --iterations 200`（doc 模式 200 次强杀）**0 损坏**（old=123 / new=77，临时文件残留 51 个为崩溃预期，每次清理）；`sup_bench` 6/6 通过；Conway 3.01 MB 保存 **81.0 ms**（debug，`to_xml` 51.4 ms） | 200 次强杀 0 损坏；1000 次可用 `--iterations 1000` 复跑；3 MB 保存 debug 未达 50 ms（release 未测）；恢复面板未测 |
| SUP-08 | 20 种损坏样本 0 崩溃且有提示；1000 次强杀写不损坏；0 注册表写入 | `python scripts/sup_kill_test.py --iterations 200`（config 模式 200 次强杀）**0 损坏**（old=105 / new=95，临时文件残留 128 个为崩溃预期）；`sup_bench::corrupt_config_samples_do_not_panic_and_report` **24 样本**：22 解析损坏备份恢复 + 2 非法 UTF-8 读错误有提示，0 panic；`cargo test -p digital-ui config::tests` 10/10 通过 | 20+ 损坏样本 0 崩溃且有提示；200 次强杀 0 损坏；1000 次可复跑；Process Monitor 注册表 0 写入未测 |
| SUP-09 | 三向复制粘贴往返一致；20 例恶意/随机文本 0 panic | `sup_bench::clipboard_roundtrip_three_way` 通过（copy_selection → XML → from_xml → paste 往返一致，含 FullAdder 语料若存在）；`malicious_and_random_xml_never_panics` **123 例**（23 命名 + 100 随机）0 panic；`SchematicDocument::open` 非法 UTF-8 返回 Err | XML 往返一致与 0 panic 达标；缺口：`ClipboardFragment` 无 `from_xml`/`to_xml`（测试用 `SchematicDocument::from_xml`+`copy_selection` 等价路径）；原版 Digital 真机剪贴板三向与多格式（JSON/SVG/PNG）未测 |
| SUP-10 | 死循环插件 ≤100 ms 中止且 UI 不卡；卸载内存回落；10 次热重载无泄漏 | `cargo test -p digital-plugin-host` 25/25 通过（含 `call_loop_is_aborted_by_epoch_deadline`、`registry_hot_reload_swaps_module_atomically`、能力授权/撤销） | 沙箱中止与热重载逻辑通过；UI 帧率与卸载内存回落未测（需 GUI/进程内存采样） |
| SUP-11 | 10 处语法错误一次报 ≥8 处；JSON 过 schema；默认文本黄金 100% | `cargo test -p digital-hgs` **65/65** 通过（新增 `sup11_diagnostics` 7 项：程序 10 错报 **10** 处、模板 10 错报 **10** 处、1-based 行列 span、JSON schema 校验、默认单错文本 7 例 + 模板 1 例 100% 一致、词法错误恢复）；`cargo test -p digital-cli` **43/43** 通过（新增 `--diagnostics=json` 开关与 6 项单测，错误输出 JSON 数组并提取 HGS `(line N)`，默认输出不变） | HGS 多错 ≥8、JSON schema、默认文本黄金达标；CLI 未依赖 digital-hgs，无法直接跑多错诊断（仅格式化单错/测试错误）；GUI 波浪线/错误面板与 10 万行 HDL ≤200 ms 未测 |
| SUP-12 | 打开 ≤50 ms；241 元件搜索首结果 ≤20 ms；0 空条目 | `cargo test -p digital-ui help::tests` 15/15 通过（含 `open_and_search_performance_sanity`：打开 <50 ms、搜索 <20 ms、241 元件；`component_entries_are_complete`、`all_entries_are_bilingual_and_unique`） | 达标（单测内计时） |
| SUP-13 | 7 语言占位符 0 缺失；切换后 5 屏无残留；zh 无英文回退 | `python scripts/check_lang.py`：ok（1634 键、7 语言、zh 100%、0 占位符差异）；`python scripts/check_i18n.py`：**失败**（`crates/app/src/test_editor_view.rs: unknown i18n key test_editor.unnamed`） | 语言包门禁通过；新 UI 键门禁因另一子代理新增键未登记而失败（非本任务文件）；运行时切换 5 屏未测（GUI） |
| SUP-14 | examples ≤10 s；dig/test ≤15 s；默认 stdout 与 oracle 100% 一致；超时 2 s 中止 | examples **27.67 s**（jobs=4；串行 37.53 s；`sync.dig` 22.26 s）；dig/test **9.84 s**（jobs=4；串行 14.16 s；176 过 + 4 预期失败，退出码 0 差异）；`cargo test -p digital-cli --test sup14_timeout` 1/1 通过（0.2 s 超时用例 0.21 s 内中止并继续） | dig/test 达标；examples 未达 10 s（`sync.dig` 单文件 22.26 s / 1.07 GB 峰值，去掉它按 sum/4 估算约 9.3 s）；stdout/退出码与基线 0 差异；超时达标 |
| SUP-15 | 1 kHz 误差 ≤0.1%；1 MHz ≤1%；高频线程 CPU ≤5%；休眠恢复不假振荡 | 未测（源码检索未找到实时时钟调度实现，仅 `run_real_time` 字段） | 未实现/未测 |
| SUP-16 | 10 标签切换 ≤30 ms；会话 100% 恢复；命令面板 ≥95% 动作/≤50 ms；冷启动 0 网络 | `cargo test -p digital-ui update::` 19/19 通过（含 `startup_check_makes_zero_network_calls_by_default`）；`update::tests::live` 3/3 通过（`--ignored`，GitHub API HTTPS、http→https 重定向、不可解析主机离线错误） | 启动 0 网络与手动更新 HTTPS 实测通过；标签切换/会话恢复/命令面板计时未测（GUI） |
| SUP-17 | 纯键盘全流程；微软拼音 0 误触发；200% DPI 无截断 | 未测 | 需真机 IME/DPI/键盘验收 |
| SUP-18 | opt-in 128 位算术/寄存器测试通过；默认 64 位上限保持 | 未测（源码检索未找到 `wide_signals` 实现） | 未实现（D-04 待用户确认） |

### 7.2 bench.py 实测明细（2026-12-25，空载）

| 命令 / 语料 | 中位数 | p95 | 退出码 | 峰值工作集 | 备注 |
|---|---:|---:|---:|---:|---|
| `CLI`（无参数，打印帮助） | 68.6 ms | 133.3 ms | 100 | 10.0 MB | Java 基线 612 ms |
| `CLI test -circ combinatorial/FullAdder.dig` | 71.0 ms | 93.1 ms | 0 | 10.9 MB | Java 1997 ms；SUP-01 目标 ≤150 ms，达标 |
| `CLI stats -dig combinatorial/FullAdder.dig` | 110.5 ms | 238.1 ms | 0 | 10.7 MB | Java 2002 ms |
| `CLI test -circ processor/ProcessorTest.dig` | 1081.1 ms | 1390.2 ms | 0 | 25.5 MB | Java 1984 ms |
| `CLI test -circ does_not_exist.dig` | 76.2 ms | 116.5 ms | 200 | 10.1 MB | Java 1233 ms |
| `CLI stats -dig sequential/conway/Conway.dig` | 450.0 ms | 561.8 ms | 0 | 76.8 MB | 第四轮补齐 `RS_FF` 后通过（与 Java 输出精确一致）；Java 2358 ms；SUP-01 目标 ≤500 ms（中位数达标） |
| `CLI svg -dig combinatorial/FullAdder.dig` | 52.8 ms | 57.1 ms | 0 | 10.7 MB | 输出 7,429 B |
| `CLI svg -dig sequential/conway/Conway.dig` | 3086.7 ms | 3598.2 ms | 0 | 48.0 MB | 输出 6,010,158 B（5.73 MB）；Java 3056 ms / 5.73 MB |
| examples 98 文件（jobs=4） | wall 27.67 s | — | 0 | 最大 1072.6 MB，中位 11.2 MB | 98 过 0 失败；sum 52.15 s；最慢 `sync.dig` 22.26 s |
| examples 98 文件（串行 jobs=1） | wall 37.53 s | — | 0 | 最大 1072.4 MB | sum 37.50 s；并行加速比 1.36x |
| dig/test 180 文件（jobs=4） | wall 9.84 s | — | 0 | 最大 16.9 MB，中位 11.1 MB | 176 过 + 4 预期失败；sum 38.66 s；最慢 `74181-74182.dig` 1.30 s |
| dig/test 180 文件（串行 jobs=1） | wall 14.16 s | — | 0 | 最大 16.7 MB | sum 14.10 s；并行加速比 1.44x |

- 最慢文件（examples，jobs=4）：`processor/VGA/sync.dig` 22.26 s / 1072.6 MB；`combinatorial/Multiply16Bit.dig` 6.61 s；`combinatorial/DaddaMultiplier.dig` 3.22 s；`combinatorial/Adder8bit.dig` 2.10 s；`processor/ProcessorTest.dig` 1.97 s。
- 最慢文件（dig/test，jobs=4）：`74xx/74181-74182.dig` 1.30 s；`vhdl/D-DefaultBus.dig` 0.75 s；`transp/transtest3.dig` 0.65 s；`transp/transtest.dig` 0.58 s；`vhdl/counterPre.dig` 0.55 s。
- `sync.dig` 的 Testcase 含 `repeat(419999)` 与 `loop(2,525,800)`（约 126 万行、每行含时钟 3 步），测试运行器把行展开到内存导致 1.07 GB 峰值与 22 s；这是 examples 未达 SUP-01/SUP-14 目标的唯一主因。
- 内核吞吐（`crates/digital-analysis/tests/sup01_throughput.rs`，release）：Adder8bit **14.78 M** 节点更新/秒（60 可计数元件，20 万步 812 ms）；`analyzeTest.dig` 3.75 M（5 节点）；`analyzeTestCounter.dig` 3.15 M（1 可计数节点）。小电路受每步调度开销主导，口径为 `steps × stats_entries`。

### 7.3 HDL 对拍与外部工具实测

- 环境：GHDL **6.0.0**（winget `ghdl.ghdl.ucrt64.mcode`，mcode JIT）；Icarus Verilog **12.0**（`E:\tools\iverilog\bin\{iverilog,vvp}.exe`）。
- 新增 `crates/digital-hdl/tests/hdl_parity.rs`（17 项，全部通过）：
  - 15 份 Java golden 精确一致（VHDL/Verilog：comb、splitter3、splitter2、splitter2 输入、skip、names、description 多行注释、clock integrator）；
  - VHDL/Verilog 重命名各 16 例与 Java 一致；
  - v0.31 示例结构断言（FullAdder、Adder8bit、Multiply8Bit、HDLExample）与 testbench 生成；
  - 参考语料 125 个 `.dig`（70 `test/vhdl` + 53 `hdl` + 2 `pinControl`）：**111** 个 VHDL+Verilog 均导出成功；**14** 个泛型/ROM 文件为已知缺口（`Variable not found: args` 11 个、`no output connected to net` 3 个、ROM 缺 label 1 个；测试中列为 known failures）；
  - GHDL：5 个代表电路（FullAdder、Adder8bit、CompRC、mux、Counter4Bit）设计编译/elaborate 通过；5 个 testbench 编译并运行，无 assertion error；
  - iverilog：5 个代表电路编译 + vvp 仿真通过（无 assertion error/FAILED/ERROR）。
- 修复的 5 处 `digital-hdl` 生成器缺陷：VHDL testbench `for ... loop` 缺换行；时钟分频器缺 `cin => C` 连接；悬空输出（`~Q`/splitter 未用位）不再建网；多行端口描述按 Java `printComment` 续行缩进；Verilog 实例名后补空格。
- 未完成：泛型电路 HDL 导出（14 文件）；`romPreload/lut.dig` 的 ROM label；`Ram32BitTest.dig` 依赖的 `RAM32Bit.dig` 等 4 个库文件已内置到 `tests/data/lib/RAMs`（测试自包含）。

### 7.4 update.rs HTTPS 实测

- `SystemTransport`（WinHTTP）实测：
  - `GET https://api.github.com/repos/zsf0201/digital-rs` → 200（或未认证限流 403 `rate limit`，均证明 HTTPS 通路正常）；
  - `UpdateChecker::new(SystemTransport).check_now()` 对 `DEFAULT_RELEASES_URL` → 仓库当前 0 个 release，返回 `Http { status: 404, message: "尚未发布任何版本" }`（非 Offline/Network）；
  - `GET http://github.com/zsf0201/digital-rs` → 301 → https → 200（修复了 `http_get` 跟随 http→https 重定向仍走明文 TCP 的问题，现由 WinHTTP 接管）；
  - `GET https://digital-rs-nonexistent.invalid/latest` → `Offline` 可读错误；
  - 本地 `https://127.0.0.1:1/...` → `Offline`（WinHTTP 12029）。
- 单测：`cargo test -p digital-ui update::` 19 过 / 3 ignored；`--ignored` 3 过；新增离线/截断/重定向环/非法 URL/解析边界测试；3 个绑定端口测试已使用 `PORT_TEST_LOCK`。

### 7.5 其他验证摘要

- `cargo test -p digital-hdl`：28 过（hdl_parity 17 + hdl_tests 11）；`cargo clippy -p digital-hdl --all-targets -- -D warnings` 通过。
- `cargo test -p digital-ui`：171 过 / 3 ignored（live 单独 3 过）；clippy 仅既有 `digital-scene` 未使用依赖警告。
- `cargo test -p digital-cli`：38 过；`cargo test -p digital-analysis`：91 过 + 新增 `sup01_throughput` 1 过（debug 与 release 均过）；`cargo test -p digital-scene`：48 过；`cargo test -p digital-hgs`：58 过；`cargo test -p digital-plugin-host`：25 过；`cargo test -p digital-core --test noise_oscillation --test recorder`：16 过；`cargo test -p digital-rs --test atomic_save`：12 过。
- `python scripts/check_docs.py`：11 文件 / 146 ID / 0 错；`python scripts/check_lang.py`：ok；`python scripts/gen_tokens.py --check`：通过；`python scripts/check_i18n.py`：通过（704 新 UI 键、1634 语言键；`test_editor.unnamed` 等键已由主代理补齐）。

### 7.6 未测项与原因

- GUI 真机项：SUP-06 60 fps、SUP-17 IME/DPI/Narrator、SUP-16 标签/会话/命令面板计时、SUP-05 导出 PNG 与屏幕一致、SUP-10 UI 帧率与卸载内存、SUP-15 实时时钟（未实现）、SUP-18 宽位宽（未实现，D-04 待确认）。S27 真机 GUI 验证（2026-12-25，报告 `E:/digital-rs-target/round5_gui_report.md`）已覆盖新 UI 主界面/6 菜单/命令面板/9 新视图/7 覆盖层/多窗口/演示/锁定/收藏/关闭确认/更新检查/外设（Telnet 示例仿真），发现并修复 H1–H4/M1–M3/L1–L6（`5f706d7`：交通灯关闭走未保存确认、覆盖层关闭回焦画布与命令面板打开视图自动聚焦、画布仅交互时吞 Esc、覆盖层尺寸按视口钳制、主窗口 DPI 二次缩放、外设窗口钳制到根边界、卡诺图角标列宽、命令面板关键字、收藏编号、数据编辑器元件校验、Probe 命名信号优先、状态栏锁定/错误本地化）；仍未测：拖放打开、更新检查成功路径、除 Telnet/Terminal/Keyboard/Probe 外的外设窗口、各视图深度编辑交互。
- SUP-03：FSM 编辑器撤销/重做未实现（`fsm_view.rs` 无撤销栈，`app.rs` 的 Ctrl+Z/Ctrl+Y 只作用于主文档）；2,000 元件大文档 undo p95 debug 38.1 ms → release 32.6 ms（超 16 ms）→ `119b0b8` 优化后 release **undo p95 3.2 ms / redo 4.5 ms**（≤16 ms 达标；`DigFile::circuit` 无 reference 快速路径 + undo/redo `mem::replace` 交换根）；10k 编辑 32 元件文档 release undo p95 0.062 ms / redo 0.058 ms；1,000 步撤销/重做内存增量 ≤50 MB 未测。
- SUP-04：采样开销端到端（with-recorder）计时受共享机器噪声影响，隔离测量 0.15–0.17%；GUI 帧上屏（含渲染）未测，仅无头帧读。
- SUP-07：1,000 次强杀未跑（脚本支持 `--iterations 1000`，本次 200 次/模式）；3 MB 保存 release ≤50 ms 未测（debug 81 ms）；恢复面板未测。
- SUP-08：1,000 次强杀未跑（同上）；Process Monitor 验证注册表 0 写入未测（代码路径不写注册表）；非法 UTF-8 配置走读错误提示但不生成 `.corrupt` 备份（`config.rs` 现状）。
- SUP-09：原版 Digital 真机剪贴板三向（Rust↔Java）未测；多格式剪贴板（JSON/SVG/PNG）未测；`ClipboardFragment` 缺 `from_xml`/`to_xml` API（测试用 `SchematicDocument::from_xml` + `copy_selection` 等价路径）。
- SUP-11：CLI 未依赖 digital-hgs，`--diagnostics=json` 目前只格式化 CLI/测试错误（含 HGS `(line N)` 提取），不能在 CLI 内一次报多处 HGS 语法错误；GUI 波浪线/错误面板未测；测试向量/VHDL/Verilog 模板多错与 10 万行 HDL 解析 ≤200 ms 未测（本次覆盖 HGS 程序与 HGS 模板）。
- 内核吞吐口径：`sup01_throughput` 以 `steps × stats_entries` 估算节点更新；Adder8bit 14.78 M/s 达标，但小电路（5 节点）仅 3.75 M/s，说明每步调度开销在小电路上占主导；更严格的口径需专门微基准。

### 7.7 本次改动文件（S23）

- `crates/digital-hdl/tests/hdl_parity.rs`（新，约 735 行）+ `tests/data/{golden,hdl_names,pinControl,vhdl,lib}`（新测试数据：15 golden + 2 hdl_names + 2 pinControl + 72 vhdl + 4 RAM 库文件）；
- `crates/digital-ui/src/update.rs`（+约 220 行测试与 http→https 修复）；
- `scripts/bench.py`（扩展内存/启动/SVG/并行/环境字段）；
- `crates/digital-analysis/tests/sup01_throughput.rs`（新，93 行）；
- `crates/digital-hdl/src/{vhdl.rs,verilog.rs,model.rs}`（5 处缺陷修复，超出原文件清单，已向主代理报告）；
- `docs/design/surpass.md`（本节）。
- 第四轮主代理补充：`crates/digital-components/src/elements.rs` 实现 `RS_FF`/`RS_FF_AS`/`BitCount`/`Seven-Seg`/`Seven-Seg-Hex`/`SixteenSeg`/`LightBulb`/`AsyncSeq` 与 `element_stats` 条目（`stats` 177→188/189 精确、0 未支持、1 同错误、0 差异）；`crates/app/src/library.rs` 加入 `RS_FF`/`RS_FF_AS`；`crates/digital-ui/src/i18n.rs` 补齐 `test_editor.unnamed` 等键。

### 7.8 S26 实测明细（SUP-03/04/07/08/09/11，2026-12-25）

- 环境：同 §7 基准机；共享 `E:/digital-rs-target`（dev profile `opt-level=1`；release 仅 `digital-core` 测试可构建，`digital-rs` release 测试因 `release/digital-rs.exe` 被其他进程占用未能链接）。
- SUP-03（`crates/app/tests/sup_bench.rs`）：
  - `undo_redo_after_10k_history_under_16ms`：32 元件文档 10,000 次 `set_element_attribute`（4.7 s），保留 200 条历史；undo 中位 0.35 ms / p95 0.43 ms / max 0.88 ms；redo 中位 0.35 ms / p95 0.41 ms / max 0.64 ms；200 次 undo 后 XML 与 200 次 redo 后 XML 均精确还原。
  - `undo_redo_on_large_document_budget`：2,000 元件 + 2,000 导线文档 undo/redo p95 38.1 ms / max 41.6 ms（debug，超 16 ms；release 未复测）。
  - FSM 撤销：`fsm_view.rs` 无 undo/redo 字段或方法；`app.rs` 的 `C::Undo`/`C::Redo` 只调用 `self.doc.undo()/redo()`，FSM 视图未接入。
- SUP-04（`crates/digital-core/tests/sup_samples.rs`，debug / release）：
  - 10M×4 列全保留：记录 651 ms（65 ns/样本）/ 774 ms（77 ns/样本；另次 552 ms）；snapshot p95 0.11 / 0.20 ms；1920 样本帧读 p95 0.57 / 0.85 ms。
  - 10M 滚动 1M 窗口：记录 504 ms（50 ns/样本）/ 526 ms（53 ns/样本）；snapshot p95 0.017 / 0.018 ms；帧读 p95 0.47 / 0.35 ms。
  - 零拷贝：1M×4 snapshot 0.03 / 0.05 ms vs 全量拷贝 15.8 / 47.4 ms（502× / 905×）；100 次重绘 snapshot p95 0.009 / 0.030 ms；版本化隔离与 `Arc::make_mut` 单块复制验证通过。
  - 采样开销：64 节点链 20k 步，3 列 `record_model` 0.86 / 0.61 ms vs 步进 493 / 418 ms（0.17% / 0.15%）；端到端 with-recorder 计时受共享机器噪声影响（-20% / -16%，仅作参考）。
- SUP-07/08（`scripts/sup_kill_test.py`，`--iterations 200 --skip-ui-config-tests`，46.75 s）：
  - doc 模式 200 次强杀：old=123 / new=77 / corrupt=0；临时文件残留 51 个（崩溃预期，脚本逐次清理）。
  - config 模式 200 次强杀：old=105 / new=95 / corrupt=0；临时文件残留 128 个。
  - 损坏配置样本：`sup_bench::corrupt_config_samples_do_not_panic_and_report` 24 例（22 解析损坏备份恢复 + 2 非法 UTF-8 读错误提示），0 panic；`cargo test -p digital-ui config::tests` 10/10 通过。
- SUP-09（`sup_bench.rs`）：`clipboard_roundtrip_three_way` 通过（含 FullAdder 语料若存在）；`malicious_and_random_xml_never_panics` 23 命名 + 100 随机 = 123 例 0 panic；非法 UTF-8 文件 `open` 返回 Err。
- SUP-11（`crates/digital-hgs`、`crates/digital-cli`）：
  - `cargo test -p digital-hgs` 65/65 通过；`sup11_diagnostics` 7 项：程序 10 错报 10 处、模板 10 错报 10 处、1-based 行列 span、JSON schema 校验、默认单错文本 7 例 + 模板 1 例 100% 一致、块内恢复、词法错误恢复。
  - `cargo test -p digital-cli` 43/43 通过；`--diagnostics=json` 新增 6 项单测（缺失文件 schema、无测试用例、非法值、HGS 行号提取、默认输出不变）。
- 本次改动文件：`crates/app/tests/sup_bench.rs`（新）、`crates/digital-core/tests/sup_samples.rs`（新）、`crates/digital-hgs/src/{lexer.rs,parser.rs,lib.rs}`、`crates/digital-hgs/tests/sup11_diagnostics.rs`（新）、`crates/digital-cli/src/lib.rs`、`scripts/sup_kill_test.py`（新）、`docs/design/surpass.md`（本节）。

### 7.9 S29 NFR 基准明细（SUP-01/06/17 无头部分，2026-12-25）

- 5000/5000 场景（`crates/digital-scene/tests/nfr_5000.rs`，release 空载复测）：构建 6.4 ms、裁剪 0.029 ms、裁剪后 draw list 0.35 ms（1,755 命令）、fit-all 4.32 ms（15,556 命令）、1000 次命中 131.6 ms（131.6 µs/次）；首次 release 6.4/0.025/0.23/3.43/124 ms；debug 15.2/0.109/0.49/7.80/533 ms。
- 启动/打开路径（`crates/app/tests/nfr_startup.rs`）：Conway 修复前 release 中位 727.3 ms（解析 115.2、库 5.6、纯模型 152.8、`Simulation::new` 581.8、场景 29.9、首帧 draw 1.9）；根因 `simulation.rs::compute_pin_names` 对 1,200 个 `cellLUT.dig` 实例逐个 `library.load`；加缓存后 debug 399.8 ms，release 复测 **312.8–340.6 ms**（解析 115–130、库 6.3–6.7、模型 154–216、`Simulation::new` 152–174、场景 29–33、首帧 draw 1.4–2.1）；FullAdder 7.0 ms。
- CLI（`scripts/nfr_bench.py`，release 空载 7 次复测，`git_head=119b0b8`）：CLI 启动 33.5 ms / 9.1 MB；FullAdder test **45.5 ms** / 9.9 MB（SUP-01 ≤150 ms 达标）；Conway svg 1162.2 ms / 48.0 MB / 输出 6,010,158 B；Conway stats **294.8 ms** / 76.1 MB（SUP-01 ≤500 ms 达标）；`all_targets_met=true`（首次 release 41.3/48.6/1357.4/320.4 ms）。
- DPI/缩放：`crates/digital-ui/src/tokens.rs` 新增 `dpi_scale_contract_keeps_min_font_and_proportional_layout`（12 px 最小字号、100/150/200% 线性缩放、主题无关）；主代理把 `app.rs` 菜单快捷键/元件库分类/状态栏与 `digital-scene/src/draw.rs` 画布标签/引脚名统一到 ≥12 px（元件名 13 px）。
- IME/快捷键守卫：`crates/app/src/text_input.rs` 新增 3 测试（组合期间抑制 Changed/Submitted、TextInput 焦点下 11 个画布单键/space/escape/数字/F4–F11 不触发、Ctrl 和弦白名单）。
- 未测（需真机）：SUP-06 60 fps 帧时间/首窗 260 ms、SUP-17 微软拼音 0 误触发/200% DPI 截图/Narrator、SUP-16 标签切换/命令面板计时、GUI 峰值内存。
- 报告：`E:/digital-rs-target/round5_nfr_report.md`、`E:/digital-rs-target/nfr_bench.json`。

### 7.10 第六轮 NFR 复测（2026-12-26，`3ce4026`）

- 5000/5000 场景（`nfr_5000`，release）：构建 7.4 ms、裁剪 0.048 ms、裁剪后 draw list 0.40 ms（1,755 命令）、fit-all 4.21 ms（15,556 命令）、1000 次命中 134.8 ms（134.8 µs/次）。
- 启动/打开路径（`nfr_startup`，release）：Conway 342.9 ms（解析 112.5、库 6.8、模型 167.9、`Simulation::new` 181.7、场景 39.6、首帧 draw 2.2）；FullAdder 7.8 ms。
- CLI（`scripts/nfr_bench.py`，release 7 次，`git_head=3ce4026`）：CLI 启动 42.4 ms / 9.2 MB；FullAdder test **65.2 ms** / 10.0 MB（SUP-01 ≤150 ms 达标）；Conway svg 1246.4 ms / 48.0 MB / 输出 5.73 MB；Conway stats **309.9 ms** / 76.3 MB（SUP-01 ≤500 ms 达标）；`all_targets_met=true`（首次运行受系统负载影响 stats 563.9 ms 未达标，空载复测 309.9 ms 达标）。
- 撤销/重做（`sup_bench` release）：2000 元件文档 undo p95 4.9 ms / max 5.6 ms、redo p95 4.5 ms / max 4.7 ms（≤16 ms 达标）；32 元件 10k 编辑 undo p95 0.061 ms / redo p95 0.052 ms。
- 报告：`E:/digital-rs-target/nfr_bench.json`、`E:/digital-rs-target/round6_shots/`。
