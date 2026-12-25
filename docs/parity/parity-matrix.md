# 对等矩阵（Parity Matrix）

> 基线：Digital master `d4f2825`（2026-11-20）+ v0.31 发行包作为行为 oracle。
> 目标：`digital-rs`（Rust / GPUI 0.3 / GPL-3.0）**功能对等——一个功能不落**；唯一有意功能性偏差为 [DEVIATION-01](#deviation-01-java-元件-jar--wasm-插件-abi)。
> 明细见 [`feature-audit.md`](feature-audit.md)（146 个 ID）、[`components.csv`](components.csv)（241 行元件）、[`shortcuts.md`](shortcuts.md)、[`cli.md`](cli.md)、[`test-corpus.md`](test-corpus.md)；设计见 [`../design/design-brief.md`](../design/design-brief.md)；原版缺陷研究与超越清单（SUP-01…18，**不是对等 ID，不计入完成度**）见 [`../design/surpass.md`](../design/surpass.md)。
> 本文件是**进度总账**：每完成一项能力，更新 §1 的"状态"列与 §4 的证据；每出现一项偏差，在 §3 登记新条目（保持 ID 稳定）。本矩阵始终是**对等验收的硬门槛**；SUP 是附加体验目标，任何改变旧可观察结果的 SUP 须按 §3 登记偏差并经用户确认。

## 0. 口径

- **对等**：同一输入（`.dig`/`.fsm`/`.tru`/测试向量/CLI 参数）在 Digital 与 `digital-rs` 上得到**语义一致**的结果——电路双向可开且往返不丢信息；测试结论、失败行号与失败百分比一致；CLI 退出码与文本协议一致；图元/引脚/连接/仿真值一致。**不要求**像素级外观一致（UI 全面重设计）。
- **优先级**：P0 = 缺了就不是 Digital（M1 必须）；P1 = 核心体验/主要功能；P2 = 进阶/长尾。
- **里程碑**：M1（wk3–6）内核 + `.dig` + 编辑器 + 基础元件 + 四主题；M2（wk7–12）全元件/74xx/存储/CPU/波形/测试/FSM/分析与综合；M3（wk13–18）HDL/JEDEC/GAL/ATF/SVG/TCP/通用电路/WASM 插件/i18n/示例；M4（wk19–24）对拍/性能/Windows 打包与发布（**用户 2026-12-22 决定：先只做 Windows**，macOS/Linux 暂缓）。
- **状态**（截至 2026-12-25）：`未开始` / `进行中` / `已实现（待验收）` / `已验收`。M0 只交付设计与审计资产，**产品功能均为"未开始"**。
- **功能下限 vs 体验上限**（用户 2026-12-22 指示）：146 个 parity ID 与原版可观察语义是硬门槛；[`../design/surpass.md`](../design/surpass.md) 的 SUP-01…18 是附加体验/性能/可靠性目标（内部重实现须对拍证明等价；纯增补不得改默认行为；改变旧结果的候选 D-01…D-04 待确认后才会写入 §3 成为 `DEVIATION-02…` 或非偏差说明）。

## 1. 能力域总览矩阵

| 能力域 | ID 范围 | 条目 | 对等目标（验收口径） | 里程碑 | 状态（2026-12-25） | 主要 crate / 依赖 |
|---|---|---:|---|---|---|---|
| 文件与格式（FILE） | FILE-01…15 | 15 | 727 个语料 `.dig` 全部可开；写出的 `.dig` 能被 Digital 打开且往返语义等价（未知属性原样保留）；`.fsm`/`.tru` 无损；ROM 导入（Logisim/Intel HEX/bin）字序一致；SVG/PNG/ZIP 导出与 CLI 同源；最近文件/启动参数/配置/文件关联可用 | M1（01/02/05/12–14）、M2（03/04/07/09）、M3（08/11）、M4（10/15） | 进行中（M1：无损 XML/`.dig` 读取与往返（717 文件）、XStream `reference=` 解析、库目录扫描 + `Library::merge`/`DIGITAL_RS_LIB`；M2/M3：ROM 导入（Logisim hex/Intel HEX/raw binary/DataField，`digital-formats::importer`）、PNG 1×/2× 导出（resvg）、ZIP 打包导出（stored + CRC32 + MANIFEST）、表格 CSV/Hex/LaTeX/TestCase 导出（`table_export`）；`.fsm` 无损读写（`digital-fsm`）、`.tru` 往返（`digital-analysis::truth_table`）；`42f2554` 数据编辑器/属性对话框/帮助中心视图接线、`c1ed16c` 配置未知键保留/损坏备份/`ConfigLoadReport`；GUI 文件对话框/最近文件/文件关联未接线；第四轮 `e7fd4ab` 真值表 `.tru`/CSV 打开保存、`5f7f4d0` 拖放 `.dig` 打开） | `digital-formats`、`digital-scene`、`digital-app`；依赖 [test-corpus](test-corpus.md)、[cli](cli.md) |
| 原理图编辑器（EDIT） | EDIT-01…21 | 21 | 画布/缩放/平移/网格/IEEE↔DIN；选择/放置/连线/折线/拆分/撤销/剪贴板/吸管/隧道/属性/标签编号/测量顺序/查找/视图/收藏/自定义图形/通用电路实例化/锁定模式/数据编辑器/文本格式 `~{}_^`/符号切换 | M1（01–14/17/18/21）、M2（15/16/19/20） | 进行中（第二轮：`digital-ui` 令牌/主题/i18n/config、`digital-scene` 原理图几何/命中/主题化 DrawList/相机/波形/文本格式化、builder 探针、app 文档模型（无损 XML 事实源、原子保存、命令撤销栈、剪贴板）与新 GPUI 外壳/画布/仿真/编辑已落地 `ba00724`；`42f2554` 属性对话框/数据编辑器/真值表/FSM/HDL/插件管理/帮助中心/波形视图接入外壳；查找/收藏/自定义图形/通用电路实例化/锁定模式等未接线；第四轮 `6086a0d` 查找替换/视图收藏/锁定模式、`25e5ca5` 自定义图形编辑器/通用电路参数对话框、`5f7f4d0` 全部接入外壳与快捷键） | `digital-ui`、`digital-scene`；快捷键契约见 [shortcuts](shortcuts.md) |
| 仿真内核（SIM） | SIM-01…12 | 12 | 多比特 0/1/X/Z 值模型；事件驱动稳定化；网络/总线/驱动/高阻/短路；交互控制与单步/微步/断点；导线电平标注；测量表/数据图；烧录/检查；速度测试与统计；异常诊断与定位；实时时钟；全局值 | M1（01–05/06/10 基础）、M2（07–09/11/12 完整） | 进行中（SIM-01 值模型、SIM-02 事件驱动/微步/noise/振荡与 Delay 重触发/稳态检查、SIM-03 基础网表/隧道/总线/高阻/pull/burn 检测/双向开关网络已可用；M2：波形记录器 `digital-core::recorder`、数据表 `digital-core::data`、SplitMix64 可设种子噪声与振荡诊断报告（周期/振荡节点/增长节点）已实现 `8f968ef`；`42f2554` 仿真接入 `Recorder` 波形记录（≤4096 采样 × 64 信号）并驱动 `WaveView`、远程控制（`RemoteServer` + thread_local Simulation 后端）接入；交互控制/断点/测量表/烧录/速度测试/实时时钟/全局值未完成；第四轮 `5f7f4d0` 演示模式/锁定/外设视图刷新接入） | `digital-core`、`digital-components`、`digital-analysis` |
| 元件库（COMP） | COMP-01…15 | 15 | 109 个 Java 内置元件（108 在树 + 1 遗留 `Diode`）与 126 个库电路 + 6 个 include 片段全部可用、参数/符号/帮助等价；74xx/存储/CPU 示例可仿真并通过测试；元件帮助；IEEE/DIN 符号 | M1（01/04/05 基础/08/15 基础）、M2（全部内置 + 74xx/存储）、M3（13 WASM、14 帮助补全） | 进行中（COMP-01 六类门 + Not、COMP-04 布线、COMP-08 IO 基础、算术/存储/开关/二极管/上拉下拉/74xx 库电路/Generic 已可用；M2：`pins.rs` 补齐 Div/BarrelShifter/BitCount/RS_FF/Button/DipSwitch/七段/LED/矩阵/VGA/Keyboard/MIDI/Telnet/External 引脚几何 + DIL/LAYOUT 布局信息，`peripherals.rs` 外设模型，`digital-plugin-host` WASM 插件宿主（ABI 1、wasmi 沙箱、注册表）已实现 `e76a945`；`c242a80` 外设接入 `elements::instantiate`（`StepperMotor invertOutput` 默认 true，`peripheral_builder` 9 个 `.dig` 集成测试）；`42f2554` COMP-13 插件管理器 UI 与 COMP-14 帮助中心视图接线；第四轮 `4fbbc63` 实现 RS_FF/RS_FF_AS/BitCount/Seven-Seg/Seven-Seg-Hex/SixteenSeg/LightBulb/AsyncSeq，`stats` 188/189 精确、0 未支持） | `digital-components`、`digital-formats`、`digital-scene`、`digital-plugin-host`；清单见 [components.csv](components.csv) |
| 显示与外设（PERIPH） | PERIPH-01…09 | 9 | Terminal/Console、Keyboard、VGA + GraphicCard、LedMatrix、Telnet、MIDI、RotEncoder/StepperMotor、数据图/示波器、Probe 窗口与窗口位置管理 | M2（01–04/07/08）、M3（05/06/09） | 进行中（`e76a945`：Terminal/Keyboard/VGA/GraphicCard/LedMatrix/Telnet/MIDI/RotEncoder/StepperMotor 纯逻辑与 Node 模型 + 统一实例化入口（36 测试）；`c242a80` 已接入 `.dig` 构建流程；`42f2554` 波形视图接线；外设运行时 handle 未暴露给 GUI（Terminal/Keyboard/VGA/LedMatrix/Telnet/MIDI 对话框未做），Probe 窗口/窗口位置管理未做；第四轮 `4f03374` 外设运行时句柄/Probe 行/`PeriphView` 接入 `5f7f4d0`，未真机验证） | `digital-components`、`digital-ui`；Q5 见 feature-audit §17 |
| 测试框架（TEST） | TEST-01…08 | 8 | 向量语言全语法（§4 test-corpus）；执行器逐行语义（C 三阶段、X 展开、位宽掩码、`_out`、`/pin`、`declare`、`init/memory/program`）；`F8` 结果表与状态恢复；`F11` 全目录测试；测试编辑器；向量/CSV 导出；FSM 联动；CLI `test` 输出与退出码 | M1 末（01 解析器）、M2（02–08） | 进行中（TEST-01 向量解析器全语法 + TEST-02 基础执行器 + TEST-08 CLI `test` 已落地：v0.31 `examples` **98/98**（带参考 lib），master `dig/test` 180 个带测试文件退出码 **180/180**（176 过 + 4 预期失败）；M2：目录测试运行器并行/超时/JSON-JUnit 报告（`digital-cli::test_runner`）、表格 CSV/Hex/LaTeX/TestCase 导出（`digital-formats::table_export`）、FSM `Transitions` 迁移测试生成（`digital-fsm::transitions`）已实现 `c53726b`/`a63b269`；`42f2554` Tests 视图接入 `testing_executor` 真实运行（`TestResult::row_results` 行结果）；`F11` 全目录测试/测试编辑器 GUI 未接线；第四轮 `ecb7fe9` 测试编辑器/目录测试运行器视图 + `5f7f4d0` F8/F11 接入） | `digital-core`（testing）、`digital-cli`、`digital-ui`、`digital-formats` |
| 分析与综合（ANALYSE） | ANALYSE-01…11 | 11 | `F9` 分析；真值表编辑器（含 `.tru`）；Quine-McCluskey 与教学版；表达式生成/格式化；卡诺图；表达式输入；由表/表达式生成电路（通用门/NAND/NOR/JK/LUT）；GAL16v8/22v10 JEDEC+CUPL；ATF150x CUPL/CHN/PL/TT2 + fitter；其他分析；统计/速度测试 | M2（01–07/10/11）、M3（08/09） | 进行中（`af82882`：真值表 `truth_table`（`.tru` 往返、CSV/LaTeX/Hex/TestCase 导出）、表达式解析/9 种格式化/LaTeX/NAnd-NOr-NInputs 修改器、Quine-McCluskey 与素项选择器（与 Java oracle 对拍）、LabelNumbering/SplitPinString；`43600da`：`analyser`（`ModelAnalyser`/`analyse_truth_table`）、`dependency`、`stats`、`builder`（由真值表生成电路 `circuit_to_dig_xml`、GAL/ATF/CUPL/JEDEC/pinmap，75 测试）；`42f2554` 真值表视图可分析当前电路并由真值表生成电路；未完成 ANALYSE-01/05/07/08/09/11 及 04/10 部分：卡诺图、速度测试等；第四轮 `e7fd4ab` 表达式定位解析/所有解/最小化/纯文本与 LaTeX 导出/行为测试、`5f7f4d0` 表达式对话框接入） | `digital-analysis`、`digital-builder`（或归入 analysis）、`digital-ui` |
| 状态机（FSM） | FSM-01…05 | 5 | 9 个 `.fsm` 示例及新建 FSM 的编辑/保存/导出/帮助；Moore/Mealy/Medwedew；生成迁移表/计数器/编号优化；运行中高亮；`Transitions` 测试生成 | M2 | 进行中（`a63b269`：模型、`.fsm` 无损读写、表达式/ValueParser、迁移表/QM/真值表、状态编码优化/排列枚举/迁移测试生成、编辑器视图变换/拖拽/自动布局/SVG 导出/内置示例；`42f2554` FSM 编辑器视图接入外壳（生成迁移表/计数器电路）；运行中高亮未接线；第四轮 `03533e7` 真实缩放/拖动/运行高亮） | `digital-fsm`、`digital-formats`、`digital-ui` |
| 硬件描述语言（HDL） | HDL-01…09 | 9 | 电路 → VHDL/Verilog 模型（层级/位宽/命名）；单/多文件导出与 testbench；跳过子电路；时钟集成；HGS 脚本；External/ExternalFile；工具链 XML 与 IDE 集成；CodePrinter | M3 | 进行中（`00c4795`：HDL 模型与优化管线、VHDL/Verilog 生成器与 testbench、`skipHDL`、时钟分频、External/ExternalFile 与 stdio 协议、GHDL/iverilog 工具链配置与 67 个内嵌模板；`digital-hgs` 模板模式/内建函数/运行期错误行号/loadFile-loadHex/模板宿主；环境无 ghdl/iverilog 未真实编译；`42f2554` HDL 导出视图接入外壳；第四轮 `6753015` `hdl_parity` 17 项（15 golden、GHDL 6.0.0/iverilog 12.0 真实编译仿真 5 电路）、修复 5 处生成器缺陷） | `digital-hdl`、`digital-components`（External） |
| 外部工具与扩展（EXT） | EXT-01…06 | 6 | GHDL/iverilog 协同仿真与导出验证；ATF fitter/ATMISP；通用外部程序；34 个 HDL 模板库文件；**WASM 插件 ABI** | M3 | 进行中（工具链配置与 67 个内嵌模板已实现 `00c4795`；WASM 插件宿主 ABI 1/wasmi 沙箱/注册表已实现 `e76a945`（DEVIATION-01）；GHDL/iverilog 协同仿真与 ATF fitter 未实测；第四轮 `6753015` 本机安装 GHDL 6.0.0/iverilog 12.0 并真实编译仿真 5 个代表电路） | `digital-hdl`、`digital-plugin-host`；外部工具可选（缺失时报可操作错误） |
| 命令行（CLI） | CLI-01…06 | 6 | `test`/`svg`/`stats`/`run` 参数语法与怪癖、stdout 文本协议、退出码 0/N/100/101/104/105/106/200/203 逐项一致；纯无界面进程 | M1 骨架（05/06）、M2（01/03）、M3（02/04） | 进行中（CLI-01 `test` 已过 v0.31 `examples` 98/98 与 `dig/test` 退出码 180/180；`svg`/`stats`/`run` 已实现：`4f95151` 补齐 SVG 图元长尾后 `svg` 默认 **34/34 精确** + 11 开关 30/30、`stats` **177/189 精确**（11 未支持元件、0 差异）、`run` 6/6（快照已更新）；M2/M3：`--jobs/--timeout/--report=json\|junit/--fail-fast`、目录测试运行器、`--lang`/`DIGITAL_LANG`、SVG 像素尺寸导出、`cli_golden` 17 项 + `sup14_timeout` 已实现 `c53726b`；全语料 SVG 114/123 精确（剩余 9 个为 Java 中文偏好导致的 Counter/Terminal 短名差异）；第四轮 `4fbbc63` 元件补齐后 `stats` **188/189 精确**、0 未支持、1 同错误、0 差异） | `digital-cli`；契约见 [cli.md](cli.md) |
| GUI 外壳与对话框（GUI） | GUI-01…15 | 15 | 原版全部菜单动作/对话框/鼠标交互在新 UI 中均有对应入口（入口可按新设计迁移，见 design brief §10）；多窗口；教程；更新检查指向本仓库；远程控制 TCP 协议；文档/帮助入口；拖放/关闭确认/未保存提示 | M1 骨架（01/02/04/06 基础/14）、M2（03/07/08/12/15）、M3（09/10/11） | 进行中（`ba00724`：现代 UI 外壳重做——八主题两族（清透/毛玻璃 + 经典）、玻璃皮肤、交互动效、自绘标题栏/标签栏/工具栏/玻璃面板/状态栏、命令面板/设置/快捷键/关于/Toast、菜单与主题下拉锚定、画布 fit；`42f2554` 8 个视图控制器（FSM/HDL/真值表/数据编辑器/属性/插件管理/帮助中心/波形）接入外壳与菜单/命令面板，远程控制与检查更新接入；多窗口/教程/拖放/关闭确认未接线；第四轮 `5f7f4d0` 多窗口/演示模式/锁定/拖放/关闭确认/教程/表达式/外设/测试编辑器/目录测试/查找/自定义图形/通用参数全部接线） | `digital-ui`、`digital-scene`、`digital-app` |
| 国际化与外观（I18N） | I18N-01…07 | 7 | 7 语言字符串（en/de/es/fr/it/pt/zh）；zh 补全 19 缺失键；中文优先新文案；四主题 token 化/即时切换/持久化/对比度通过；字体与 100–200% 缩放；文本格式引擎；数值格式 `IntFormat`/`ValueFormatter` | M1（01 zh/en、02、04、05）、M2（06/07）、M3（01 其余 5 语言、03） | 进行中（`ba00724`：7 语言 i18n 数据 1634 键（`check_lang.py` zh 100%）、离线帮助中心、数值格式、`check_i18n.py` 446 新 UI 键（`42f2554` 新增约 230 键）；八主题令牌/即时切换/持久化/对比度通过；字体与 DPI 缩放、文本格式化引擎（`digital-scene::text_format`）已实现；其余 5 语言 GUI 切换已接线；第四轮 `e7fd4ab` 新增 258 键（共 704 新 UI 键）） | `digital-ui`、`digital-core`、`digital-scene`；令牌见 `docs/design/tokens.json` |
| 平台与发布（PLAT） | PLAT-01…07 | 7 | **当前范围：仅 Windows**（用户 2026-12-22）。Windows NSIS 按用户安装包 + 便携 zip（release 无控制台）；CI 仅 Windows 任务；随包 `examples/`+`lib/`+`docu/`；配置目录抽象（Windows `%APPDATA%`）；SemVer 发布流程。**PLAT-02（macOS）/PLAT-03（Linux）暂缓，非功能缺失**，待用户后续恢复 | M1（lib、debug 自用）、M4（Windows 安装包/CI/发布）；02/03 暂缓 | 进行中（Windows 打包已跑通 `98e89d5`：`scripts/package.ps1 -GuiSmoke` exit 0，`dist/Digital-RS-0.1.0-setup.exe` 4.83 MB + `portable-win64.zip` 7.11 MB（340 项），release 版本资源 0.1.0.0，冒烟 CLI passed + GUI 存活 4s；CI 工作流已写未在 GitHub 实跑；PLAT-02/03 暂缓；第四轮便携版 zip 重新打包并冒烟） | packaging、`.github/workflows/ci.yml`、`scripts/` |
| **合计** | **146 个 ID** | **146** | | **M1–M4** | **0 / 146 已验收**；M1 切片 1–5 + CLI 四子命令 + 第二轮 UI 重做与 M2–M4 并行补齐 + 第三轮视图接线与 S11–S16 并行补齐（944 测试通过，两套基线对齐，svg 34/34、stats 188/189）；真机验收待做 | 12 个 crate：digital-core/formats/components/cli/hgs/ui/scene/fsm/analysis/hdl/plugin-host + app |

> 说明：`ANALYSE-08/09`（GAL/ATF）的计划落地 crate 是 `digital-analysis`（或后续拆出的 builder 子模块）；`digital-cli` 在 M1 先建骨架并接入 `--help`/`--version`（新增便捷入口，见 `cli.md` §0）。

## 2. 里程碑出口条件（与 ID 对应）

| 里程碑 | 主题 | 出口条件（Gate） | 对应 ID 示例 |
|---|---|---|---|
| **M0**（wk1–2） | 审计、设计、工程底座 | 功能审计/快捷键/CLI/元件清单/测试语料/对等矩阵完成；四主题令牌与 24 张视觉稿评审通过；仓库、许可证、CI 草稿、GPUI spike 可构建 | 本文档 + `docs/design/` + 已完成（2026-12-22） |
| **M1**（wk3–6） | 核心 + `.dig` + 编辑器 + 基础元件 + 四主题 | `.dig` 读写往返全部语料；元件库加载；事件驱动内核与基础元件（门/布线/IO/基础时序）；画布编辑与快捷键/鼠标主链路；四主题落地并持久化；`CLI test` 跑通 v0.31 `examples` 的 98 文件/414 用例（或明确列出未过项） | FILE-01/02/05/12–14、EDIT-01…14/17/18/21、SIM-01…06/10、COMP-01/04/05 基础/08/15、TEST-01（解析器）、CLI-05/06、GUI-01/02/04/06/14、I18N-01/02/04/05、PLAT-01（调试） |
| **M2**（wk7–12） | 全元件/74xx/存储/CPU/波形/测试/FSM/分析 | 109 内置元件 + 126 库电路（含 74xx/存储）全部可用；CPU/Processor 示例通过；测试框架全链路（解析器/执行器/`F8`/`F11`/编辑器/导出）+ `dig/test` 176 通过 + 4 预期失败；波形/数据图；FSM 全链路；分析/真值表/最小化/卡诺图/生成电路；`cli test/stats` | COMP-02/03/05/06/07/09/11/12、SIM-07/08/09/11/12、TEST-01…08、FSM-01…05、ANALYSE-01…07/10/11、PERIPH-01…04/07/08、EDIT-15/16/19/20、GUI-03/07/08/12/15、CLI-01/03、I18N-06/07 |
| **M3**（wk13–18） | HDL/GAL/ATF/SVG/TCP/通用/WASM/i18n/示例 | VHDL/Verilog 导出与 testbench、外部 HDL 协同仿真、HGS、工具链配置；GAL/ATF 导出；SVG/PNG/ZIP 导出；Telnet/MIDI；WASM 插件 ABI + 插件管理器；其余 5 语言；`cli svg/run`；随包示例补全 | HDL-01…09、EXT-01…06、COMP-13/14、ANALYSE-08/09、FILE-08/11、PERIPH-05/06/09、GUI-09/10/11、CLI-02/04、I18N-01/03 |
| **M4**（wk19–24） | 对拍、性能、Windows 打包与发布 | 三个语料 + CLI 对拍全量通过（或差异清零）；真实 Windows 微软拼音 IME/原生对话框/剪贴板/快捷键/撤销链验收；5000/5000 元件 60 fps 实测；60 项以上性能/稳定性回归；[`../design/surpass.md`](../design/surpass.md) 的 SUP-01…18 目标同机实测并回填（附加项，不替代任何 parity ID）；Windows NSIS + zip 产物在 CI 出包并冒烟；**macOS/Linux 产物随用户"先只做 Windows"决定暂缓**（PLAT-02/03 恢复时补） | 全部 TEST/CLI/NFR 验收、SUP-01…18 实测、FILE-10/15、PLAT-01/04/05/06/07（02/03 暂缓）、GUI-13（Q2） |

> NFR（非功能需求）不在 146 个功能 ID 内，单列于 `feature-audit.md` 末尾或本文 §4 的性能/可访问性门槛：60 fps @ 5000/5000 元件、首窗 260 ms 可交互、文本对比度 ≥4.5:1、系统"减少动效"、100–200% 缩放、12 px 最小字号、IME 组合期间不触发单键快捷键。

## 3. 有意偏差登记

### DEVIATION-01：Java 元件 jar → WASM 插件 ABI

| 项 | 内容 |
|---|---|
| 状态 | **已批准（计划内）**；M1 定义 ABI 草案，M3 实现宿主与插件管理器 UI |
| 原版能力 | 用户用 Java 实现 `CustomElement`/`Element`，打包为 jar，经设置 `jarPath` 由 `JarComponentManager` 扫描加载（`FILE-06`、`COMP-13`、`EXT-06`；含 HDL 模板能力） |
| 替代实现 | `.wasm` 插件（WASI 预览 1 子集 + 自定义 `digital:element` 接口）+ `plugin.toml` 清单；设置 → 插件 中安装/启用/卸载；能力声明 + 用户确认；沙箱执行，ABI 版本校验，失败/超时可由宿主终止；ABI 提供 `hdl_template(kind)` 导出 |
| 受影响 ID | FILE-06、COMP-13、EXT-06（`HDL-04` 的跳过子电路与插件无直接冲突） |
| 不兼容与缓解 | 现有 Java jar **不能直接加载**；提供迁移指南 + 1–2 个官方示例插件（自定义门、带 HDL 模板的元件）；内置元件全部 Rust 原生实现，不经插件层；未实现 HDL 能力的插件导出时给明确错误 |
| 验收 | 插件管理器可安装/启用/卸载示例 `.wasm`；插件元件出现在"自定义 (WASM)"分类并可参与仿真与测试；ABI 不匹配/陷阱/超时被安全处理；迁移文档与示例插件随仓库提供 |
| 跟踪 | 本条目为唯一功能性偏差；`feature-audit.md` §15 为同一登记 |

### 不构成功能缺失的呈现层 / 工程层变化（非偏差，不计入 DEVIATION）

1. **UI 全面重设计**：GPUI 原生、四主题、`Ctrl+K` 命令面板、统一设置对话框（`Ctrl+,` 为新增）、`[原理图 | 波形 | 测试]` 视图分段、动效规范、中文优先；原版全部功能在新 UI 有对应入口（`GUI-01…15`、`I18N-04`、设计 brief）。
2. **配置格式**：不使用 Java `Preferences` 二进制与 `.digital.cfg`；改为纯文本跨平台配置（`FILE-14`、`PLAT-06`；可选的"导入 Java 设置"工具列 M3 低优先级，Q3）。
3. **图标与视觉资产**重新绘制（不复制 Swing 图标）；报错文案重写（中文优先/英文同步），错误类别与定位信息等价。
4. **更新检查**指向本仓库发布源（`GUI-09`），不再访问原版 GitHub 仓库。
5. **配色方案**：原版 `ColorScheme` 预设/自定义编辑器（`GUI-13`）由四主题取代；SVG/PNG 导出的 `-highContrast`/`-monochrome` 保留（Q2 待确认，若用户要求可后补）。
6. **CLI 增强**：新增 `digital-rs --help`/`--version`/`--lang`/`DIGITAL_LANG`；原版输入模式与退出码保持（`cli.md` §0）。
7. **平台差异**：原版支持 MIDI（`javax.sound.midi`）与 Telnet；`digital-rs` 计划 Telnet 用纯 Rust 标准库、MIDI 用 `midir`（MIT）或延后到 M4（Q5，`PERIPH-05/06`）。
8. **交付范围（暂缓而非缺失）**：用户 2026-12-22 明确"**先只做 Windows**"——macOS/Linux 打包、签名/公证与对应 CI 任务（`PLAT-02`/`PLAT-03`，以及 `PLAT-04` 的非 Windows 部分）暂缓，待用户后续指示再恢复；代码侧保留跨平台边界（路径/配置目录抽象），不因此删除任何原版功能。

### SUP 超越项与偏差的关系（2026-12-22）

[`../design/surpass.md`](../design/surpass.md) 的 SUP-01…18 是本矩阵之外的**体验上限**，不计入 146 个对等 ID 的完成度。其中：

- **内部重实现**（SUP-01/03/04/06/07/08/13/14/15 的引擎部分）：换数据结构/调度/渲染，可观察语义不变，以差分对拍（§4）为证据，属非偏差。
- **纯增补且默认关闭/不改变旧输出**（SUP-02 `--noise-seed`、SUP-05 双光标/主题化图表、SUP-09 多格式剪贴板、SUP-10 沙箱/热重载（DEVIATION-01 范围内）、SUP-11 多错/JSON、SUP-12 帮助搜索、SUP-14 超时/报告、SUP-16 标签页/命令面板/查找替换、SUP-17 键盘/IME/冗余编码）：非偏差，按设计 brief 与 SUP 验收。
- **会改变旧可观察结果的候选**（`surpass.md` §5 的 D-01…D-04：zh 缺键补中文、启动不自动联网检查更新、自动保存/恢复默认开启、宽位宽 >64 位 opt-in）：**未经用户确认不得改默认**；确认后在本节登记为 `DEVIATION-02…`（或在非偏差清单注明理由），并同步到 `PROJECT.md` §5/§11。

## 4. 验收证据链

| 能力域 | 对等证据（oracle / 语料） | 工具与资产 | 现有状态 |
|---|---|---|---|
| FILE | 727 个语料 `.dig` 全部可加载；随机抽样与全量往返后由 Digital 打开且语义相等；132 个 lib 与 v0.31 逐字节一致；`.fsm` 9 个示例无损 | `docs/parity/tools/inventory.json`、`lib_v031.tsv`、`v031_diff.txt`、`gen_components_csv.py` | 基线完成；实现待 M1 |
| COMP | 241 行元件清单（109 内置 + 126 库 + 6 include）；每个元件有中英文名/帮助/示例使用次数；示例与 `dig/test` 回放 | [`components.csv`](components.csv)、`inventory.json` | 清单完成；实现待 M1–M2 |
| TEST / CLI | v0.31 `examples` 98 文件/414 用例全过；master `dig/test` 176 文件过 + 4 预期失败；CLI 参数/退出码/样本实测 | `test_baseline.json/.csv`、`test_baseline_dig_test.json/.csv`、`test_run_baseline.py`、[`test-corpus.md`](test-corpus.md)、[`cli.md`](cli.md) | 基线完成；解析器/执行器/CLI 待 M1 末–M2 |
| SIM / EDIT / PERIPH / ANALYSE / FSM / HDL / EXT | 245 个 Java 测试类与 `src/test/resources` 资源（390 `.dig`、`testGAL` 等）；对等移植关键测试用例；外部工具（GHDL/iverilog）可选安装 | `api_docs.txt`、`pkg_tree.txt`、`inventory.json`；feature-audit 各条"源码依据" | 审计完成；测试移植随各里程碑 |
| M1 切片 1–3（2026-12-22） | `cargo test --workspace` 45 测试；`.dig` 无损往返 717 文件；v0.31 `examples` `CLI test` **86/98** 通过（带参考 lib；无 lib 82/98）；CLI 参数怪癖与 E/F 值表与 v0.31 jar 抽查一致；子电路 CUSTOM/LAYOUT/DIL/默认形状与扁平化、开关网络/单向 FET/稳态短路检查与 Java 语义对拍 | `crates/digital-{core,formats,components,cli}`、`crates/digital-components/src/switch_net.rs`、`crates/digital-formats/tests/corpus_roundtrip.rs`、`scripts/check_cli_examples.py`、`docs/parity/tools/m1_cli_progress.json` | 切片进行中（剩余 12 文件=Generic 9 + 处理器元件 `Mul` 等 2 + `CrazySmallCPU` 4 行输出不符，见 `m1_cli_progress.json` 与 `PROJECT.md` §9.2） |
| M1 切片 4b（2026-12-23） | Generic 电路解析 + HGS 解释器（`e0743d7`）：`digital-hgs` 58 测试、`generic.rs`/`keys.rs`、builder/CLI 接入；v0.31 `examples` `CLI test` **98/98** 全过，`cargo test --workspace` 111 过 | `crates/digital-hgs/`、`crates/digital-components/src/{generic,keys,builder}.rs`、`crates/digital-cli/src/lib.rs`、`docs/parity/tools/m1_cli_progress.json` | 第一套基线完成；下一步 `dig/test` 第二套基线、`svg/stats/run` 与 GUI/超越项 |
| M1 切片 4a（2026-12-23） | 处理器元件 `Mul`/`Neg`/`Reset`/`RAMSinglePort`/`GraphicCard`、`valueIsProbe` 探针、`init`/`memory`/`program` 测试初始化（`49a4e12`）；v0.31 `examples` `CLI test` **88/98**（带参考 lib） | `crates/digital-components/src/{elements,pins}.rs`、`crates/digital-core/src/{model,testing_executor}.rs`、`docs/parity/tools/m1_cli_progress.json` | 剩余 10 个全部为 Generic 电路解析；下一步接入 `digital-hgs` + `generic.rs` |
| M1 切片 3 修复（2026-12-23） | `cargo test --workspace` 47 测试（+2 ROM 覆盖）；v0.31 `examples` `CLI test` **87/98** 通过（带参考 lib；无 lib 83/98）；`74xx/CrazySmallCPU.dig` 通过，与 oracle `unnamed: passed` 一致 | `crates/digital-components/src/builder.rs`（`romContent`：`storedRoms` + `romList/roms` 内嵌/外链 hex）、`docs/parity/tools/m1_cli_progress.json` | 切片进行中（剩余 11 文件=Generic 9 + 处理器元件 `Mul` 等 2，见 `m1_cli_progress.json` 与 `PROJECT.md` §9.2） |
| GUI / I18N | 原版菜单/对话框/快捷键/鼠标交互逐项映射；四主题令牌对比度校验；24 张视觉稿；中文优先 + 7 语言键清单 | [`shortcuts.md`](shortcuts.md)、[`feature-audit.md`](feature-audit.md) §12–13、`docs/design/tokens.json`、`scripts/gen_tokens.py`、`docs/design/mockups/shots/`（24 PNG） | 设计与审计完成；G1 设计系统基础（`digital-ui` 令牌/主题/191 键 i18n/配置 + `digital-scene` 占位，`6c9c237`）已落地；GUI 主链路待 G2–G5 |
| M1 GUI G1（2026-12-24） | `cargo test -p digital-ui` 10/10；`check_i18n.py` 191 键中英齐备；`fmt`/`clippy -p digital-ui -p digital-scene --all-targets -- -D warnings`/`check_docs.py`/`gen_tokens.py --check` 通过 | `crates/digital-ui/`、`crates/digital-scene/`、`scripts/check_i18n.py`、`docs/parity/tools/m1_gui_progress.json` | 设计系统基础落地；`crates/app` 仍为旧 spike，G2–G6 待做（见 `PROJECT.md` §9.5） |
| UI 重做（2026-12-24，`ba00724`） | 八主题两族（清透·晨/夜、毛玻璃·昼/夜 + 经典墨线/石墨/蓝图/荧光）、玻璃皮肤外壳、交互动效；`cargo test --workspace` 575 通过；`check_i18n.py` 222 新 UI 键 / 1634 语言键、`check_lang.py` 7 语言 zh 100%、`gen_tokens.py --check` 通过；真机截图确认四现代主题/标题栏/工具栏/面板/画布/菜单/设置/快捷键/关于/命令面板/主题下拉持久化 | `docs/design/tokens.json`、`crates/app/src/{app,skin,dialogs,canvas,commands,main,theme_map,document}.rs`、`crates/digital-ui/`、`E:/digital-rs-target/shot_*.png` | 现代 UI 外壳落地；`digital-ui::views` 视图组件待接线（见 `PROJECT.md` §9.5） |
| M2–M4 并行补齐（2026-12-24，`8f968ef`…`98e89d5`） | core 波形记录器/数据表/噪声振荡诊断/文本格式化；components 引脚几何 + 外设模型 + WASM 插件宿主；FSM 模型/`.fsm`/表达式/QM/优化器/编辑器/SVG；analysis 真值表/表达式/QMC；HDL VHDL/Verilog/testbench/HGS 模板/工具链；CLI ROM 导入/PNG/ZIP/表格导出/并行测试/`--lang`；打包/CI/基准/原子保存测试；`cargo test --workspace` 575 通过；examples 98/98、dig/test 退出码 180/180 无回归 | `crates/digital-{core,scene,components,plugin-host,fsm,analysis,hdl,hgs,formats,cli}/`、`packaging/`、`scripts/{package.ps1,bench.py}`、`.github/workflows/ci.yml`、`crates/app/tests/atomic_save.rs` | 功能模块落地；视图接线/外设接入/剩余 ANALYSE 项见 `PROJECT.md` §9.5 |
| Windows 打包（2026-12-24，`98e89d5`） | `scripts/package.ps1 -GuiSmoke` exit 0：release 2m16s → rcedit → 便携 zip 7.11 MB（340 项）→ NSIS 4.83 MB → 冒烟 CLI passed + GUI 存活 4s；release `CLI test -circ FullAdder.dig` → `unnamed: passed` exit 0；版本资源 0.1.0.0 | `dist/Digital-RS-0.1.0-setup.exe`、`dist/Digital-RS-0.1.0-portable-win64.zip`、`packaging/`、`scripts/package.ps1` | Windows 安装包/便携 zip 可交付；CI 未在 GitHub 实跑 |
| PLAT | Windows 干净机安装/卸载/便携运行冒烟；CI（Windows 任务）出包；release 无控制台；文件关联可选；macOS/Linux 暂缓（用户 2026-12-22） | `.github/workflows/ci.yml`、`scripts/dev.ps1`、`scripts/fetch-fxc.ps1`、`scripts/render-mockups.ps1`、`scripts/gen_tokens.py` | CI 草稿未验证；origin 已配 `github.com/zsf0201/digital-rs`（Q10 已提供）；M1 起持续 |

## 5. 当前完成度快照（2026-12-22 · M0）

| 资产 | 状态 | 位置 |
|---|---|---|
| 仓库/许可证/构建脚本/README | 完成 | `C:\digital-rs`（`main`，已提交 `f5499a1`、`1ad127b`） |
| GPUI 0.3 spike（`digital-rs` 二进制可构建，`cargo test --workspace` 通过） | 完成（仅 spike；IME/对话框/剪贴板/60 fps 等真实环境验收**未做**） | `crates/app`、`crates/scene` |
| 四主题令牌 + 对比度校验 | 完成 | `docs/design/tokens.json`、`tokens.css`、`scripts/gen_tokens.py` |
| 24 张 HTML 视觉稿（4 主题 × 6 屏幕） | 完成并已目检 | `docs/design/mockups/shots/`、`design-brief.md` |
| 功能审计（146 ID / 14 域） | 完成（配套修订见 `test-corpus.md`） | `docs/parity/feature-audit.md` |
| 元件清单（241 行） | 完成（重新生成校验通过） | `docs/parity/components.csv` |
| 快捷键/鼠标契约 | 完成 | `docs/parity/shortcuts.md` |
| CLI 契约 + 实跑样本 | 完成 | `docs/parity/cli.md` |
| 测试语料 + 向量语言规范 + 基线 | 完成 | `docs/parity/test-corpus.md`、`tools/test_baseline*.json/.csv` |
| 对等矩阵（本文件）与 parity 索引 | 完成 | `docs/parity/parity-matrix.md`、`docs/parity/README.md` |
| 项目交接/进度总文档 | 完成（每次任务后更新） | `docs/PROJECT.md` |
| 原版缺陷研究与超越清单（SUP-01…18、D-01…D-04） | 完成，待评审（D-01…D-04 待确认；验收数值为目标值） | `docs/design/surpass.md` |
| 产品功能实现（146 ID） | **0 / 146 已验收**；M1 切片 1–5（core/formats/hgs/components/cli + 元件包/Generic+HGS + `CLI test` examples 98/98 与 dig/test 180/180 退出码对齐）、CLI `svg`/`stats`/`run`（`a1da6f5`）、UI 重做（八主题两族 + 玻璃皮肤 + 动效，`ba00724`）、M2–M4 并行补齐（core 波形/数据表/诊断、外设 + WASM 插件宿主、FSM、analysis 核心、HDL/HGS、CLI 导入导出/并行测试，`8f968ef`…`c53726b`）、Windows 打包（`98e89d5`）已完成；`cargo test --workspace` 575 通过；视图接线/外设接入/剩余 ANALYSE 项待做 | `crates/digital-*`（见 §4 2026-12-22/23/24 行）、`docs/PROJECT.md` §9.5 |
| 新 UI 截图与安装包（2026-12-24） | 四现代主题 + 设置/快捷键/关于/命令面板/主题下拉截图已真机验证；`dist/Digital-RS-0.1.0-setup.exe`（4.83 MB）与 `portable-win64.zip`（7.11 MB）已生成并冒烟通过 | `E:/digital-rs-target/shot_*.png`、`dist/`（gitignore） |

## 6. 维护约定

1. **ID 稳定**：`feature-audit.md` 的 146 个 ID 不改号；新增能力追加新 ID 或子项（如 `TEST-01a`），同步更新本矩阵与 `components.csv`（若是元件）。
2. **状态更新**：实现某 ID → 本文件 §1 对应行状态改为 `进行中/已实现（待验收）`；通过 §4 的证据 → 改为 `已验收`，并在 `docs/PROJECT.md` 进度日志记一行（日期、ID、提交号、证据）。
3. **偏差控制**：任何新的功能性偏差必须先登记到 §3（编号 `DEVIATION-02…`）并经用户确认；呈现层/工程层差异只记入"非偏差"清单。
4. **基线变更**：升级参考基线（目前 master `d4f2825`）时更新 `feature-audit.md` §16 与 `docs/PROJECT.md` 基线栏，并重跑 `test_scan_corpus.py` / `test_run_baseline.py` 刷新基线。
5. **文档联动**：修改 `cli.md` 影响退出码/输出则同步 `test-corpus.md` §2/§5；修改设计令牌则重新运行 `python scripts/gen_tokens.py` 与 `scripts/render-mockups.ps1`。
6. **SUP 维护**：`SUP-01…` 编号稳定、只追加不改号；每个 SUP 开始实现前先落对应差分/黄金测试；M4 实测后把结果回填 `surpass.md` §3/§4 与 `PROJECT.md` §9，未达标项必须记录实测值与原因，不得静默删除。
| M1 切片 5（2026-12-23） | 第二批 14 个元件 + `switchActsAsInput` + `_out` 回读 + `loadHex`/`loadFile` + `FileLocator` 回退 + init 错误监听时序（`6fe1b2d`）；`dig/test` 180 带测试文件退出码 **180/180** 与 Java 一致（4 预期失败全对齐）、36 无测试文件 exit 1；examples **98/98** 无回归；126 测试过 | `crates/digital-components/`、`crates/digital-core/src/{model,testing_executor}.rs`、`crates/digital-hgs/src/eval.rs`、`docs/parity/tools/m1_dig_test_progress.json` | 两套测试语料基线完成；下一步 CLI `svg/stats/run`、GUI 与 M2+ |
| CLI 子命令（2026-12-23，`a1da6f5`） | `svg`/`stats`/`run` 真实实现：`svg` combinatorial **33/34** 精确（差 `MultiplyTest.dig` 的 Seven-Seg-Hex）、11 个开关 × 3 电路 **30/30**、默认输出名/写错误文案一致；`stats` 189 示例 **169 精确**、19 未支持元件、1 同错误、**0 差异**、`-csv` 2/2；`run` **6/6**（时钟错误/超时行为）；`cargo test --workspace` 126、examples 98/98、dig/test 180/180 无回归 | `crates/digital-cli/src/{svg.rs,svg_metrics.rs,lib.rs}`、`crates/digital-core/src/model.rs`、`crates/digital-components/src/{elements,builder,lib}.rs`、`scripts/check_cli_commands.py`、`docs/parity/tools/m1_cli_commands_progress.json` | CLI 四子命令全部落地；剩余 SVG 形状长尾（Seven-Seg/DIL/LAYOUT/Counter 等）与 Rust 黄金测试；下一步 M1 GUI 主链路 |
| 视图接线 + S11–S16（2026-12-25，`43600da`…`47d7c0d`） | 8 个视图控制器（`fsm_view`/`hdl_view`/`truth_view`/`data_view`/`attr_view`/`plugin_view`/`help_view`/`wave_view`，60 单测）接入 `app.rs` 外壳；Tests 视图真实运行（`TestResult::row_results`）；仿真波形记录驱动 `WaveView`；远程控制/检查更新接入；S11 analysis（真值表分析/依赖/统计/电路生成/GAL/ATF，75 测试）；S12 SVG 图元长尾（`svg` 34/34、`stats` 177/189、`run` 6/6，全语料 114/123）；S13 外设接入 `.dig` 构建（80 测试）；S14 config 可靠性 + remote 幂等关闭（160 测试）；`cargo test --workspace` **753 通过 / 0 失败**；examples 98/98、dig/test 退出码 180/180 无回归；真机截图 Tests/Waveform/工具菜单/命令面板 | `crates/app/src/{app,commands,simulation,lib}.rs`、`crates/app/src/*_view.rs`、`crates/digital-analysis/src/{analyser,dependency,stats,builder/*}.rs`、`crates/digital-cli/src/{svg,svg_metrics}.rs`、`crates/digital-components/src/{elements,peripherals}.rs`、`crates/digital-ui/src/{config,remote,i18n,lib}.rs`、`docs/parity/tools/m1_cli_commands_progress.json`、`E:/digital-rs-target/shot_{tests_view2,truth_view_full,tools_menu,palette_test}.png` | 视图接线完成；7 个覆盖层未逐一真机验证，外设 handle 未暴露给 GUI，剩余 ANALYSE 项与真实 Windows 验收待做（见 `PROJECT.md` §9.6） |
| 第四轮 S17–S23 + 外壳接线（2026-12-25，`4fbbc63`…`2f872d0`） | S17 表达式/真值表增强（`ExprView`、`TruthView` 输入上限 10/撤销重做/增删输入输出/多格式导出/所有解/行为测试/`.tru`+CSV 打开保存）；S18 外设运行时句柄/Probe 行/`PeriphView`；S19 视图细节打磨（FSM 缩放拖动运行高亮、TextInput 搜索、波形缩放平移光标、数据编辑器撤销重做、属性/HDL 键盘导航）；S20 测试编辑器/目录测试运行器；S21 查找替换/视图收藏/锁定模式；S22 自定义图形/通用参数/教程；S23 `hdl_parity` 17 项（GHDL 6.0.0/iverilog 12.0 真实编译仿真 5 电路）、`update.rs` http→https 修复与 19 测试、`bench.py` 扩展与 `surpass.md` §7 实测、`sup01_throughput`；主代理实现 RS_FF/RS_FF_AS/BitCount/Seven-Seg/Seven-Seg-Hex/SixteenSeg/LightBulb/AsyncSeq 并接线全部新视图（命令面板按组最高分排序、F1/F4–F9/F11、Ctrl+0..9 收藏、关闭确认、多窗口、演示模式、锁定、拖放、外设刷新）；`cargo test --workspace` **944 通过 / 0 失败**（3 ignored）；examples 98/98、dig/test 退出码 180/180；`check_cli_commands`：svg 34/34、开关 30/30、stats **188/189 精确**（0 未支持、1 同错误、0 差异）、run 6/6；便携版 zip 重新打包并冒烟 | `crates/app/src/*_view.rs` 等 9 个新视图、`crates/app/src/{app,commands,palette_state,shortcuts,simulation,document,canvas,library}.rs`、`crates/digital-analysis/src/{expression/*,truth_table.rs}`、`crates/digital-components/src/{elements,peripherals,pins}.rs`、`crates/digital-hdl/{src/*,tests/hdl_parity.rs,tests/data/**}`、`crates/digital-ui/src/{i18n,update,lib,remote}.rs`、`crates/digital-ui/src/views/*`、`scripts/bench.py`、`docs/design/surpass.md`、`docs/parity/tools/m1_cli_commands_progress.json` | 9 个新视图与 7 个覆盖层未逐一真机验证；外设视图未真机点击；GUI 更新检查未真机验证；剩余 ANALYSE 卡诺图/速度测试；HDL 泛型导出 14 文件已知缺口（见 `PROJECT.md` §9.7） |
