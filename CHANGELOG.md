# 变更日志（Changelog）

本项目遵循 [语义化版本](https://semver.org/lang/zh-CN/)。格式参考 Keep a Changelog。

## [0.1.0] — 2026-12-26

首个 Windows 便携版 / 安装包发布。Digital-RS 是 Digital（Helmut Neemann，GPL-3.0）的 Rust + GPUI 原生重写，覆盖 146 个对等 ID 中的 144 个（PLAT-02 macOS / PLAT-03 Linux 按用户决定暂缓）。

### 新增

- **文件与格式**：无损 `.dig` 读写（717 语料往返）、`.fsm` / `.tru` 往返、ROM 导入（Logisim HEX / Intel HEX / bin）、SVG / PNG / GIF / ZIP 导出、最近文件、窗口与对话框位置记忆、`.fsm` / `.tru` / `experimental` 启动参数、自定义库路径、电路属性对话框、文件关联（`.dig` / `.fsm` / `.tru`）。
- **原理图编辑器**：撤销/重做、锁定、系统剪贴板、导线直角/对角/拐弯/拆分/合并/端点拖动、元件树双击/拖放/`L` 重复、吸管两击、画布滚动条、属性类型化 + 元件帮助、编号/标签工具、测量排序、IEEE/DIN 符号切换、框选方向、自动连线、ItemPicker、粘贴为新窗口、隧道重命名联动、子电路打开、移动交换元件、MINIMIZED 形状 + SVG 导入。
- **仿真内核**：事件驱动内核、微步/断点（B/G/V/F7）、实时时钟 GUI 线程、F6 数据表、测量图、GlobalValues / maxStepCount / recoverFromOscillation、Stop / Data / ScopeTrigger 元件、P 烧录与 restoreAllFuses、速度测试与统计。
- **元件库**：109 个内置元件 + 132 个库电路、WASM 插件宿主与官方示例插件（and-gate / counter）、元件帮助（241 条）、左侧元件库「图标 + 中文名 + 英文短名」。
- **外设**：Terminal / Keyboard / VGA / GraphicCard / LedMatrix / Telnet / MIDI（Windows winmm 真实后端 + 静默回退）/ RotEncoder / StepperMotor、Probe 窗口、外设位置持久化。
- **测试框架**：向量语言解析与执行、F8 运行测试、F11 目录测试、测试编辑器、结果行恢复电路状态、Transitions UI、向量/CSV 导出。
- **分析与综合**：真值表编辑器（新建组合/时序/双向表、重排、卡诺图）、Quine-McCluskey、表达式生成/输入、由表生成电路、JK 方程生成与优化、GAL16v8/22v10 JEDEC/CUPL、ATF150x CUPL/CHN/PL/TT2 + 外部 fitter 对话框 + ATMISP 启动、依赖/环路/最长路径分析、统计对话框。
- **状态机**：FSM 编辑器（新建/打开/保存/另存/导出 SVG/缩放/平移/帮助/拖动模式/撤销重做/运行高亮/Probe `.fsm`）、迁移表、计数器生成（含 oneBitPerState）、状态编号优化对话框。
- **HDL 与外部工具**：VHDL/Verilog 导出（125/125 语料）、HGS 脚本引擎、External / ExternalFile 协同仿真（GHDL / iverilog）、工具链菜单注入、CLI 7 语言。
- **命令行**：`test` / `svg` / `stats` / `run` 与 Java 对拍（examples 98/98、dig/test 180/180、svg 34/34、stats 188/189、run 6/6）。
- **GUI 外壳**：8 主题、命令面板、设置（5 页签）、快捷键、多窗口、拖放、关闭确认、演示模式、锁定、远程控制、更新检查、帮助中心、教程、进度/错误/崩溃日志、悬停提示、macMouse、字体缩放 100–200%。
- **平台与发布**：Windows 便携 zip 与 NSIS 按用户安装包（含 examples / lib / docu）、GitHub Actions CI（fmt / clippy / docs / i18n / test / release / package）、发布脚本与变更日志。

### 已知限制

- 仅 Windows（macOS / Linux 暂缓）。
- Java 元件 jar 不再加载，由 WASM 插件 ABI 取代（唯一有意偏差）。
- 部分 ID 仍为「已实现（待验收）」，需真机/用户验收确认。
