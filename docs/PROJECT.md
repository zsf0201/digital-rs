# Digital-RS 项目交接与进度总文档（PROJECT）

> **这是整个项目的单一事实来源（Single Source of Truth）与交接手册。**
> 每完成一个任务（文档、设计、代码、构建、验收），**必须**在 §9「进度日志」加一行，并同步更新受影响的小节与 [`parity/parity-matrix.md`](parity/parity-matrix.md) 的状态列。
> 目的：即使当前会话额度耗尽、换任何编辑/模型接手，只读本文档 + `parity/` + `design/` 就能无损继续。
>
> 最后更新：**2026-12-24** · 当前阶段：**M1 进行中（M0 已完成；无头内核/格式/元件/CLI 全部落地并对拍：`CLI test` v0.31 `examples` 98/98、master `dig/test` 退出码 180/180，`svg`/`stats`/`run` 已对拍；第二轮 M1 GUI 主链路已启动，仅完成 G1 设计系统基础 `digital-ui`（四主题令牌/Theme/i18n/config）+ `digital-scene` 占位，GUI 外壳/画布/编辑/命令面板尚未开始）** · 平台范围：**仅 Windows**（用户 2026-12-22 确认；macOS/Linux 暂缓）· 仓库：`C:\digital-rs`（`main`，`origin` = `github.com/zsf0201/digital-rs`）

## 目录

1. [文档目的与维护规则](#1-文档目的与维护规则)
2. [项目背景与目标](#2-项目背景与目标)
3. [需求清单](#3-需求清单)
4. [硬性约束与边界](#4-硬性约束与边界)
5. [关键决策记录（ADR 摘要）](#5-关键决策记录adr-摘要)
6. [架构蓝图](#6-架构蓝图)
7. [里程碑与工作流](#7-里程碑与工作流)
8. [环境与工具链](#8-环境与工具链)
9. [当前进度与验证状态](#9-当前进度与验证状态)
10. [关键事实与记忆（含坑）](#10-关键事实与记忆含坑)
11. [开放问题（待用户确认）](#11-开放问题待用户确认)
12. [接手手册：如何继续](#12-接手手册如何继续)
13. [文件地图与术语表](#13-文件地图与术语表)

---

## 1. 文档目的与维护规则

**为什么有这份文档**：用户可能因 OpenCode 额度耗尽而把项目交给其他编辑/模型继续；接手者没有本会话的记忆。本文档承担"背景 + 需求 + 约束 + 决策 + 记忆 + 进度"的全部交接职责，并给出可直接粘贴的续作提示词（§12.4）。

**维护纪律（每次任务完成后执行）**：

1. 在 §9.1「进度日志」表格**追加一行**：日期、任务摘要、产出文件、提交哈希（若已提交）、验证结果。
2. 若任务的产出改变了状态：更新 [`parity/parity-matrix.md`](parity/parity-matrix.md) §1 状态列（及 §4 证据、§5 快照）。
3. 若有新决策：追加到 §5；若有新偏差：登记到 parity-matrix §3（编号 `DEVIATION-02…`）并在此处提及。
4. 若遇到新的环境坑/事实：追加到 §10。
5. 更新文首"最后更新"日期与"当前阶段"。
6. 运行 `python scripts/check_docs.py`（表格列数、相对链接、ID 引用），通过后再提交；提交信息**必须使用中文描述**（可保留 `feat(...):` / `docs(...):` 等约定式前缀，摘要与正文均用中文；用户 2026-12-23 要求）。
7. **不要删除或改写历史日志行**（除非修正事实并注明原因）；不要改 `feature-audit.md` 的 ID 编号。

**阅读顺序**：本文档 → [`parity/README.md`](parity/README.md) → [`parity/parity-matrix.md`](parity/parity-matrix.md) → 按任务读 `feature-audit.md` 对应域 → 对应专项文档（`shortcuts.md` / `cli.md` / `test-corpus.md` / `components.csv`）→ [`design/design-brief.md`](design/design-brief.md) → [`design/surpass.md`](design/surpass.md)（原版缺陷研究与超越清单）。

## 2. 项目背景与目标

- **原版**：Helmut Neemann 的 **Digital**（Java + Swing 的逻辑电路设计与仿真器，GPL-3.0）。功能极多：原理图编辑与仿真、109 个内置元件、126 个库电路（74xx、EPROM、SRAM 等）、测试向量语言与测试运行器、数据图/示波器、真值表/Quine-McCluskey/卡诺图/电路生成、FSM 编辑器与状态机综合、VHDL/Verilog 导出与协同仿真、GAL/ATF150x PLD 导出、ROM/RAM 导入导出、命令行 `test/svg/stats/run`、7 种语言、丰富的快捷键与对话框。
- **参考版本**：master `d4f2825`（2026-11-20，只读源码树 `D:\digital-ref\Digital`）为功能依据；v0.31 发行包（`D:\digital-ref\Digital-v0.31\Digital`，`Digital.jar` + `examples/` + `lib/` + `docu/`）为行为 oracle 与示例库。两者对比：v0.31→master 无新增功能类，132 个库 `.dig` 逐字节一致（见 feature-audit §16），因此 v0.31 实跑结果对 master 目标有效。
- **目标**：用 **Rust** 完整重写为**纯原生 GPUI 0.3 桌面应用**（不使用 WebView、不依赖 JVM/Swing），界面全面重设计为现代桌面工具风格，提供四套主题；**功能对等——用户要求"一个功能不落"**（146 个审计 ID 全覆盖）；**平台范围：仅 Windows**（用户 2026-12-22 决定"先只做 Windows"；macOS/Linux 打包与 CI 暂缓，待用户后续指示再恢复，不算功能缺失）；**并在此基础上深入研究原版实现缺点，用 Rust/GPUI 换方式做到体验、性能、可靠性上的超越**（用户 2026-12-22 新指示，见 [`design/surpass.md`](design/surpass.md)）。
- **唯一有意功能性偏差**：原版 Java 元件 jar 扩展机制 → **WASM 插件 ABI**（沙箱化，由 `digital-plugin-host` 承载；`DEVIATION-01`）。除此之外不允许功能缺失。
- **功能下限，体验上限**：用户 2026-12-22 指示"关于功能上一个不落下的问题，你不用无脑的全部保持一样，你还需要深入研究原版 digital 的一些功能和实现方式有没有缺点，现在用 rust gpui 等能换一种方式能完全超越的"。146 个审计 ID 与 `.dig`/测试向量/CLI 的可观察语义是**对等下限（冻结）**；[`design/surpass.md`](design/surpass.md) 的 SUP-01…SUP-18 是**体验上限**与 M4 附加验收目标；任何改变旧可观察结果的条目须登记为偏差并经用户确认（当前候选 D-01…D-04）。
- **许可**：GPL-3.0（与原版兼容；保留 NOTICE 与原作者致谢）。
  - **当前阶段**：M0 已完成（审计/设计/超越清单，用户已答复平台范围与文档格式）；**M1 已按 §12.2 顺序启动**，垂直切片 1（`.dig` 读取/往返 → 网表 → 基础门/IO 仿真 → 测试向量解析执行 → 无窗口 `CLI test`）已落地，见 §9.1 最后一行与 §9.2。

## 3. 需求清单

### 3.1 功能需求（全部来自用户原始需求 + 审计）

| # | 需求 | 验收口径 / 位置 |
|---|---|---|
| R1 | **功能全对等（一个功能不落）**：文件格式、编辑器、仿真内核、全部元件/库电路、外设、测试、分析综合、FSM、HDL、外部工具、CLI、GUI、i18n、平台 | `parity/feature-audit.md` 146 个 ID；`parity/parity-matrix.md` §1/§2；对等口径见 §0 |
| R2 | `.dig` 双向兼容：能打开全部 727 个语料 `.dig`，写出的文件可被原版打开且往返不丢信息（未知属性保留） | FILE-01/02；feature-audit §1；`parity/components.csv` |
| R3 | 测试与 CLI 行为对等：测试结论/失败行/退出码/stdout 协议一致 | `cli.md`、`test-corpus.md`、TEST-01…08、CLI-01…06 |
| R4 | 四套主题：**墨线 Inkline**、**石墨 Graphite**、**蓝图 Blueprint**、**荧光 Phosphor**；令牌化、即时切换、持久化、对比度校验通过 | `design/design-brief.md` §2、`design/tokens.json`、I18N-04 |
| R5 | UI 重设计："仪器，而不是仪表盘"——平面不透明面板、1px 细线、圆角 2–8px、每主题一个强调色、等宽只给数据、文字 ≥12px、无渐变文字/玻璃拟态/霓虹光晕/KPI 卡片墙 | `design/design-brief.md` §1、§2、§6、§11 |
| R6 | 新界面要素：`Ctrl+K` 命令面板、统一设置对话框 `Ctrl+,`（新增快捷键）、标题栏主题切换器、`[原理图 \| 波形 \| 测试]` 中心视图分段（FSM 用 `[状态机 \| HDL 代码]`）、状态栏、Toast、WASM 插件管理器、中文优先 i18n | design brief §4、§8、§10；`shortcuts.md` §8 |
| R7 | 原版全部快捷键与鼠标手势可用；新快捷键只增补不冲突；IME 文本输入统一组件 | `shortcuts.md`；design brief §9；M4 真机验收 |
| R8 | **Windows 打包与发布**：NSIS 按用户安装包（无需管理员）+ 便携 zip；release 不弹控制台（`windows_subsystem`）；GitHub Actions CI 仅 Windows 任务。~~随后 macOS/Linux 出包~~ → **暂缓**（用户 2026-12-22："先只做 Windows"；PLAT-02/03 暂缓，恢复时按 feature-audit 验收要点补） | PLAT-01/04/05/06/07；`.github/workflows/ci.yml` |
| R9 | 设计先行：先令牌/视觉稿、后 GPUI 实现；实现中禁止在视图里写裸色值/魔法数 | design brief §3；`scripts/gen_tokens.py --check` |
| R10 | 文档先行：审计/契约/交接文档齐全、每任务更新 | 本文档 §1；`parity/README.md` |
| R11 | **超越原版**（用户 2026-12-22 新要求）：针对原版实现缺陷，在性能、可靠性、可观测性、可用性、扩展性上换方式超越；不破坏旧协议（`.dig`/CLI/测试语义/旧快捷键） | `design/surpass.md` SUP-01…SUP-18 与验收目标；M4 同机实测回填；改变旧行为的候选 D-01…D-04 待用户确认 |

### 3.2 非功能需求（NFR）

- **性能**：5000 元件 / 5000 导线在真实显示器上 60 fps（M0 spike 未实测，M4 必须实测）；首个窗口 260 ms 内可交互；主题切换 260 ms 不重排/不闪白；大表/长测试可接受（测试基线见 `test-corpus.md` §2）。
- **可访问性**：对比度（正文 ≥4.5:1，控件边界 ≥3:1，`gen_tokens.py` 校验）；不依赖颜色单独传信息；全键盘可达 + 焦点环；点击目标 ≥24×24；200% 缩放不重叠；遵循系统"减少动效"；最小字号 12px。
- **健壮性**：配置文件损坏可恢复；外部工具（GHDL/iverilog/fitter）缺失时给可操作错误；插件沙箱隔离、ABI 校验、可终止。
- **可移植**：**当前仅 Windows 10/11 x64**（用户 2026-12-22）。macOS/Linux 交付暂缓；代码侧仍保持跨平台边界（配置目录、路径、快捷键平台抽象，不写死 Windows 专属逻辑到核心 crate），便于日后恢复。

### 3.3 交付物状态

| 交付物 | 状态 | 位置 |
|---|---|---|
| 可构建的 Rust 工作区 + GPUI spike | 完成（仅 spike） | `Cargo.toml`、`crates/scene`、`crates/app` |
| 四主题令牌 + 生成/校验脚本 | 完成 | `docs/design/tokens.json`、`tokens.css`、`scripts/gen_tokens.py` |
| 24 张视觉稿（4 主题 × 6 屏幕） | 完成并目检 | `docs/design/mockups/shots/`、`design-brief.md` |
| 对等审计 6 份文档 + 派生数据 | 完成 | `docs/parity/`（见 §13） |
| 交接/进度总文档（本文） | 完成，持续更新 | `docs/PROJECT.md` |
| 原版缺陷研究与超越清单（E01–E26、SUP-01…18、D-01…D-04、本机 oracle 基准） | 完成，待评审（D-01…D-04 待确认） | `docs/design/surpass.md` |
| M1 垂直切片 1–3（2026-12-22） | **进行中（部分落地）**：`digital-core`（值模型/事件驱动内核/总线与 burn 检测/Node 稳态检查/测试向量解析与执行器）、`digital-formats`（无损 XML DOM + `.dig` 视图 + XStream `reference=` 解析 + 库扫描）、`digital-components`（DIN 引脚几何、网表构建、基础门/IO/基础时序、**`.dig` 子电路扁平化与 CUSTOM/LAYOUT/DIL/默认 GenericShape 引脚几何**、**动态开关网络（NFET/PFET/FG/PFET/TransGate/Switch/Fuse）**、算术/多路/存储/驱动等元件）、`digital-cli`（Muxer 参数语义 + `CLI test` 输出/退出码 + `DIGITAL_RS_LIB`/exe 旁 `lib/` 追加库；`svg/stats/run` 仅参数与帮助，执行报未实现）、`crates/app` 在初始化 GPUI 前分流 `CLI`（CLI-06）。验证：`CLI test` 在 v0.31 `examples` 上 **86/98** 文件通过（带参考 `lib`；不带 lib 82/98）、无损 XML 往返覆盖参考树 717 个 `.dig` | `crates/digital-core`、`crates/digital-formats`、`crates/digital-components`、`crates/digital-cli`、`crates/app/src/main.rs`、`scripts/check_cli_examples.py`、`docs/parity/tools/m1_cli_progress.json` |
| M1–M4 产品实现（146 ID） | **0 / 146 已验收**；M1 切片进行中（见上行） | 待开始（§12.2） |

## 4. 硬性约束与边界

| 约束 | 内容 | 后果/注意 |
|---|---|---|
| 许可 | **GPL-3.0**（仓库 `LICENSE`、`NOTICE`；随包分发原版 `lib/`、`examples/` 时保留声明） | 不得引入不兼容许可证的代码/资产；`docu/*.pdf` 随包前需核对许可（Q8） |
| 唯一偏差 | Java 元件 jar → WASM 插件 ABI；其余"一个功能不落" | 新偏差必须登记并经用户确认 |
| 纯原生 UI | Rust + **GPUI 0.3**（`gpui`/`gpui_platform` 0.3.0），不用 WebView、Electron、Tauri、Swing 或 Java 运行时 | HTML 只用于 M0 视觉稿；产品 UI 全部 GPUI |
| 磁盘/路径 | Rust `target` 目录在 **`E:\digital-rs-target`**（`CARGO_TARGET_DIR`）；C: 盘仅约 10 GB 可用 | 所有 cargo 命令设置该环境变量；不要把构建产物放大到 C: |
| 平台范围 | **仅 Windows**（用户 2026-12-22："先只做 Windows"）。CI 仅保留 `windows-latest` 任务；NSIS + 便携 zip。macOS/Linux 打包、签名与 CI 暂缓（PLAT-02/03 暂缓，非偏差） | 不要把时间花在非 Windows 产物上；核心/格式层保持跨平台可编译边界即可；恢复非 Windows 交付前先问用户 |
| 并行母体 | 最多 **3–5 个子代理**并行；模块边界清晰；阶段性合并（staged merges） | 子代理免费额度可能耗尽（M0 已遇到）；耗尽了就自己顺序做 |
| 设计先行 | 视觉稿/令牌先于 GPUI 实现；实现与视觉稿共用 `tokens.json` | 禁止在视图代码出现裸色值/魔法数；`python scripts/gen_tokens.py --check` 作 CI 门 |
| 反 AI-slop | 不用渐变文字、玻璃拟态、霓虹光晕、无意义 KPI 卡片墙、成排胶囊标签、彩色 emoji、>2 级投影、循环装饰动画 | 评审时逐条对照 design brief §1/§6/§11 |
| 中文优先 | 用户用中文沟通；界面文案中文为源语言、英文同步；文档中文（技术词英文） | 控制台输出需 UTF-8 处理（§8.5） |
| 参考树只读 | `D:\digital-ref\Digital` 与 `D:\digital-ref\Digital-v0.31\Digital` 只读 | 任何脚本不得改写参考树；输出写 `docs/parity/tools/` 或临时目录 |
| 禁止"修正"原版怪癖 | 对等优先：原版语义（含边界怪癖）必须保留，除非登记为偏差并经确认 | 例：Div 元件除数为 0 时按 1 处理；测试输出 64 位 mask 怪癖；CLI 位置参数覆盖怪癖（§10.3） |

## 5. 关键决策记录（ADR 摘要）

| 日期 | 决策 | 理由/状态 |
|---|---|---|
| 2026-12-20 | 工作区 `C:\digital-rs`；crate 划分：`digital-core`、`digital-components`、`digital-analysis`、`digital-fsm`、`digital-hdl`、`digital-formats`、`digital-scene`、`digital-ui`、`digital-cli`、`digital-app`、`digital-plugin-host`；保留现有 `crates/scene`（渲染基础，不承载业务语义）与 `crates/app`（当前二进制 `digital-rs`，M1 拆分） | 已批准；见 feature-audit §0 与 §6 |
| 2026-12-20 | UI 技术栈 **GPUI 0.3.0** + `gpui_platform` 0.3.0（Windows 主目标）；HLSL 着色器经 `fxc.exe`（`.tools/fxc/`，`GPUI_FXC_PATH`） | spike 已能构建运行；真实环境验收项见 §9.3 |
| 2026-12-20 | 工具链：Rust stable **GNU host** + `rsproxy` 镜像 + `rust-lld` 链接器 | `scripts/dev.ps1` 封装环境变量 |
| 2026-12-20 | 设计技能采用 Taste Skill 2.6（`design-taste-frontend` + `taste-copywriting`，commit `bada7b70…`）放 `.opencode/skills/` 并提交 | 供后续 UI 工作使用 |
| 2026-12-20 | 四主题等权；令牌单一来源 `docs/design/tokens.json` → `scripts/gen_tokens.py` → `tokens.css` + 对比度校验；JSON camelCase / CSS kebab-case / Rust snake_case | 已提交；全部对比度通过 |
| 2026-12-20 | 设计方向"仪器，而不是仪表盘"；字体 UI Segoe UI Variable Text / 显示 Bahnschrift / 等宽 Cascadia Mono；基准窗口 1440×900（最小 1120×720） | 见 design-brief §1–§7 |
| 2026-12-21 | Pencil MCP 无法连接 → 视觉稿改用 HTML/CSS + 无头 Chrome/Edge 渲染（`scripts/render-mockups.ps1` → 24 PNG） | 设计 brief §12；后续如 Pencil 可用不强制迁移 |
| 2026-12-21 | 视图模式：`[原理图 \| 波形 \| 测试]` 为同一文档三种整幅中央视图；FSM 文档用 `[状态机 \| HDL 代码]` | design-brief §4 |
| 2026-12-21 | 新设计增补：`Ctrl+K` 命令面板、`Ctrl+,` 设置（**原版无此快捷键**）、主题切换器、插件管理器、中文优先、系统减少动效 | `shortcuts.md` §8；M1 实现 |
| 2026-12-21 | 审计口径：以 master `d4f2825` 为功能依据、v0.31 jar 为 oracle；ID 稳定不改号（146 个，14 域）；文档中文、表格工具产物 UTF-8 | feature-audit §0；parity-matrix §6 |
| 2026-12-21 | 派生的原始数据与脚本提交进 `docs/parity/tools/`（可复跑）；临时源码摘录 `_ctx_*.txt` 等清理不入库 | 参考树可直接查；工具随时重跑 |
| 2026-12-22 | 新增 `docs/PROJECT.md` 作为交接/进度总文档；新增 `scripts/check_docs.py` 校验表格/链接/ID 引用 | 用户要求"每次任务后记录进度"；本文件 |
| 2026-12-22 | 修正 feature-audit GUI-05：原版设置仅菜单 Edit → Settings，无快捷键；`Ctrl+,` 属新增 | 与 `shortcuts.md` 一致 |
| 2026-12-22 | 测试向量语言以源码为准并完整成文（含 64 位 mask=0 怪癖、随机种子、`C` 三阶段、X 展开顺序、错误键） | `test-corpus.md` §4 |
| 2026-12-22 | **用户答复（对应评审消息第 5 问）**：平台范围"**先只做 Windows**"——macOS/Linux 打包、签名/公证与 CI 任务暂缓（原 Q7 关闭；PLAT-02/03 暂缓，非偏差）；CI 仅保留 `windows-latest`；核心/格式层仍保持跨平台边界 | 更新 `PROJECT.md` §2/§3/§4/§7/§9/§11、`parity-matrix.md` §0/§1/§2/§3/§4、`feature-audit.md` PLAT-02/03/04/Q7、`README.md` |
| 2026-12-22 | **用户答复（对应评审消息第 6 问）**：交接/进度文档位置与格式"**合适**"——保持 `docs/PROJECT.md` + `docs/parity/` + `docs/design/`，每次任务追加日志（原 Q11 关闭） | 同上，Q11 标记已确认 |
| 2026-12-22 | **用户新指示**：功能对等不等于无脑照搬；深入研究原版 Digital 实现缺点，用 Rust/GPUI 换方式完全超越。确立"功能下限（146 ID + 旧协议冻结）、体验上限（SUP-01…18）"双轨；新建 `docs/design/surpass.md`（26 条源码证据 E01–E26 + 本机实测基准 + 18 项 SUP 验收目标 + 4 项行为偏差候选 D-01…D-04） | 待用户确认 D-01…D-04；其余 SUP 为内部重实现（对拍为证）或默认关闭/纯增补；不阻塞 M1 以临时默认启动 |
| 2026-12-22 | **M1 启动（用户"继续接管完成任务"）**：先做垂直切片而非横向铺开；内核用 arena 信号/节点 + 两阶段微步（noise 模式逐节点 read+write，与原版 `doMicroStep` 一致）；`digital-formats` 先做无损 XML DOM（未知类型/属性保留）+ 解析 XStream `reference=`（语料中 rotation 引用）；`digital-cli` 复刻 `Muxer/BasicCommand` 参数怪癖与 `test` 文本协议；`CLI` 在 app 里先于 GPUI 初始化分流（CLI-06） | 代码 `crates/digital-{core,formats,components,cli}`；验证 42 个单元测试 + 25/98 示例 + 717 文件无损往返（§9.1） |
| 2026-12-23 | **用户要求：Git 提交信息用中文描述** | 本文件 §1 维护纪律第 6 条；日志表新行提交亦按此执行 |

## 6. 架构蓝图

### 6.1 工作区与 crate 职责（目标形态）

```text
C:\digital-rs
├─ Cargo.toml (workspace)
├─ crates/
│  ├─ scene/             现有：相机/绘制列表/裁剪/LOD（渲染基础，无业务语义；可演进为 digital-scene 的底层）
│  ├─ app/               现有：GPUI spike 二进制 digital-rs（main.rs + text_input.rs）；M1 拆分为模块/迁入 digital-app
│  ├─ digital-core/      值模型(每比特 0/1/X/Z)、事件驱动 Model/Node/Net、时钟/微步/断点、ErrorDetector、
│  │                     测试向量解析/执行器(testing 子模块)、内存模型(ROM/RAM/DataField)；不含 UI
│  ├─ digital-components/ 109 内置元件 + 74xx/存储/CPU 等（Rust 原生实现；元件属性键映射 Keys）
│  ├─ digital-formats/   .dig/.fsm/.tru XStream XML 读写（未知键保留）、ROM 导入(Logisim/Intel HEX/bin)、SVG/PNG/ZIP 导出
│  ├─ digital-analysis/  电路分析、真值表、Quine-McCluskey、表达式、卡诺图、电路生成(CircuitBuilder)、GAL/ATF、统计
│  ├─ digital-fsm/       .fsm 模型、ValueParser、TransitionTableCreator、Optimizer/Permute、Transitions
│  ├─ digital-hdl/       HDLModel、VHDL/Verilog 生成与 testbench、HGS 脚本、External/ExternalFile、工具链配置、CodePrinter
│  ├─ digital-scene/     图元/符号绘制、画布命中测试/选择/连线几何、SVG/PNG 渲染（与 scene 相机/裁剪协作）
│  ├─ digital-ui/        GPUI 视图（RootView、TitleBar、TabBar、Toolbar、面板、波形/测试/FSM/HDL 视图）、
│  │                     主题(Global)与令牌、图标、i18n、命令面板、设置/插件管理器对话框、TextInput(IME)
│  ├─ digital-cli/       无界面 CLI：test/svg/stats/run（stdout 协议、退出码、--lang/--help/--version）
│  ├─ digital-plugin-host/ WASM 插件宿主（WASI 预览 1 子集 + digital:element ABI 1 + plugin.toml 清单、能力声明、沙箱/超时）
│  └─ digital-app/       应用装配：窗口/多窗口、启动参数、配置/日志/最近文件、文件关联、打包入口（二进制 digital-rs）
├─ docs/                 PROJECT.md + design/ + parity/
├─ scripts/              dev.ps1, fetch-fxc.ps1, gen_tokens.py, render-mockups.ps1, check_docs.py, （待建）compare_cli.py
└─ .github/workflows/ci.yml（草稿）
```

> 现状：只有 `crates/scene`、`crates/app` 存在；其余 crate 为 M1 计划。`digital-cli` 需保证 CLI 路径**不初始化 GPUI/窗口**（可在 `digital-app` 中先判断 `CLI` 子命令再进入无界面分支，或由 `digital-cli` 独立二进制承载后由 `digital-rs` 转发）。M1 开始时先定 `digital-core` / `digital-formats` / 主题接口，再并行。

### 6.2 依赖方向（避免环）

```text
digital-formats ─┐
digital-components ─┼─> digital-core ─> digital-analysis / digital-fsm / digital-hdl
digital-scene ────┘         │
digital-ui ──> digital-app（装配）；digital-cli 仅依赖 core/formats/analysis 等无 UI crate
digital-plugin-host ──> digital-core（元件 ABI 适配）；被 digital-app/digital-ui 使用
```

- `crates/scene`（相机/绘制列表/裁剪/LOD）被 `digital-scene`/`digital-ui` 复用；不反向依赖业务语义。
- 视图只调用统一 `Action`（工具栏/菜单/快捷键/命令面板共用），不复制逻辑（design brief §9）。
- 主题 `Theme` 为 GPUI `Global`，从 `tokens.json`（`include_str!` + serde）加载；切换 = 替换全局 + `cx.refresh_windows()`；颜色过渡按 motion tokens 线性插值。
- 测试向量解析/执行器归属 `digital-core::testing`（纯逻辑，先于 UI），依赖 `Model`/`Signal`/`Clock`/`ObservableValue`；CLI 与 GUI 共用。

### 6.3 GPUI 视图树（M1 落地蓝图，摘自 design brief §9）

```text
RootView (theme: Theme, app: AppState)
├─ TitleBar            brand · menus · doc title · theme switcher · window controls
├─ TabBar              document tabs + add
├─ Toolbar             file/edit · tools · sim transport · view seg · zoom
├─ Workspace (flex row)
│  ├─ LeftPanel       (256, collapsible)  Library | FsmList
│  ├─ CenterView      (flex-1)            Schematic | Waveform | Tests | FsmGraph | HdlCode
│  ├─ RightPanel      (296, collapsible)  Inspector (context by selection/view)
│  └─ Canvas overlays sheet label · zoom pill · fsm pill (screen space, not affected by zoom)
├─ StatusBar
└─ OverlayLayer (deferred)  menus · dropdowns · command palette · dialogs · toasts · tooltips
```

### 6.4 数据流（关键路径）

1. **打开 `.dig`**：`digital-formats` 读取 XStream XML（未知键保留）→ `Circuit` 模型 → `digital-components`/库解析（`lib/` 目录 + 泛型解析）→ `digital-scene` 布局/绘制 → `digital-ui` 画布显示。
2. **仿真**：`ModelCreator` 建模型（网络/隧道/总线合并、驱动/高阻/短路检测）→ `Model.init()` → 交互 `doStep`/微步/时钟/实时时钟 → `ObservableValue` 观察者驱动画布高亮、波形/数据图、测试表。
3. **测试**：`Testcase` 文本 → 解析/发射行 → `TestExecutor` 逐行写输入/走时钟/比较 → `TestResult` 值表（GUI 测试视图 / CLI 输出）。
4. **CLI**：`digital-rs CLI test|svg|stats|run …` 走无界面分支，复用与 GUI 相同的 formats/core 实现。
5. **插件**：`.wasm` + `plugin.toml` → 宿主校验 ABI/能力 → 注册到元件树"自定义 (WASM)" → 仿真调用经沙箱适配为 `digital-core` 元件。

## 7. 里程碑与工作流

### 7.1 里程碑

| 里程碑 | 周次 | 主题 | 出口条件（详见 `parity-matrix.md` §2） | 状态 |
|---|---|---|---|---|
| **M0** | wk1–2 | 审计、设计、工程底座 | 审计 6 文档 + 146 ID；四主题令牌 + 24 视觉稿 + design brief；超越清单（`design/surpass.md`）；仓库/许可证/CI 草稿/GPUI spike；交接文档 | **完成，待用户评审**（2026-12-22） |
| **M1** | wk3–6 | 核心 + `.dig` + 编辑器 + 基础元件 + 四主题 | `.dig` 全语料往返、元件库加载、事件驱动内核 + 基础元件、画布编辑主链路 + 快捷键/鼠标、四主题落地持久化、`CLI test` 跑通 v0.31 `examples` 98 文件/414 用例 | 未开始 |
| **M2** | wk7–12 | 全元件/74xx/存储/CPU/波形/测试/FSM/分析综合 | 109 内置 + 126 库电路全可用；CPU 示例通过；测试全链路（`F8`/`F11`/编辑器/导出）+ `dig/test` 176 过 + 4 预期失败；数据图；FSM；分析与综合；`cli test/stats` | 未开始 |
| **M3** | wk13–18 | HDL/GAL/ATF/SVG/TCP/通用电路/WASM/i18n/示例 | VHDL/Verilog + testbench、外部 HDL 协同仿真、HGS、工具链；GAL/ATF；SVG/PNG/ZIP；Telnet/MIDI；WASM 插件 ABI + 管理器；其余 5 语言；`cli svg/run` | 未开始 |
| **M4** | wk19–24 | 对拍、性能、Windows 打包与发布 | 全部对拍通过；真机 IME/对话框/剪贴板/快捷键/撤销/60 fps @5000/5000 验收；[`design/surpass.md`](design/surpass.md) 的 SUP-01…18 目标同机实测并回填（附加项，不替代任何 parity ID；偏差候选 D-01…D-04 确认后生效）；**Windows NSIS+zip 在 CI 出包并冒烟**；macOS/Linux 产物暂缓（用户 2026-12-22："先只做 Windows"；PLAT-02/03 恢复时补） | 未开始 |

### 7.2 并行工作流（A–E，子代理分工）

| 流 | 负责范围 | 主要 crate/目录 | 关键交付与依赖 |
|---|---|---|---|
| **A 仿真核心 + 元件** | 值模型、Model/Node/Net、事件驱动、时钟/微步/断点、ErrorDetector、109 内置元件、库电路/74xx/存储/CPU、测试执行器 | `digital-core`、`digital-components` | 依赖契约：`ObservableValue`/`Signal`/`Clock` 接口（与 B/C 对齐）；先出核心接口再并行元件 |
| **B 编辑器/画布/UI/主题/动效/IME** | 画布渲染/命中/选择/连线几何、图元符号、GPUI 视图树、四主题 token 落地、动效、命令面板、设置/插件 UI、TextInput(IME) | `digital-scene`、`digital-ui`、`crates/scene`、`crates/app` | 依赖 A 的只读模型快照与 C 的 `Circuit` 数据结构；M1 第 1 周先做 `theme` + 拆分 `main.rs` + 画布最小闭环 |
| **C 文件格式 + 原版对拍** | `.dig`/`.fsm`/`.tru` 读写、库加载/泛型、ROM 导入、SVG/PNG/ZIP 导出、oracle 对拍脚本（`compare_cli.py` 等）、语料回归 | `digital-formats`、`scripts/` | 最先需要稳定 `Circuit` 数据模型（与 B 共同定义）；对拍以 `test-corpus.md`/`cli.md` 为准 |
| **D 分析/综合/FSM/测试框架** | 电路分析、真值表、QM、表达式、卡诺图、`CircuitBuilder`、GAL/ATF、`.fsm` 模型与生成、Transitions | `digital-analysis`、`digital-fsm`、`digital-core::testing` | 依赖 A 的模型/仿真；FSM 与 TEST-07 需与 A 协调 |
| **E HDL/外部工具/示例/i18n/打包/CI/QA** | HDLModel、VHDL/Verilog/HGS、外部 HDL 与工具链配置、WASM 宿主、i18n 键表迁移、`examples/`/`lib/` 随包、CI/打包、文档校验 | `digital-hdl`、`digital-plugin-host`、`digital-cli`、`digital-app`（装配/打包）、`scripts/`、`.github/` | 依赖 A/B/C 的稳定接口；打包与 CI 在 M1 即可先跑通 debug/Linux 交叉检查 |

**协作规则**：

- 同时最多 3–5 个子代理；每个代理只写自己 crate/目录的文件，跨 crate 改动先在对等接口文档/模块里约定（或由主编辑合并）。
- **契约先行**：M1 第 1 周先落地 `digital-core` 公共类型（值/信号/时钟/模型事件）、`digital-formats::Circuit` 结构、`digital-ui::theme::Tokens`；之后 A/B/C/D 才并行。接口变更需通知所有流并更新本文件 §6。
- **阶段性合并**：每个流完成一个可验收切片（如"`.dig` 读 + 基础元件 + 画布显示 `count4.dig`"）→ 跑 `cargo test --workspace`/`check_docs.py` → 合并到 `main` → 更新 §9 日志。避免多流长期不合并导致冲突。
- 每个 PR/合并都要说明：影响的审计 ID、验证命令与结果、未验证项；新偏差写进 parity-matrix §3。
- **超越项落位**：SUP-01…18 的里程碑切片与工作流归属见 [`design/surpass.md`](design/surpass.md) §6（M1：内核/命令栈/画布基础/原子保存/配置/剪贴板/搜索/门禁/CLI test/标签/基础组件；M2：记录器/波形/恢复/诊断/时钟；M3：插件/帮助/多语言；M4：实测与回填）。SUP 目标不替代 parity ID 验收；任何 SUP 进主线前先入差分/黄金测试。
- 用户若提供 GitHub 远程 URL：先推送 `main`，再启用 CI 验证（当前 `.github/workflows/ci.yml` 未运行过）。

## 8. 环境与工具链

### 8.1 机器与路径

| 项 | 值/说明 |
|---|---|
| 工作目录/仓库 | `C:\digital-rs`（Git，分支 `main`，**无远程**） |
| Rust target 目录 | `E:\digital-rs-target`（`$env:CARGO_TARGET_DIR`；C: 盘仅约 10 GB 可用） |
| 本地工具 | `.tools/fxc/fxc.exe`（由 `scripts/fetch-fxc.ps1` 获取；`.cargo/config.toml` 设 `GPUI_FXC_PATH`；`.tools/` 已 gitignore） |
| SQLite/其它工具 | Python 3（`python` 在 PATH）；JDK 27 `D:\java\jdk27\bin\java.exe` |
| 参考源码（只读） | `D:\digital-ref\Digital\`（master `d4f2825`） |
| v0.31 发行包（只读） | `D:\digital-ref\Digital-v0.31\Digital\`（`Digital.jar`、`examples/`、`lib/`、`docu/`、`ReleaseNotes.txt`） |
| 英文文档文本 | `C:\Users\zhang\AppData\Local\Temp\opencode\digital_doc_en.txt`（105 页 PDF 提取；快捷方式 p24、CLI p22） |
| 临时/脚本目录 | `C:\Users\zhang\AppData\Local\Temp\opencode\`（可写；本会话草稿脚本在此，非仓库内容） |
| 代理（网络） | `http://127.0.0.1:7897`（`curl.exe` 直连 DNS 失败时用 `-x` 或 `Invoke-WebRequest -Proxy`） |

### 8.2 Rust 工具链

- Rust stable **GNU host**，经 `rsproxy` 镜像安装；链接器 `rust-lld`；`Cargo.toml` 依赖 `gpui = "0.3.0"`、`gpui_platform = "0.3.0"` 等。
- 环境脚本：`scripts/dev.ps1`（设置 `PATH`/`CARGO_TARGET_DIR`/`GPUI_FXC_PATH`/代理等）；首次需 `scripts/fetch-fxc.ps1`。
- **每次 cargo 调用的推荐写法**（避免输出丢失/卡住）：

```powershell
$env:Path = "C:\Users\zhang\.cargo\bin;$env:Path"
$env:CARGO_TARGET_DIR = "E:\digital-rs-target"
cmd /c "cargo test --workspace > E:\digital-rs-target\test.log 2>&1"
if ($LASTEXITCODE -ne 0) { Get-Content E:\digital-rs-target\test.log -Tail 80 }
```

  当前基线：`cargo test --workspace` 通过（`scene` 8 个测试、`app` 0 个），约 9 秒（首次编译更久）。release 构建需要 `#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`（避免控制台窗口）；debug 保留控制台便于调试。

### 8.3 Java/CLI 基线运行

```powershell
D:\java\jdk27\bin\java.exe -Dstdout.encoding=UTF-8 -Dstderr.encoding=UTF-8 `
  -cp D:\digital-ref\Digital-v0.31\Digital\Digital.jar CLI test -circ <相对路径>
```

- 在语料根目录（`examples` 或 `dig/test`）下运行；语言取用户设置/JVM locale（本机默认中文，`-Duser.language=en` 可强制英文）；所有消息走 **stdout**；退出码见 `parity/cli.md` §6。
- 实跑采样记录已写入 `cli.md`（含 `-verbose` 值表、`svg`、`stats` 输出）。

### 8.4 设计/文档脚本

| 脚本 | 作用 |
|---|---|
| `python scripts/gen_tokens.py` | 由 `docs/design/tokens.json` 生成 `docs/design/tokens.css` 并校验对比度；`--check` 仅校验不写 |
| `powershell -ExecutionPolicy Bypass -File scripts/render-mockups.ps1` | 无头 Chrome/Edge 渲染 `docs/design/mockups/index.html?theme=…&screen=…` → 24 张 PNG 到 `docs/design/mockups/shots/` |
| `python scripts/check_docs.py` | 校验 Markdown 表格列数、相对链接、`docs/parity/` 中引用的功能 ID 是否在 feature-audit 定义 |
| `python docs/parity/tools/gen_components_csv.py` | 重新生成 `docs/parity/components.csv`（241 行） |
| `python docs/parity/tools/test_scan_corpus.py <root>` | 扫描语料 Testcase 与特性频次 |
| `python docs/parity/tools/test_run_baseline.py …` | v0.31 jar 基线采集（见 `test-corpus.md` §5） |
| `python scripts/check_cli_examples.py --examples <语料根> --exe <digital-rs.exe> [--lib <bundle-lib>] [--out <json>]` | 用 `digital-rs CLI test` 重跑 v0.31 `examples` 并汇总通过/失败原因（M1 进度探针；输出 `docs/parity/tools/m1_cli_progress.json`） |

### 8.5 编码、PowerShell 与工具坑（务必遵守）

- **控制台中文乱码**：Windows PowerShell 默认代码页非 UTF-8。读取中文文件用 `Get-Content -Encoding UTF8`；Python 输出中文写 `io.TextIOWrapper(sys.stdout.buffer, encoding="utf-8")` 或写文件后用 `read` 工具看；PowerShell 设 `chcp 65001 > $null; [Console]::OutputEncoding = [System.Text.Encoding]::UTF8`。**不要用管道把中文常量喂给 `python -`**（代码页会破坏字面量）——把脚本写成 UTF-8 文件再运行。
- **大文件写入限制**：`write` 工具单次 payload 约 19K 字符会失败；文档/代码分块写（每块 ≤ ~15K 字符），再用 `edit` 追加。
- PowerShell 5 没有 `Join-String`；脚本兼容 PS 5.1。
- 命令行工具链输出重定向到日志文件（`cmd /c "… > log 2>&1"`），再读尾部，避免输出吞掉。
- `curl.exe` 可能 DNS 失败：用代理 `http://127.0.0.1:7897` 或 `Invoke-WebRequest`、或 `webfetch`/`websearch` 工具；GitHub REST API 未认证时限额很低。
- **子代理额度**：M0 期间子代理免费额度已耗尽；若调用失败不要重试等待，直接自己做或让用户补充额度。
- **Pencil MCP** 在本环境无法连接 Pencil 应用（工具调用不可用）；视觉稿走 HTML/CSS 方案。
- Git 身份（仓库本地）：`zsf0201 <121466113+zsf0201@users.noreply.github.com>`；提交时 LF→CRLF 警告无害；无远程/未推送。
- `git status` 里出现 `docs/parity/tools/__pycache__` 已被 `.gitignore` 忽略；不要提交 `prefs/`、`_ctx_*` 等草稿。

## 9. 当前进度与验证状态

### 9.1 进度日志（每次任务后追加；不要删除历史行）

| 日期 | 任务 | 产出 | 提交 | 验证 |
|---|---|---|---|---|
| 2026-12-20 | 仓库初始化：workspace、GPUI 0.3 spike、审计工具、Taste 设计技能、许可证/CI 草稿 | `Cargo.toml`、`crates/scene`、`crates/app`、`scripts/{dev,fetch-fxc}.ps1`、`.github/workflows/ci.yml`、`LICENSE`/`NOTICE`/`README.md`、`.opencode/skills/`、`docs/parity/tools/*` 初版 | `f5499a1` | `cargo test --workspace` 通过（scene 8 / app 0，~9 s） |
| 2026-12-20 | 四主题令牌与对比度校验、HTML 视觉稿（24 张）、design brief | `docs/design/tokens.json`、`tokens.css`、`design-brief.md`、`mockups/*`、`scripts/gen_tokens.py`、`scripts/render-mockups.ps1` | `1ad127b` | 四主题对比度全部通过；24 张 PNG 已渲染并目检 |
| 2026-12-20 | 测试基线采集与元件清单：v0.31 示例 + master `dig/test` 实跑；`components.csv` 生成 | `docs/parity/tools/test_baseline*`、`test_baseline_dig_test*`、`test_scan_corpus.py`、`test_run_baseline.py`、`gen_components_csv.py`、`docs/parity/components.csv` | `499d774` | v0.31：98/98 文件、414/414 用例通过；`dig/test`：176 过 + 4 预期失败；components 241 行（108+1+126+6） |
| 2026-12-21 | 功能审计（146 ID / 14 域） | `docs/parity/feature-audit.md` | `499d774` | 表格校验 0 错行；ID 计数 146（FILE 15、EDIT 21、SIM 12、COMP 15、PERIPH 9、TEST 8、ANALYSE 11、FSM 5、HDL 9、EXT 6、CLI 6、GUI 15、I18N 7、PLAT 7） |
| 2026-12-21 | 快捷键与鼠标交互契约 | `docs/parity/shortcuts.md` | `499d774` | 205 行；修正原版事实（无 `Ctrl+,`、无 `Ctrl+Shift+N`、无双击进子电路、`F11`=全部测试、`Ctrl+0..9`/`0..9` 视图收藏、`P` 锁定可用） |
| 2026-12-21 | 命令行契约与 v0.31 实跑样本 | `docs/parity/cli.md` | `499d774` | 234 行，表格 0 错行；`test/svg/stats/run` 参数、输出、退出码 0/N/100/101/104/105/106/200/203 |
| 2026-12-22 | 测试语料清单、基线核对、测试向量语言规范、对拍方案 | `docs/parity/test-corpus.md` | `499d774` | 441 行，表格 0 错行；逐文件核对 `Parser.java` 等源码；对账 199 vs 201、522 |
| 2026-12-22 | 对等矩阵、parity 索引、清理 tools 草稿、文档自检脚本、修正 GUI-05 | `docs/parity/parity-matrix.md`、`docs/parity/README.md`、`scripts/check_docs.py`；更新 `feature-audit.md` §18/GUI-05 | `499d774` | `python scripts/check_docs.py` 通过；tools 只保留可复跑数据/脚本 |
| 2026-12-22 | 交接与进度总文档（本文） | `docs/PROJECT.md` | `499d774` | `python scripts/check_docs.py` 通过 |
| 2026-12-22 | 记录用户答复：平台范围"先只做 Windows"（macOS/Linux 暂缓）；文档位置/格式"合适" | `docs/PROJECT.md`、`docs/parity/parity-matrix.md`、`docs/parity/feature-audit.md`、`README.md` | `d14cf71` | `python scripts/check_docs.py` 通过（9 文件 / 146 ID / 0 错误） |
| 2026-12-22 | 原版 Digital 缺陷深度研究（源码证据 E01–E26 + 本机 oracle 基准）与超越清单 SUP-01…18（验收目标、偏差候选 D-01…D-04、里程碑/工作流映射） | `docs/design/surpass.md`；更新 `docs/PROJECT.md`、`docs/parity/parity-matrix.md`、`docs/design/design-brief.md`、`README.md` | `6e2154e` | `python scripts/check_docs.py` 通过（10 文件 / 146 ID / 0 错误）；证据为 master 源码只读检索 + v0.31 本机实测（见 `surpass.md` §2） |
| 2026-12-22 | 修复 `scripts/check_docs.py` 相对链接校验依赖当前工作目录的问题（改为基于仓库根解析） | `scripts/check_docs.py` | `6b8f16a` | 从 `C:\` 与仓库根分别运行均通过（10 文件 / 146 ID / 0 错误） |
| 2026-12-22 | **M1 垂直切片 1**：新建 `digital-core`（Bits/Value/IntFormat、Attrs、扁平信号/节点的两阶段事件驱动 Model + Bus/Burn/振荡检测、测试向量 Tokenizer/Parser/AST/JavaRandom 与 TestExecutor/MatchedValue/ValueTable）、`digital-formats`（无损 XML DOM + `.dig` 视图 + XStream `reference=` 解析 + 库扫描；测试 `tests/corpus_roundtrip.rs`）、`digital-components`（DIN 引脚几何、网表/总线构建、门/IO/Tunnel/Const/Ground/VDD/Clock/PullUp/PullDown、测试与清理）、`digital-cli`（Muxer/BasicCommand 参数怪癖、`test` 子命令、帮助/退出码）、`crates/app` CLI 无窗口分流；新增 `scripts/check_cli_examples.py` + `docs/parity/tools/m1_cli_progress.json` | `crates/digital-core`、`crates/digital-formats`、`crates/digital-components`、`crates/digital-cli`、`crates/app/src/main.rs`、`Cargo.toml`、`scripts/check_cli_examples.py`、`docs/parity/tools/m1_cli_progress.json` | `3741670` | `cargo test --workspace` 42 个测试全过；`cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings` 通过；`CLI test` 在 v0.31 `examples` 25/98 文件通过（13 个纯门组合 + 11 个门级时序 latch/触发器 + `Comp7485`）；`DIGITAL_REF_CORPUS=D:\digital-ref\Digital` 下 717 个 `.dig` 无损往返通过；`check_docs.py` / `gen_tokens.py --check` 通过 |
| 2026-12-22 | **M1 切片 2（子电路扁平化 + 元件/几何修正）**：`pins.rs` 新增子电路端口提取与 CUSTOM/LAYOUT/DIL/默认形状几何、`*` 标签；`builder.rs` 重写为按实例命名空间展平 + 端口/导线并查集链接（保留 Top 电路行为）；`elements.rs` 修正 `Const` 默认值 1 并设为常量；`library.rs` 增加 `Library::merge`，`digital-cli` 支持 `DIGITAL_RS_LIB`/exe 旁 `lib/`；`check_cli_examples.py` 增 `--lib` | `crates/digital-components/src/{pins,builder,elements}.rs`、`crates/digital-formats/src/library.rs`、`crates/digital-cli/src/lib.rs`、`scripts/check_cli_examples.py`、`docs/parity/tools/m1_cli_progress.json` | `83b1a63` | `CLI test` v0.31 examples **38/98**（+13，逐用例标签与基线 0 差异）；`cargo test --workspace` 44 个全过；`cargo fmt --all -- --check`、`clippy -D warnings` 通过；`check_docs.py`、`gen_tokens.py --check` 通过；`74xx_xor` 在 `--lib` 下通过 DIL 定位阶段（停在未实现 `PowerSupply`） |
| 2026-12-22 | **M1 切片 3（元件包 + 动态开关网络）**：新增/修复 38 类元件与几何（Add/Sub、Comparator、BitExtender、Mux/Demux/Decoder、Driver/DriverInvSel、Delay、Splitter、D_FF/D_FF_AS/JK_FF/T_FF、Counter、Register、ROM、PowerSupply、RAMDualPort/EEPROMDualPort/EEPROM、BusSplitter、Break、DiodeForward/Backward、NFET/PFET/FGNFET/FGPFET/TransGate/Switch/Fuse）；`switch_net.rs` 动态网段合并/单向 FET/稳态 burn 检查；修复 mirror+rotation 变换顺序与 `Const` 默认值 1；`WriteCtx::retrigger` + `Node::check_stable` 支撑 Delay/TransGate/开关 burn 检查 | `crates/digital-components/src/{switch_net,builder,elements,pins,lib}.rs`、`crates/digital-core/src/model.rs`、`docs/parity/tools/m1_cli_progress.json` | `72fc543` | `CLI test` v0.31 examples **86/98**（带 `--lib`；不带 82/98）；`cargo test --workspace` 45 测试全过；`fmt/clippy/check_docs/gen_tokens --check` 通过；新增 48 个通过文件，无回归 |
| 2026-12-22 | **M1 切片 3 后续（CPU 调试与初始化对齐）**：新增 `RAMSinglePortSel`、`Terminal` 节点与引脚几何；修正 Ground/VDD 位宽规则（按 `Bits`、VDD=`mask(bits)`、两者置常量）与 EEPROM/RAMSinglePortSel 的 `D` 双向引脚；非门元件的 `inverterConfig` 独立反相节点；builder 初始化前 8 轮 `resync_buses()`/`resync_dynamic_nets()` 与反相信号预热；`Model::resync_buses/resync_dynamic_nets`；元件实例化错误附带元件名与坐标上下文 | `crates/digital-components/src/{pins,builder,elements}.rs`、`crates/digital-core/src/model.rs` | `a9af06a` | `CLI test` v0.31 examples 仍 **86/98**（无回归）：`74xx/CrazySmallCPU.dig` 从"缺 RAMSinglePortSel"推进到模型运行后 `unnamed: failed (1%)`（仅 4 行输出不符）；其余 11 个失败为 `Mul` ×2、Generic ×9；`cargo test --workspace` 45 全过；`fmt/clippy/check_docs/gen_tokens --check` 通过；临时调试例子 `dbg_cpu.rs` 已清理 |
| 2026-12-23 | **M1 切片 3 修复：电路 `romContent` 内嵌 ROM 数据覆盖（`CrazySmallCPU` 通过）**：`builder.rs` 解析根属性 `romContent` 的旧 `storedRoms`（`<entry><string>Label</string><data>…</data>`）与新 `romList/roms`（`romData/dataField` 及 `romFile/romFile+bigEndian`，相对电路父目录读取 Logisim `v2.0 raw` hex），展平完成后按最终标签（`*` 替换后）写入 `ROM`/`EEPROM`/`EEPROMDualPort` 的 `Data`；对齐 Java `ModelCreator.createModel → romManager.applyTo`；新增 2 个 builder 单测（旧/新格式覆盖默认数据）；清理临时调试例 `dbg_cpu.rs` 与 v0.31 examples 下误放的 `zz_*` 草稿 | `crates/digital-components/src/builder.rs`、`docs/parity/tools/m1_cli_progress.json` | `d194d99` | `CLI test` v0.31 examples **87/98**（带 `--lib`；`74xx/CrazySmallCPU.dig` `passed`，oracle 同为 `passed`）；`cargo test --workspace` 47 全过；`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings` 通过；`check_docs.py`、`gen_tokens.py --check` 通过 |
| 2026-12-23 | **M1 切片 4a：处理器元件与测试初始化**：实现 `Mul`、`Neg`、`Reset`、`RAMSinglePort`、`GraphicCard` 引脚/行为；`valueIsProbe` 探针（Register/D_FF/D_FF_AS/JK_FF/T_FF/Counter）+ `add_probe_signal`；`Model` 接入 `SignalSetter`/`set_signal_by_name`、`RAMInterface`/`ProgramMemory` 查找写入、`Reset` 释放；`testing_executor` 的 `init/memory/program` 落地；`processor/HDLExample.dig` 通过 | `crates/digital-components/src/{elements,pins}.rs`、`crates/digital-core/src/{model,testing_executor}.rs`、`docs/parity/tools/m1_cli_progress.json` | `49a4e12` | `CLI test` v0.31 examples **88/98**（带 `--lib`；剩余 10 个均为 Generic 未实现）；`cargo test --workspace` 测试全过；`fmt`/`clippy -D warnings`/`check_docs.py`/`gen_tokens.py --check` 通过 |
| 2026-12-23 | **M1 切片 4b：Generic 电路解析 + HGS 解释器（98/98 全过）**：新增 `digital-hgs` crate（词法/AST/语法/求值/内建/宿主对象与函数/语句缓存）；`digital-components` 新增 `generic.rs`（ResolveGenerics：GenericInitCode/父电路 args/Testcase args、GenericCode 阶段、`addWire`/`addComponent`/`setCircuit`、`global` 写锁、`args` 回退链、`export`、导线合并与 T 型端点切分）与 `keys.rs`（AllowSetAttributes 键元数据）；`builder.rs` 顶层/子电路接入 GenericResolver；`digital-cli` 传 Testcase generic；新增 64 个测试（hgs 58、generic 4、keys 3 等） | `crates/digital-hgs/`、`crates/digital-components/src/{generic,keys,builder,lib}.rs`、`crates/digital-cli/src/lib.rs`、`Cargo.toml`、`docs/parity/tools/m1_cli_progress.json` | `e0743d7` | `CLI test` v0.31 examples **98/98**（带 `--lib` 全过；`ProcessorTest`/`ProcessorHDLTest`/9 个 Generic 文件全通过）；`cargo test --workspace` **111** 全过；`fmt`/`clippy -D warnings`/`check_docs.py`/`gen_tokens.py --check` 通过 |
| 2026-12-23 | **M1 切片 5：第二批元件 + master `dig/test` 基线对齐**：新增 `Relay`/`RelayDT`、`Monoflop`、`PRNG`、`PinControl`、`JK_FF_AS`、`CounterPreset`、`LookUpTable`、`RAMAsync`、`BlockRAMDualPort`、`RAMDualAccess`、`RegisterFile`、`BitSelector`、`PriorityEncoder`、`Probe`、`NotConnected`；`Switch` 支持 `switchActsAsInput`；`In` 支持 `isHighZ` 双向与 `_out` 列；HGS 支持 `loadHex`/`loadFile`；`keys.rs` 支持 `inverterConfig`/`Data`；ROM 文件 `FileLocator` 同名回退；`Model::clear_init_error_notification` 对齐 Java init 后挂 `ERROR_OCCURRED` 监听；`check_cli_examples.py` 增加退出码一致性统计；新增 14 个自包含集成测试 | `crates/digital-components/src/{builder,elements,generic,keys,pins,switch_net}.rs`、`crates/digital-components/tests/dig_test_components.rs`、`crates/digital-core/src/{model,testing_executor}.rs`、`crates/digital-hgs/src/eval.rs`、`scripts/check_cli_examples.py`、`docs/parity/tools/{m1_cli_progress,m1_dig_test_progress}.json` | `6fe1b2d` | `CLI test`：v0.31 `examples` **98/98**（退出码一致 98/98）；master `dig/test` 180 个带测试文件**退出码 180/180 与 Java 基线一致**（176 通过 + 4 个预期失败精确复现），36 个无测试文件全部退出码 1（`no test cases given`）；`cargo test --workspace` **126** 全过；fmt/clippy `-D warnings`/check_docs/gen_tokens 全过 |
| 2026-12-23 | **完整接管提示词与进度评估**：按 24 周里程碑加权评估整体进度约 23%（正式验收 0/146，无头仿真+测试后端两套基线已对齐，GUI 编辑器主链路是最大缺口）；产出可整段复制给新编辑器的详细交接提示词，含真实状态、过时文档口径警告、精确对拍命令、第一轮 CLI `svg`/`stats`/`run` 与第二轮 M1 GUI 主链路的执行决策、实现陷阱、完成定义与开放问题 | `docs/HANDOFF_PROMPT.md`、`docs/PROJECT.md` | `471e571` | `python scripts/check_docs.py` 通过（无代码改动，沿用 `6fe1b2d`/`a0a8309` 验证基线） |
| 2026-12-23 | **CLI 子命令 `svg`/`stats`/`run` 真实实现与 Java v0.31 对拍**：`digital-cli` 新增 `svg.rs`（DIN/IEEE 门、子电路 Generic/CUSTOM 形状、文本标记 `~{}_^`、AWT 字体度量表、线合并与 SVG 序列化、全部 11 个开关含 `-LaTeX`/`-pinsInMathMode`）、`stats`（`Model.stats_entries` + `Countable` 元数据聚合与 CSV）、`run`（时钟校验/实时循环/preloadProgram）；`digital-core` 增加 `StatsEntry`，`digital-components` 记录元件/上下拉/开关网统计并新增 `preload_program_memory`；新增 `scripts/check_cli_commands.py` 与快照 | `crates/digital-cli/src/{svg.rs,svg_metrics.rs,lib.rs}`、`crates/digital-core/src/model.rs`、`crates/digital-components/src/{elements,builder,lib}.rs`、`scripts/check_cli_commands.py`、`docs/parity/tools/m1_cli_commands_progress.json` | `a1da6f5` | `svg` combinatorial 33/34 精确一致（仅 `MultiplyTest.dig` 因未实现 Seven-Seg-Hex 图元）；10 个开关 × 3 个电路 30/30；默认输出名与写文件错误文案一致。`stats` 189 个示例：169 精确一致、19 未支持元件、1 个 Java/Rust 同错误、0 差异；`-csv` 2/2。`run` 6/6（无时钟/未实时/双高频/缺文件错误 + 单高频/实时超时行为）。`cargo test --workspace` 126 全过；fmt/clippy/check_docs/gen_tokens 全过；examples 98/98、dig/test 退出码 180/180 无回归 |
| 2026-12-24 | **第二轮 M1 GUI 切片 G1：设计系统基础落地**（另一编辑器中断交接）：新建 `digital-ui`（`tokens.rs` 从 `docs/design/tokens.json` 编译期内嵌解析四主题 29 色 + 布局/字号/圆角/动效/字体令牌、`theme.rs` GPUI `Global` + 260ms 令牌插值 `lerp`、`i18n.rs` 中文优先 191 键中英表、`config.rs` `%APPDATA%\Digital-RS\config.json` 原子写 + 损坏备份恢复 + 最近文件）；新增 `scripts/check_i18n.py`（键齐备/重复/调用点校验，暂跳过待重写的旧 `main.rs`/`text_input.rs`）；新增 `digital-scene` 占位 crate 并加入 workspace | `crates/digital-ui/`、`crates/digital-scene/`、`scripts/check_i18n.py`、`Cargo.toml`、`Cargo.lock` | `6c9c237` | `cargo test -p digital-ui` **10/10** 通过（四主题解析/关键令牌/lerp/系统默认/配置往返/损坏恢复/部分字段默认/中英键表/语言切换）；`cargo fmt --all`、`cargo clippy -p digital-ui -p digital-scene --all-targets -- -D warnings`、`python scripts/check_i18n.py`（191 keys）、`check_docs.py`、`gen_tokens.py --check` 通过；未运行两套 CLI 基线（无后端改动，下次全量回归时确认） |
| 2026-12-24 | **UI 重做：现代主题与玻璃皮肤外壳（清透/毛玻璃两族 + 交互动效）**：新增清透·晨/夜、毛玻璃·昼/夜四套现代主题（`style=clear/frost`、`backdrop=opaque/blurred`），保留墨线/石墨/蓝图/荧光为经典分组，System 解析到清透晨/夜；`skin.rs` 环境渐变/光晕、玻璃面板/浮层/胶囊、三级柔和阴影、淡入上滑、弹簧悬停/宽度/滑块、运行脉冲点；外壳/标题栏/工具栏/面板/状态栏全部重绘；重写 `dialogs.rs`（命令面板、设置 8 主题卡片分组 + 弹簧开关、快捷键、关于、Toast）；毛玻璃主题启用窗口 Blurred 亚克力背景；修复启动画布未 fit、浮层点击穿透、下拉锚定、并发原子保存竞态；`digital-ui` 新增 7 语言 i18n 数据、离线帮助中心、数值格式、远程/更新模块与视图组件库；设计简报更新为八主题两族与现代皮肤动效规范 | `docs/design/tokens.{json,css}`、`docs/design/design-brief.md`、`scripts/{check_i18n,check_lang,gen_i18n_data,gen_help_data}.py`、`crates/digital-ui/`、`crates/app/src/{app,skin,dialogs,canvas,commands,main,theme_map,document}.rs` | `ba00724` | `cargo test --workspace` 575 通过 / 0 失败；`cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all -- --check` 通过；`check_docs.py`（11 文件/146 ID/0 错）、`check_i18n.py`（222 新 UI 键、1634 语言键）、`check_lang.py`（1634 键 7 语言 zh 100%）、`gen_tokens.py --check` 通过；真机截图确认清透·晨/夜、毛玻璃·昼/夜四主题、标题栏/标签栏/工具栏/玻璃面板/画布/状态栏、工具菜单、设置/快捷键/关于/命令面板/主题下拉切换并持久化 |
| 2026-12-24 | **M2–M4 功能并行补齐（10 个子代理）**：core 波形记录器/数据表/噪声振荡诊断/文本格式化；components 补齐 Div/BarrelShifter/BitCount/RS_FF/Button/DipSwitch/七段/LED/矩阵/VGA/Keyboard/MIDI/Telnet/External 引脚几何 + 外设模型（Terminal/Keyboard/VGA/GraphicCard/LedMatrix/Telnet/MIDI/RotEncoder/StepperMotor）+ WASM 插件宿主（plugin.toml、ABI 1、wasmi 沙箱、注册表、PluginNode）；FSM 模型/`.fsm` 无损读写/表达式/QM/优化器/编辑器/SVG；analysis 真值表/表达式解析与 9 种格式化/Quine-McCluskey/标签编号；HDL VHDL/Verilog 导出/testbench/skipHDL/时钟分频/External/工具链 67 模板 + HGS 模板模式；CLI ROM 导入（Logisim/Intel HEX/raw）、PNG/ZIP/表格导出、测试运行器并行/超时/JSON-JUnit 报告/`--lang`；打包脚本/NSIS 安装器/CI 工作流/性能基准/原子保存测试 | `crates/digital-core/src/{recorder,data,model}.rs`、`crates/digital-scene/src/{waveform,text_format}.rs`、`crates/digital-components/src/{pins,peripherals}.rs`、`crates/digital-plugin-host/`、`crates/digital-fsm/`、`crates/digital-analysis/`、`crates/digital-hdl/`、`crates/digital-hgs/`、`crates/digital-formats/src/{importer,png_export,zip_export,table_export}.rs`、`crates/digital-cli/src/{test_runner,lang}.rs`、`packaging/`、`scripts/{package.ps1,bench.py}`、`.github/workflows/ci.yml`、`crates/app/tests/atomic_save.rs` | `8f968ef`、`e76a945`、`a63b269`、`af82882`、`00c4795`、`c53726b`、`98e89d5` | `cargo test --workspace` **575 通过 / 0 失败**（app 68、digital-ui 127、digital-scene 48、digital-components 71、digital-hgs 58、digital-core 48、digital-fsm 43、digital-formats 31、digital-cli 31、digital-plugin-host 25、digital-hdl 11、digital-analysis 6）；`clippy -D warnings`、`fmt --check` 通过；examples 基线 98/98、退出码 98/98；dig/test 基线 176/180、退出码 180/180（4 个 Java 预期失败）；`check_docs.py`/`check_i18n.py`/`check_lang.py`/`gen_tokens.py --check` 通过；子代理遗留见 §9.5 |
| 2026-12-24 | **Windows 打包与冒烟**：`scripts/package.ps1 -GuiSmoke` 跑通 release 构建 → rcedit 图标/版本 → NSIS 安装器 → 便携 zip → 冒烟（CLI `FullAdder.dig` passed、GUI 存活 4s）；产物 `dist/Digital-RS-0.1.0-setup.exe`（4.83 MB）、`dist/Digital-RS-0.1.0-portable-win64.zip`（7.11 MB，340 项，含 examples/lib/LICENSE/NOTICE/README.txt）；release exe 版本资源 0.1.0.0 | `scripts/package.ps1`、`packaging/`、`dist/`（gitignore） | `98e89d5` | `package.log` exit=0；release `digital-rs.exe CLI test -circ FullAdder.dig` → `unnamed: passed` exit 0；`dist/stage/digital-rs.exe` VersionInfo FileVersion/ProductVersion 0.1.0.0、FileDescription/ProductName `Digital RS` |
| 2026-12-25 | **视图接线 + S11–S16 并行补齐（6 个子代理）**：8 个视图控制器（`fsm_view`/`hdl_view`/`truth_view`/`data_view`/`attr_view`/`plugin_view`/`help_view`/`wave_view`，约 7200 行、60 单测）接入 `app.rs` 外壳（工具/帮助菜单、命令面板、覆盖层遮罩 + 淡入上滑、语言切换传播、`ViewMode::Waveform` 改用 `WaveView` 实体）；Tests 视图用 `testing_executor` 真实运行（`TestResult::row_results`）；仿真接入 `Recorder` 波形记录（≤4096 采样 × 64 信号）；远程控制（`RemoteServer` + thread_local Simulation 后端）与检查更新（后台线程轮询）接入；S11 `digital-analysis` 新增 `analyser`/`dependency`/`stats`/`builder`（真值表分析、依赖分析、统计、由真值表生成电路、GAL/ATF/CUPL/JEDEC/pinmap，75 测试）；S12 `digital-cli` SVG 图元长尾补齐（Seven-Seg/Seven-Seg-Hex、LightBulb、LED、Diode、FET、Delay、Driver、Fuse、Break、Reset、TransGate、Data、DIL/LAYOUT 芯片、多语言文本、Unicode 宽度表，38 测试）；S13 外设接入 `elements::instantiate`（`StepperMotor invertOutput` 默认 true，80 测试）；S14 `config.rs` 未知键保留/`ConfigLoadReport`/损坏备份 + `remote.rs` 幂等关闭（digital-ui 160 测试）；i18n 新增约 230 键（共 446 新 UI 键） | `crates/app/src/{app,commands,simulation,lib}.rs`、`crates/app/src/{fsm,hdl,truth,data,attr,plugin,help,wave}_view.rs`、`crates/digital-analysis/src/{analyser,dependency,stats,builder/*}.rs`、`crates/digital-cli/src/{svg,svg_metrics}.rs`、`crates/digital-components/src/{elements,peripherals}.rs`、`crates/digital-ui/src/{config,remote,i18n,lib}.rs`、`crates/digital-core/src/testing_executor.rs`、`docs/parity/tools/m1_cli_commands_progress.json` | `43600da`、`4f95151`、`c242a80`、`c1ed16c`、`42f2554`、`47d7c0d` | `cargo test --workspace` **753 通过 / 0 失败**；`clippy -D warnings`、`fmt --check` 通过；`check_docs.py`（11 文件/146 ID/0 错）、`check_i18n.py`（446 新 UI 键、1634 语言键）、`check_lang.py`、`gen_tokens.py --check` 通过；`check_cli_commands.py`：`svg` 34/34 精确、开关 30/30、`stats` 177/189 精确（11 未支持、0 差异）、`run` 6/6；examples 98/98、dig/test 退出码 180/180 无回归；真机截图确认 Tests 视图（Adder8bit 1 通过）、Waveform 视图（采样/信号/工具条）、工具菜单新条目、命令面板 |

| 2026-12-25 | **便携版重新打包与冒烟**（用户要求以后只交付便携版）：`scripts/package.ps1 -SkipInstaller -GuiSmoke` exit 0（release 2m05s → rcedit → 便携 zip → 冒烟）；产物 `dist/Digital-RS-0.1.0-portable-win64.zip`（9.64 MB，340 项：exe 23.2 MB + examples 203 + lib 133 + LICENSE/NOTICE/README.txt）；解压后 `digital-rs.exe CLI test -circ examples\combinatorial\FullAdder.dig` → `unnamed: passed` exit 0 | `scripts/package.ps1`、`packaging/`、`dist/`（gitignore） | `94f1f00` | `package.log` exit=0；smoke CLI passed + GUI 存活 4s；`dist/stage/digital-rs.exe` 版本资源 0.1.0.0；便携 zip 解压复测通过 |
| 2026-12-25 | **第四轮：S17–S23 并行补齐剩余缺口 + 外壳接线**（7 个子代理）：S17 表达式/真值表增强（`ExprView`、`TruthView` 输入上限 10/撤销重做/增删输入输出/纯文本/LaTeX/HEX/CSV/精简 CSV/测试用例导出/所有解/行为测试/`.tru`+CSV 打开保存、`ParseErrorAt`/`parse_expression_positioned`、`expression/truth`）；S18 外设运行时句柄与 `PeriphView`（`PeripheralKind/State/Input/Handle/Instance`、`collect_peripherals`、Probe 行、窗口位置管理）；S19 视图细节打磨（`FsmView` 真实缩放/拖动/运行高亮、`PluginView`/`HelpView` 搜索 TextInput、`WaveView` 滚轮缩放/平移/光标拖动/概览 scrub、`DataView` 撤销重做/复制粘贴/错误条、`AttrView`/`HdlView` 键盘导航）；S20 `TestEditorView` + `TestRunnerView`；S21 `FindPanel` + `ViewFavorites` + 锁定模式（`document.rs`/`canvas.rs`）；S22 `ShapeEditorView` + `GenericDialog` + `TutorialView`；S23 `hdl_parity`（17 项，GHDL 6.0.0/iverilog 12.0 真实编译仿真 5 电路）、`update.rs` http→https 修复与 19 测试、`bench.py` 扩展与 `surpass.md` §7 实测、`sup01_throughput`；主代理：`RS_FF`/`RS_FF_AS`/`BitCount`/`Seven-Seg`/`Seven-Seg-Hex`/`SixteenSeg`/`LightBulb`/`AsyncSeq` 元件实现（`stats` 177→188/189）、`app.rs` 外壳接线（命令面板新命令与按组最高分排序、F1/F4–F9/F11 与 Ctrl+0..9 收藏、未保存关闭确认、多窗口、演示模式、锁定、拖放打开、外设视图刷新）、i18n 704 新 UI 键、CI 失败注解 | `crates/app/src/{expr_view,periph_view,test_editor_view,test_runner_view,find_panel,favorites,shape_view,generic_dialog,tutorial_view}.rs`、`crates/app/src/{app,commands,palette_state,shortcuts,simulation,document,canvas,library,fsm_view,hdl_view,truth_view,data_view,attr_view,plugin_view,help_view,wave_view}.rs`、`crates/digital-analysis/src/{expression/*,truth_table.rs}`、`crates/digital-components/src/{elements,peripherals,pins}.rs`、`crates/digital-hdl/{src/*,tests/hdl_parity.rs,tests/data/**}`、`crates/digital-ui/src/{i18n,update,lib,remote}.rs`、`crates/digital-ui/src/views/*`、`scripts/bench.py`、`docs/design/surpass.md`、`.github/workflows/ci.yml`、`docs/parity/tools/m1_cli_commands_progress.json` | `4fbbc63`、`e7fd4ab`、`4f03374`、`03533e7`、`ecb7fe9`、`6086a0d`、`25e5ca5`、`6753015`、`5f7f4d0`、`2f872d0` | `cargo test --workspace` **944 通过 / 0 失败**（3 ignored）；clippy/fmt 通过；`check_docs`（11 文件/146 ID/0 错）、`check_i18n`（704 新 UI 键、1634 语言键）、`check_lang`、`gen_tokens --check` 通过；examples 98/98、dig/test 退出码 180/180；`check_cli_commands`：`svg` 34/34、开关 30/30、`stats` **188/189 精确**（0 未支持、1 同错误、0 差异）、`run` 6/6；便携版 zip 重新打包并冒烟 |
| 2026-12-25 | **第五轮：S24–S29 并行补齐 + Apple HIG 新 UI 合并 + 146 ID 验收核对**（6 个子代理）：S24 卡诺图分组/变量拖动/取反交互 + `AnalysisView`（速度测试/最长路径/依赖分析/环路检测，`karnaugh.rs` 17 测试、`analysis_view.rs` 9 测试、`truth_table.rs` +811 行）；S25 HDL 泛型导出 14 文件缺口全修（125/125 语料导出、14 泛型文件与 Java v0.31 逐字节一致、8 个新 golden）、`AsyncSeq` 异步信息与 `Model` async API、ATF fitter 调用辅助（8 测试）、GHDL/iverilog 工具链辅助；S26 SUP-03/04/07/08/09/11 无头验证（`sup_bench` 6、`sup_samples` 3、`sup11_diagnostics` 7、`--diagnostics=json` 6 单测、`sup_kill_test.py` 200 次强杀 0 损坏）；S27 真机 GUI 验证（新 UI + 9 新视图 + 7 覆盖层 + 多窗口/演示/锁定/收藏/关闭确认/更新检查/外设）；S28 146 ID 逐项验收核对（65 已实现待验收 / 74 部分 / 5 未实现 / 2 暂缓 / 0 已验收，`round5_acceptance_report.md`）；S29 NFR 基准（`nfr_5000` 5000/5000 场景、`nfr_startup` 启动路径、`nfr_bench.py`、DPI 契约与 IME 守卫测试）；主代理：合并 `digital-rs-theme` Apple HIG 新 UI（`54f7018`）并删除 `C:\digital-rs-theme`/`E:\digital-rs-theme-target`、修复新 UI 打开电路不居中（`canvas.rs` reset_zoom 居中）、`simulation.rs` AsyncSeq 接线（async_mode/异步时钟/Clock 冲突错误/微步模式）、`compute_pin_names` 子电路缓存（Conway 无头打开 968→~400 ms）、9 个缺失元件实例化（Div/BarrelShifter/ROMDualPort/SwitchDT/Button/DipSwitch/RGBLED/PolarityAwareLED/ButtonLED）、BitSelector 引脚顺序对齐 Java（BitSelect/BitSelect2 HDL 逐字节一致）、`loadHex` 去尾零、剪贴板导线按引脚坐标筛选 + `ClipboardFragment::from_xml/to_xml`、`.fsm`/`.tru` 启动参数、`AnalysisView` 接线与 34 个 i18n 键、12px 最小字号修正、`digital-analysis` ATF fitter re-export；S27 真机验证发现 H1–H4/M1–M3/L1–L6 并修复（`5f706d7`：交通灯关闭走未保存确认、覆盖层关闭回焦画布/命令面板打开视图自动聚焦、画布仅交互时吞 Esc、覆盖层尺寸按视口钳制、主窗口 DPI 二次缩放修复、外设窗口钳制到根边界、卡诺图角标列宽、命令面板 test runner 关键字、收藏编号、数据编辑器元件校验、Probe 命名信号优先、状态栏锁定/错误本地化）；`119b0b8` 加速 `DigFile::circuit`（无 reference 快速路径）与文档 undo/redo（`mem::replace` 交换 XML 根，release 2000 元件 undo p95 32.6→3.2 ms、10k 编辑 undo p95 0.56→0.062 ms，SUP-03 release 达标） | `crates/app/src/{analysis_view,app,canvas,commands,document,lib,simulation,text_input,truth_view}.rs`、`crates/app/tests/{nfr_startup,sup_bench}.rs`、`crates/digital-analysis/src/{karnaugh.rs,builder/atf.rs,builder/mod.rs,lib.rs}`、`crates/digital-analysis/tests/{karnaugh_tests,atf_fitter_tests}.rs`、`crates/digital-ui/src/{i18n,tokens}.rs`、`crates/digital-ui/src/views/truth_table.rs`、`crates/digital-components/src/{builder,elements,pins}.rs`、`crates/digital-components/tests/dig_test_components.rs`、`crates/digital-core/src/model.rs`、`crates/digital-core/tests/sup_samples.rs`、`crates/digital-hdl/src/{lib,model,toolchain,template}.rs`、`crates/digital-hdl/tests/hdl_parity.rs`、`crates/digital-hdl/tests/data/golden/*generic*`、`crates/digital-hgs/src/{lexer,lib,parser}.rs`、`crates/digital-hgs/tests/sup11_diagnostics.rs`、`crates/digital-cli/src/lib.rs`、`crates/digital-scene/src/draw.rs`、`crates/digital-scene/tests/nfr_5000.rs`、`scripts/{nfr_bench,sup_kill_test}.py`、`docs/parity/parity-matrix.md`、`docs/parity/tools/m1_cli_commands_progress.json`、`docs/design/surpass.md` | `62e09b5` + `5f706d7` + `119b0b8` | `cargo test --workspace` **1050 通过 / 0 失败 / 3 ignored**（1053 项）；clippy/fmt 通过；`check_docs`（11 文件/146 ID/0 错）、`check_i18n`（739 新 UI 键、1634 语言键）、`check_lang`、`gen_tokens --check` 通过；examples 98/98、dig/test 退出码 180/180；`check_cli_commands`：svg 34/34、开关 30/30、stats 188/189 精确（0 未支持、1 同错误、0 差异）、run 6/6；便携版 zip 重新打包并冒烟 |

| 2026-12-26 | **第六轮：S30–S35 并行补齐 P0 主链路缺口 + 长尾（6 个子代理 + 主代理接线）**：S30 编辑主链路（导线直角/对角/拐弯/拆分/合并/端点拖动、元件树双击/拖放/L 重复、系统剪贴板 `clipboard.rs`、吸管两击、画布滚动条）；S31 GUI 外壳（导出对话框 SVG/PNG/GIF/ZIP、最近文件菜单/新窗口、设置对话框 5 页签 22 项、属性类型化 + 元件帮助入口、错误对话框、教程首次弹出、窗口位置记忆）；S32 仿真交互（断点 B/G/V/F7、实时时钟 GUI 线程、F6 数据表 `DataTableView`、`GraphView`、GlobalValues/maxStepCount/recoverFromOscillation、测量表/列排序）；S33 FSM 运行高亮/Probe `.fsm`/另存为/帮助/拖动模式/撤销重做、TEST-03 行恢复、Transitions UI、编号/标签工具 `numbering.rs`、测量排序、统计对话框 `StatsView`、外设位置持久化；S34 WASM 示例插件（and-gate/counter）+ `docs/plugins/MIGRATION.md`、External/ExternalFile 协同仿真 `external.rs`、工具链菜单注入、CLI 7 语言；S35 GIF 导出 `gif_export.rs`、真值表新建组合/时序/双向表与输入输出重排、JK 方程 `jk.rs`、MINIMIZED 形状 + SVG 导入 `svg_import.rs`；主代理：接线全部新模块/命令/菜单/快捷键/i18n（+171 键 → 914 新 UI 键）、`pins.rs` MINIMIZED、`build_scene` loader、`truth_view` 新 UI、`TextPromptDialog`、左侧元件库改为「图标 + 中文名 + 英文短名」（`icons.rs` 新增 19 个元件图标、`library.rs` `element_icon/localized_element_name/short_element_name`） | `crates/app/src/{app,attr_view,canvas,clipboard,commands,data_table_view,data_view,dialogs,document,export_dialog,fsm_view,graph_view,help_view,lib,library,main,numbering,periph_view,shape_view,shortcuts,simulation,stats_view,test_editor_view,test_runner_view,text_input,truth_view}.rs`、`crates/digital-core/src/model.rs`、`crates/digital-components/src/{builder,elements,external,pins,lib}.rs`、`crates/digital-components/tests/external_sim.rs`、`crates/digital-formats/src/{gif_export,svg_import,lib,png_export}.rs`、`crates/digital-analysis/src/{truth_table,lib,expression/jk,expression/mod}.rs`、`crates/digital-scene/src/{draw,schematic,shapes,lib,integration_tests}.rs`、`crates/digital-hdl/src/{external,lib,toolchain}.rs`、`crates/digital-cli/src/{lang,lib}.rs`、`crates/digital-plugin-host/{src/examples.rs,examples/build_plugins.rs,plugins/**,tests/examples.rs}`、`crates/digital-ui/src/{config,i18n,icons}.rs`、`crates/digital-ui/src/views/{attribute_dialog,fsm,truth_table}.rs`、`docs/plugins/MIGRATION.md` | `3ce4026` | `cargo test --workspace` **1215 通过 / 0 失败 / 3 ignored**；clippy/fmt 通过；`check_docs`（14 文件/146 ID/0 错）、`check_i18n`（914 新 UI 键、1634 语言键）、`check_lang`、`gen_tokens --check` 通过；examples 98/98、dig/test 退出码 180/180；`check_cli_commands`：svg 34/34、开关 30/30、stats 188/189 精确（0 未支持/1 同错误/0 差异）、csv 2/2、run 6/6；release NFR：`nfr_startup` Conway 342.9 ms / FullAdder 7.8 ms、`nfr_5000` 7.4/0.048/0.40/4.21/134.8 ms、`nfr_bench`（7 次）CLI 启动 42.4 ms、FullAdder 65.2 ms、Conway svg 1246.4 ms、Conway stats 309.9 ms `all_targets_met=true`、`sup_bench` 2000 元件 undo p95 4.9 ms / redo 4.5 ms、10k 编辑 undo p95 0.061 ms；便携版 zip 11.52 MB 重新打包并解压复测（FullAdder passed、Conway stats exit 0） |
| 2026-12-26 | **第七轮：剩余 41 个部分实现 ID 补齐 + Apple Liquid Glass 全页面重写（主代理）**：① 编辑/画布——`DrawOptions::{thin_lines,ieee_shapes,show_pin_names}` + DIN 门符号 `draw_gate_din`、`canvas.rs` `set_view_options/set_edit_options`/`hover_tooltip`/`square_marquee_end`/`PickElement`/`scale_draw_text`、`hit_test_all`、`document.rs` `auto_wire_placed_element`/`paste_renaming_labels`/`rename_tunnel_with_labels`/`unpaired_tunnels`/`subcircuit_source_path`/`swap_elements_on_overlap`/`program_element`/`restore_all_fuses`；② 元件/内核——`midi.rs` winmm FFI 真实 MIDI 后端、`StopNode`/`ScopeTriggerNode`/`"Data"`、`Model::scope_triggers`/`button_keys`/`show_in_graph`、`Simulation::wire_widths`、`one_bit_per_state`；③ 对话框/命令——`circuit_props.rs`、`atf_dialog.rs`、`optimizer_dialog.rs`、`item_picker.rs`、`logging.rs`、`startup.rs`、`commands.rs` 新增 RestoreFuses/InsertAsNew/CircuitProps/AtfExport、工具栏 new/F8/F6/F9/F4/F5/数据图/演示/元件树按钮、子电路"打开电路"按钮；④ 设置——`config.rs` +`library_path/experimental_mode/default_tree_select/dialog_positions/ieee_shapes/thin_lines/mac_mouse`、`Theme::set_font_scale` 接入、`library_dirs_with_extra`；⑤ **Apple Liquid Glass 重写**——精读 Apple Technology Overviews Liquid Glass / Adopting Liquid Glass / HIG Materials，`tokens.json` 新增 `glassRim/glassRimSoft/glassEdge/glassShadow/glassTint/glassSheen/ambientA-C` + 圆角 6/8/12/16/22，`skin.rs` 新增 `glass_shadows/glass_fill/concentric_radius/glass_card/glass_pill` + 环境光斑 `ambient_backdrop`，`widgets.rs` 胶囊按钮/玻璃分段控件/开关/复选框/面板阴影，`app.rs` 浮动玻璃标题栏/工具栏/状态栏/标签胶囊/玻璃面板/菜单/Toast，`icons.rs` 1.75px 圆头描边；⑥ 发布——`package.ps1 -DocuDir` 随包 docu、`installer.nsi` 文件关联、`CHANGELOG.md`/`RELEASE_NOTES.md`/`scripts/release.ps1` | `crates/app/src/{app,atf_dialog,canvas,circuit_props,commands,dialogs,document,fsm_view,item_picker,library,logging,main,optimizer_dialog,periph_view,simulation,skin,startup}.rs`、`crates/digital-components/src/{elements,midi,peripherals,pins}.rs`、`crates/digital-core/src/model.rs`、`crates/digital-fsm/src/{optimizer,lib}.rs`、`crates/digital-scene/src/{draw,hit_test,schematic,lib}.rs`、`crates/digital-ui/src/{config,i18n,icons,theme,tokens,widgets}.rs`、`docs/design/tokens.json`、`docs/design/tokens.css`、`packaging/installer.nsi`、`scripts/{package,release}.ps1`、`CHANGELOG.md`、`RELEASE_NOTES.md` | 第七轮 | 见 §9.2 第七轮验证与 §9.10 |
| 2026-12-27 | **交互细节大修（用户真机反馈）**：① 连线跟随——`Schematic::wire_attachments`/`wires_attached_to`、`document.rs` `move_elements_with_wires`/`rotate_elements`、`canvas.rs` 拖拽实时预览（`DrawOptions::{drag_elements,drag_wires,drag_delta}`）、移动后自动连接相邻兼容引脚；② 仿真可视化——`Simulation::element_levels`、`Palette::{led_on,led_on_soft,led_glyph_on,input_high,dangling}`、LED 点亮（红色填充+光晕+白色符号）、`In` 数值徽标与高电平底色、`ElementShape::Switch` 开关符号（闭合/断开）且点击切换（`CanvasEvent::ToggleSwitch` + `toggle_switch_element` 保留输入与运行状态）；③ 智能选择模式——点击引脚直接连线（点击-点击与拖拽释放）、悬停引脚吸附环+十字光标、悬停元件抓手光标、`wire_click_at` 复用；④ 连线反馈——`ConnectionMarks`（T 型节点圆点 + 悬空端点红环）、吸附环加大+中心点；⑤ 右键上下文菜单（`ContextAction`：删除/旋转/创建副本/复制/剪切/属性/粘贴）；⑥ 删除键未选中时删除悬停元件/导线；⑦ 状态栏工具提示（`status.hint_place/wire/wiring`）、修复仿真成功后残留旧错误；⑧ 修正依赖宿主 MIDI 设备的 `peripheral_collector_records_handles_and_snapshots` 断言 | `crates/app/src/{app,canvas,document,simulation,theme_map}.rs`、`crates/digital-scene/src/{draw,lib,palette,schematic}.rs`、`crates/digital-ui/src/i18n.rs`、`crates/digital-components/tests/peripherals.rs` | `2094a8d` + `65a59d3` | `cargo test --workspace` **1258 通过 / 0 失败 / 3 ignored**；fmt/clippy（仅既有 digital-ui 未使用依赖警告）/check_i18n（1001 新 UI 键）/check_lang/check_docs 全过；真机截图 `E:/digital-rs-target/round7_shots/`（LED 点亮、开关闭合、拖拽预览、右键菜单、断线红环、智能连线） |
| 2026-12-27 | **交互体验第二轮大修 + 交互巡检体系（用户真机反馈）**：① 标题栏移除主题切换胶囊（主题保留在设置页/命令面板），最小化/最大化/关闭按钮悬停 `SPRING_JELLY` 弹性放大（`skin::SPRING_JELLY`、`traffic_light`）；② 随包内置 Inter（4 字重）+ Noto Sans SC 中文子集（3 字重，SIL OFL 1.1，`crates/app/assets/fonts/`），`main.rs::load_bundled_fonts` 注册，`tokens.json` ui/display 首选 Inter，`app.rs::ui_font` 与画布文本带 CJK 回退，`NOTICE`/`design-brief` 更新；③ 运行策略——空电路 Run 只提示 `toast.sim_empty`、不启动仿真，Stop/Step/Reset 空操作，未运行 Stop 不弹 Toast；有选中元件时 `partial_circuit` 只仿真选中元件及电气相连导线（`SimScope` 映射 `wire_levels/wire_widths/element_levels/toggle_sim_input`），Toast/状态栏显示「部分仿真 (n)」；④ 滚轮/键盘归属统一守卫——`overlay_scrim`/菜单/右键菜单/查找面板/外设窗口 `.occlude()`，`Shell::render` 每帧 `canvas_input_blocked(overlay_open, menu_open, demo_mode)` → `SchematicCanvas::set_input_blocked`，画布 `on_scroll_wheel`/`on_key_down` 直接返回；根 `on_key_down` 增加菜单打开与查找面板输入聚焦守卫；⑤ 交互巡检——`crates/app/src/audit.rs`（`DIGITAL_RS_AUDIT_LOG` 事件日志 + `DIGITAL_RS_AUDIT_OPEN` 巡检打开弹层）、`scripts/ui_audit.ps1`（26 弹层滚轮隔离、面板/工具栏/状态栏滚轮、空电路运行、部分/全图仿真、快捷键隔离，共 50+ 断言）、`docs/quality/interaction-audit.md` | `crates/app/src/{app,audit,canvas,lib,main,skin}.rs`、`crates/app/assets/fonts/*`、`crates/digital-ui/src/{i18n,tokens}.rs`、`docs/design/{tokens.json,tokens.css,design-brief.md}`、`NOTICE`、`scripts/ui_audit.ps1`、`docs/quality/interaction-audit.md` | 本轮 | `cargo test --workspace` 通过；fmt/clippy/check_i18n（1004 新 UI 键）/check_lang/check_docs/gen_tokens 全过；`ui_audit.ps1` 全绿；真机截图 `E:/digital-rs-target/round8_shots/`（新字体、无主题按钮、果冻悬停、设置页滚动不缩放）与 `E:/digital-rs-target/audit_shots/partial_sim.png` |
| 2026-12-27 | **运行态交互 + 元件库缩进（用户真机反馈）**：① 元件库分类下元件行缩进 `pl(24px)`（分类标题 chevron 6px + 标签 20px，元件图标 24px 起），层级清晰；② 运行按钮 `run_button`：运行中显示「运行中」+ 图标右上角脉冲绿点 + Primary 高亮，停止后恢复「运行」；③ 画布右上角运行态胶囊「● 仿真运行中 · 步数 N」/「● 部分仿真运行中 (n) · 步数 N」；④ 检查器运行态：未选中元件时显示「● 仿真运行中 / 步数 / 范围（全图或部分 n）/ 输入 / 输出（Out/LED/Probe 值）」，不再显示「选择元件、导线」与元件/导线计数；⑤ 状态栏运行态显示「仿真运行中 · 步数 N · 全图/部分 n」，不再显示元件/导线计数，且运行中不显示编辑工具提示；⑥ 新增 i18n 键 `toolbar.running`、`status.steps`、`status.scope_full`、`status.scope_partial`、`panel.sim_scope` | `crates/app/src/app.rs`、`crates/digital-ui/src/i18n.rs` | 本轮 | `cargo test --workspace` 通过；fmt/clippy/check_i18n（1009 新 UI 键）/check_lang/check_docs/gen_tokens 全过；真机截图 `E:/digital-rs-target/round8_shots/`（`lib_indent.png`、`running_state3.png`、`partial_running.png`） |
| 2026-12-27 | **持续交互体验大修（用户真机反馈）**：① 电流流动动画——`DrawOptions::flow_phase` + `draw_wire_flow`（高电平导线移动脉冲：4.2px 光晕 + 1.9px 亮核 + 两段尾迹，间距 30px，每线相位偏移 `i*0.173`，亮色 = `wire_high` 混白 55%），`wire_flow_dirs` 用 BFS 从输出引脚（源）经节点/导线到输入引脚（汇）统一定向，`Shell::render` 运行中每帧按 `sim_clock` 计算 phase（周期 1.1s）驱动、停止置 `None`；② 启动过渡动画——`run_transition` 420ms：画布绿色扫光带 + 居中玻璃胶囊「● 启动仿真…」淡出 + 画布顶部 2px 绿色运行指示线；③ 运行中锁定——`sim_running()`/`command_disabled(cmd)` 屏蔽编辑与主题命令（`execute_command` 守卫 + `toast.sim_locked`），工具栏按钮置灰（opacity 0.32、无 hover/指针），`set_theme_choice` 守卫，设置页主题卡片 `SettingsDialog::set_locked` 置灰，`start_place`/`place_element_at`/`on_canvas_event` 编辑事件守卫，`SchematicCanvas::set_running` + `edit_allowed(locked, running)`（运行中仍可选中/查看/平移缩放/切换输入与开关/停止/单步/复位/保存/导出/视图切换）；④ 高刷优化——轴对齐 `DrawCommand::Line` 改 `paint_quad`（网格线/正交导线不再逐条 tessellate）、`paint_commands` 字体只构造一次、`search_builtins`/`search_circuits` 空查询直接返回（不再逐帧对 2911 个库电路 fuzzy）、`DIGITAL_RS_FPS_LOG` 帧率日志（144Hz 实测运行态 143–145 FPS）；⑤ 元件库分类展开/收起动画——`LibToggle` + `LIB_TOGGLE_MS=190`，`accordion_body` 按 `ease_standard` 裁剪行高并淡入淡出；⑥ 全控件交互动画——画布右键菜单项 `spring_hover` + 入场 `fade_slide_in`、`item_picker` 行 hover 弹簧，主界面按钮 `spring_hover` + `.active()` 按压反馈；新增 i18n `toast.sim_locked`、`canvas.starting_sim` | `crates/app/src/{app,canvas,dialogs,item_picker,library}.rs`、`crates/digital-scene/src/{draw,integration_tests}.rs`、`crates/digital-ui/src/i18n.rs` | 本轮 | `cargo test --workspace` 通过；fmt/clippy/check_i18n（1011 新 UI 键）/check_lang/check_docs/gen_tokens 全过；真机截图 `E:/digital-rs-target/round9_shots/`（`flow_on_a/b`、`run_transition`、`locked_toast`、`lib_expand_mid2`、`lib_collapse_mid2`、`stopped3`） |
| 2026-12-27 | **Liquid Glass 视觉与交互高亮系统升级（用户反馈）**：① 新增 8 个交互令牌（`selection/selectionStrong/selectionBorder/selectionInk/hoverGlass/focusRing/pressedShade/dragShadow`，8 套主题全部补齐），`focus` 改为银色系；② 选中态全面去蓝底改珍珠玻璃——工具栏当前工具、视图段、元件库选中行、标题栏菜单激活、下拉菜单/最近文件悬停、设置页标签/主题卡片/字号胶囊/语言分段/跟随系统行、命令面板选中行、检查器状态开关、二级视图选中行（测试编辑器/教程/测试运行器/形状/通用对话框/FSM/数据表）统一 `selection` 底 + `selectionBorder` 轮廓 + `selectionInk` 字 + `selection_shadows` 轻浮阴影；③ 悬停改 `hoverGlass` 轻微提亮、按压加 `pressedShade` 内阴影 + 0.90 透明度（`skin::press_feedback`）；④ 焦点改银色 `focusRing` 柔光（`skin::focus_ring`、`widgets::{focus_ring_shadow,soft_focus_ring}`、`TextInput`）；⑤ 画布——选中元件银灰外晕 + 珍珠手柄、选中导线 6px 光晕 + 2.2px 芯线、框选/拖放预览/吸管/吸附环改银灰、拖动元件 `dragShadow` 投影、网格与 `wireLo` 对比度提升、悬停提示玻璃化；⑥ 浮层阴影加深（`glass_overlay_shadows`）、`glassStrong` 提亮（0.80–0.84）、输入框玻璃材质、开关轨道内阴影与圆点投影、`LibraryDragPreview` 玻璃卡片 | `docs/design/{tokens.json,tokens.css,design-brief.md}`、`crates/digital-ui/src/{tokens,widgets}.rs`、`crates/app/src/{skin,app,dialogs,text_input,library,canvas,theme_map,item_picker,test_editor_view,tutorial_view,test_runner_view,shape_view,generic_dialog,fsm_view,data_table_view}.rs`、`crates/digital-scene/src/{palette,draw,integration_tests}.rs` | 本轮 | `cargo test --workspace` 通过；fmt/clippy/check_i18n（1011 新 UI 键）/check_lang/check_docs/gen_tokens 全过；真机截图 `E:/digital-rs-target/round10_shots/`（浅色/深色主界面、工具选中、悬停、元件选中、设置、命令面板、右键菜单） |
| 2026-12-27 | **工具栏图标化 + 元件专用形状补齐 + 导线连接后可调整（用户反馈）**：① 工具栏除「原理图/波形/测试」视图段外全部改为 36×36 纯图标按钮（`tool_button`/`run_button`/`icon_button` 去掉文字标签，运行中保留 Primary + 脉冲绿点），新增 `TooltipLabel` 玻璃悬停提示（350ms 延迟，`raised` 底 + `hover` 边 + `shadow_sm`，文案走既有 `toolbar.*` i18n 键）；② 对照原版 `ShapeFactory` 补齐 30+ 专用形状（`crates/digital-scene/src/symbols.rs` 新模块 + `ElementShape` 新变体）：Relay/RelayDT、NFET/PFET/FGNFET/FGPFET、Diode/DiodeForward/DiodeBackward、Fuse、PullUp/PullDown、Probe、PinControl、Multiplexer/Demultiplexer/Decoder、Splitter/BusSplitter、Driver/DriverInvSel、Break、Delay、SwitchDT、TransGate、BitSelector、Button/ButtonLED、LightBulb、RGBLED、PolarityAwareLED、Reset、Ground、VDD、NotConnected、ScopeTrigger、AsyncSeq、DipSwitch；通用元件（RS_FF/D_FF/JK_FF/Monoflop/Counter/Register/RAM/EEPROM/子电路等，原版同样为 `GenericShape`）改原版版式：引脚名在框内（输入左对齐/输出右对齐/时钟三角/反相气泡）、短名在框下方（`RS`/`D`/`JK`/`Mono`/`Reg`/`RAM`/`Counter` 等）、Label 在框上方，`compute_local_body` 对左右引脚通用元件按原版 `1..width*SIZE-1`、上下 10 边距计算；③ 导线连接后可调整——`canvas.rs` 端点/拐角/节点拖动优先于引脚起线（`DragState::WirePoint` + `CanvasEvent::MoveWirePoint`，移动所有共点端点，保留点击引脚起线），新增导线本体拖动（`DragState::WireMove` + `CanvasEvent::MoveWire`，共点端点跟随，实时预览），`S` 键拆分悬停导线，`document.rs` 新增 `move_wire_point`/`move_wire`（单步撤销，零长导线自动删除）；④ `ambient_backdrop` 移除彩色光斑（左侧黄色块修复） | `crates/app/src/{app,canvas,document,skin}.rs`、`crates/digital-scene/src/{schematic,shapes,symbols,draw,lib,text}.rs`、`docs/design/design-brief.md`、`docs/PROJECT.md`、`docs/HANDOFF_PROMPT.md` | 本轮 | `cargo test --workspace` 通过；fmt/clippy/check_i18n/check_lang/check_docs/gen_tokens 全过；真机截图 `E:/digital-rs-target/round11_shots/`（工具栏图标+tooltip、30+ 形状 100% 细节、导线拖动/拐角/端点/引脚起线） |

> 当前批次提交：`499d774`（2026-12-20～22 的审计/设计/交接产出合并为一次提交）；随后一次小提交仅把日志表里的占位符回填为 `499d774`（见 `git log -- docs/PROJECT.md`）。

### 9.2 已验证 / 未验证

**已验证（有证据）**：

- `cargo test --workspace` 通过（`crates/scene` 8 个测试；`crates/app` 0 个）；GPUI 0.3 spike 可编译运行。
- `python scripts/gen_tokens.py --check`：四主题对比度全部通过（正文/次要文字/强调色文字 ≥4.5:1，控件边界 ≥3:1）。
- 24 张视觉稿渲染完成并目检；`docs/design/mockups/shots/<theme>-<screen>.png`。
- 基线：v0.31 jar 跑 `examples` 98/98 文件、414/414 用例通过；跑 master `dig/test` 176 文件过、4 个 `*Error` 预期失败（197 行过 + 3 行失败 + 1 建模型错误）。
- 文档自检 `python scripts/check_docs.py`（表格列数、相对链接、ID 引用）。
- 原版缺陷研究：master `d4f2825` 源码 26 条证据（E01–E26）+ v0.31 本机实测基准（JVM `-version` 63 ms；CLI 帮助 612 ms；FullAdder test 1.997 s；Conway stats 2.358 s、SVG 3.056 s / 5.73 MB；examples 79.6 s；dig/test 110.1 s；见 `design/surpass.md` §2）。

- `cargo test --workspace` 通过（2026-12-22 M1 切片 3 后）：`scene` 8、`digital-core` 18、`digital-formats` 6 + 语料集成 1（无 `DIGITAL_REF_CORPUS` 时跳过校验仅返回通过）、`digital-components` 6（含子电路扁平化与开关网络测试）、`digital-cli` 6（`app` 0），合计 45；`cargo fmt --all --check` 与 `cargo clippy --workspace --all-targets -- -D warnings` 通过。
- `cargo test --workspace` 通过（2026-12-23，`romContent` 修复后）：`digital-components` 增 2 个 ROM 覆盖测试（旧 `storedRoms` / 新 `romList`），合计 47；`fmt`/`clippy -D warnings` 通过。
- **CPU `CrazySmallCPU.dig` 已通过（2026-12-23）**：根因是电路根属性 `romContent` 内嵌三块 ROM 数据（`Address/Bottom`、`Control/Top`、`ALU`）未应用，EEPROM 使用了库电路默认数据（PC 载入 0x55 而振荡）。`builder.rs` 现在在展平后按最终标签应用 `romContent`（旧 `storedRoms` + 新 `romList`；Java 参考：`ModelCreator.createModel` → `romManager.applyTo(m, origin)`，仅 `ROM`/`EEPROM`/`EEPROMDualPort` 实现 `ROMInterface`；`DataField` 文本解析为逗号分隔十六进制、支持 `count*hex` 重复、尾部 0 裁剪）。修复后 `CLI test -circ 74xx/CrazySmallCPU.dig` 输出 `unnamed: passed`（exit 0），与 v0.31 oracle 一致。
- **M1 切片验证（2026-12-22）**：
  - 无损 XML `.dig` 往返：`DIGITAL_REF_CORPUS=D:\digital-ref\Digital cargo test -p digital-formats --test corpus_roundtrip` 通过，覆盖 `src/main/dig` + `src/test/resources/dig` 全部 **717** 个 `.dig`（解析→`circuit()`→序列化→再解析树相等）。注意：这是"读取后原样写回"的无损树往返，不代表编辑后重写/外部未知类型语义已验证。
  - `CLI test` 基线对比（切片 3，2026-12-22）：`python scripts/check_cli_examples.py --examples D:/digital-ref/Digital-v0.31/Digital/examples --exe E:/digital-rs-target/debug/digital-rs.exe --lib D:/digital-ref/Digital-v0.31/Digital/lib` → **86/98 文件 `passed`、exit 0**（结果快照 `docs/parity/tools/m1_cli_progress.json`；不带 `--lib` 时 82/98，差 4 个依赖参考 lib 的 74xx/EPROM 示例）。相对切片 2 的 38/98 新增 48 个（含 74xx/CMOS/NMOS/PLD/时序/乘法器等）。剩余 12 个：`74xx/CrazySmallCPU.dig`（缺 `RAMSinglePortSel`）、`processor/HDLExample.dig` 与 `processor/ProcessorTest.dig`（缺 `Mul` 等）、`processor/ProcessorHDLTest.dig`（Generic `TestIO.dig`）、9 个 `generic/*`（Generic 电路解析未实现）；全部为未实现能力，不是结论不一致。切片 2 的 13 个新增（子电路扁平化）与全部通过文件的逐用例标签已与 `test_baseline.json` 核对一致。
  - `CLI test` 基线对比（2026-12-23，`romContent` 修复后）：同命令 → **87/98 文件 `passed`、exit 0**（带 `--lib`；不带 `--lib` 为 83/98，差 4 个依赖参考 lib 的示例）。剩余 11 个：`processor/HDLExample.dig`、`processor/ProcessorTest.dig`（缺 `Mul` 等）与 `processor/ProcessorHDLTest.dig` + 9 个 `generic/*`（Generic 电路解析未实现）。
  - 子电路实现要点（切片 2）：`pins.rs` 按 Java 形状源码计算 `.dig` 元件引脚（CUSTOM `customShape.pins`、LAYOUT 四边分布、DIL `ShapePinMap`、默认 `GenericShape(width=电路 Width, showPinLabels=true)`，含实例 `shapeType` 覆盖）；`builder.rs` 对每个子电路实例分配独立坐标命名空间，父引脚坐标与子 `In/Out/Clock` 端口元素坐标经并查集链接（In/Out/Clock 不产生模型节点）；同电路内 Tunnel 按 `NetName` 合并（跨实例不串）；嵌套元件 Label 的 `*` 替换为 `combineNames` 子名；重复/缺失端口标签与引用输出对应 master `lang_en` 报错文案；深度上限 30 报 `The circuit {origin} imports itself!`。集成测试见 `crates/digital-components/src/builder.rs::flattens_a_subcircuit_with_default_shape`（临时库目录 + 父/子 `.dig`）。
  - 顺带修正：`Const` 的 `Value` 默认值是 **1**（`Keys.VALUE`），此前默认 0 导致 `CompRC` 等子电路 EN 恒低、输出全 0；已修并回归（`CompRC`、`Comp7485Parall` 由失败转通过）。
  - 库搜索：`digital-cli` 现在合并 `DIGITAL_RS_LIB`（路径列表）与可执行文件旁 `lib/`（主库=电路父目录，优先）；加 `--lib D:/digital-ref/Digital-v0.31/Digital/lib` 后 `74xx/74xx_xor.dig` 能定位 `7400.dig` 并通过 DIL 引脚阶段，当前停在未实现的 `PowerSupply`。
  - 对拍抽查：构造 HalfAdder 错误期望，v0.31 jar 与 `digital-rs CLI test -verbose` 输出逐行一致（`unnamed: failed (100%)`、值表 `E: 0 / F: 1`、退出码 1）；`CLI` 参数怪癖（位置参数覆盖 `-circ`、未知选项时帮助显示当前默认值 `-circ [String(def: …)]`、退出码 100/101/104/105/200）由 `digital-cli` 单元测试覆盖。
  - `python scripts/check_docs.py`、`python scripts/gen_tokens.py --check` 通过。

- **M1 切片 4 验证（2026-12-23，`49a4e12` + `e0743d7`）**：
  - `CLI test` v0.31 `examples`：**98/98 文件 `passed`**（带 `--lib D:/digital-ref/Digital-v0.31/Digital/lib`；不带 `--lib` 94/98）。剩余无失败文件：`processor/HDLExample.dig`、`processor/ProcessorTest.dig`、`processor/ProcessorHDLTest.dig` 与 9 个 `generic/*` 全部通过，逐用例结果与 `test_baseline.json` 一致（快照 `docs/parity/tools/m1_cli_progress.json`）。
  - `cargo test --workspace`：**111 个测试全过**（scene 8、digital-core 18、digital-formats 6+1、digital-components 14、digital-hgs 3+14+12+13+16=58、digital-cli 6、app 0）；`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings` 通过。
  - 关键实现要点：`ProcessorTest`/`ProcessorHDLTest` 分别依赖 `TestIO.dig` 泛型子电路（`Register{valueIsProbe,Label="*"}`、`Const{generic="this.Value=args.addr;"}`、`GenericInitCode{addr:=2;}`，实例 `generic="addr:=3/32;"`）；`Generic` 解析在 builder 展平阶段按父子 args 链逐层解析；`Testcase` generic 代码只在顶层电路 `isGeneric` 且属性原串非空时生效。
  - 新增 `normalize_wires`（移植 `WireConsistencyChecker`/`WireMerger`）：解析后对整个电路的导线做同向共线合并，并在垂直/斜线端点处切分共线导线（T 型连接变成共享端点）；`genRegTest.dig` 的 `addWire(-1,-4,-1,bits*4-3)` 一类总线式纵向导线依赖此步。
  - `digital-hgs` 已知偏差：`loadHex`/`loadFile` 已接入（`loadHex` 返回逗号分隔 hex 字符串供 `Data` 使用；Java 返回 DataField 对象），模板模式（`<?...?>`）与 `print`/`format` 未实现；运行期错误无 Java 的 `; line N` 后缀；闭包捕获声明时作用域快照（递归可用，外层变量后续回写不共享）；空返回值的 `:=` 存 `Null`；`binLn2(Long.MAX_VALUE)` 防溢出返回 63。
- **M1 切片 5 实跑确认的细节（`6fe1b2d`）**：
  - `TestExecutor` 错误监听时序：`model.init()` 内部的异常由 `Model.doStep` 捕获并调 `Model.errorOccurred(e)` → 若模型尚未关闭则发 `ERROR_OCCURRED` 并 `close()`（`state=CLOSED`）；Java 的 `TestExecutor.errorOccurred` 监听器与 CLI 的 `ErrorDetector` 都在 `init()` 之后才挂上，所以 init 期 burn 只关模型，测试照常跑行并因值不符报 `failed (N%)`（N 由 `failedPercent()` 整除得出，passedCount=0 时为 100），退出码为失败用例数。init 后的错误才被 `ErrorDetector` 捕获：`tr.isErrorOccurred()=true` 打印 `failed due to an error`，随后 `errorDetector.check()` 抛异常再计一次 errorCount（所以 1 个出错用例最终退出码为 2，且多打一行 `<label>: <cause>`）。
  - `FileLocator.locate()`（ROM 文件定位）：构造 `new FileLocator(romFile)` 时 `filename = romFile.getName()`（basename），先查原路径存在性，再查 `new File(baseFile.getParentFile(), filename)`。`newRomManger/main.dig` 存了 `/home/sula/.../rom_A.hex`，Java 在 Windows 上靠这一步回退到电路目录下的 `rom_A.hex` 成功加载；Rust `resolve_rom_file` 复刻该回退（Windows 下 `/home/...` `is_absolute()` 为 false 但 `join` 会替换根，因此必须显式按 basename 再试一次）。
  - `Relay` 线圈高阻（in1/in2 任一 highZ）→ 取 `invers`（`relayNormallyClosed`），否则 `(in1^in2)^invers`；`RelayDT` **忽略** `relayNormallyClosed`，`closed = (in1^in2)`（高阻时为 false），闭合接 A-B、断开接 A-C。`Relay` 几何 `in1=(0,-40) in2=(40,-40)`，`RelayDT` 的 `B/C` 在 `(40,40p)`/`(40,40p+20)`。
  - `Switch` 的 `switchActsAsInput=true` 且有非空 `Label` 时，注册名为 Label 的模型输入（`switch=true`、无 setter），驱动开关通断；测试向量的列可直接驱动它。
  - `In` 在 `isHighZ=true` 或 `InDefault` 含 highZ 时引脚方向为 `Both`，`builder` 把网表 resolved 信号作为其回读输入，`SignalRef.reader` 指向该信号，测试列 `<name>_out` 由此产生。
  - `PRNG` 必须复用 `JavaRandom`（`java.util.Random` LCG）才能复现 `prng.dig` 的期望序列（seed=1 前几个 `nextLong&0xff` 为 `d8 92 f0 dd`）。

- **M1 切片 5 验证（2026-12-23，`6fe1b2d`）——第二套基线 `dig/test` 对齐完成**：
  - master `src/test/resources/dig/test`（216 个 `.dig`）：180 个带测试文件**退出码与 `test_baseline_dig_test.json` 100% 一致**（176 个 `exit 0` 通过；4 个预期失败文件退出码也逐一相同：`fet/burn_Error.dig` exit 1 + `Failing: failed (33%)`、`switch/burnError.dig` exit 2 + `failed due to an error` + 短路文案、`switch/burn2Error.dig` exit 2 + 上下拉冲突文案、`transp/crossTestError.dig` exit 1 + Pin 重复消息）。36 个无 `Testcase` 文件全部输出 `no test cases given`、退出码 1（与 Java 实测一致）。快照：`docs/parity/tools/m1_dig_test_progress.json`（`passed=176`，`exit_code_matches=180/180`，4 个非零项的 `expected_exit` 分别为 1/2/2/1）。
  - v0.31 `examples` 回归仍为 **98/98**（退出码一致 98/98，快照 `docs/parity/tools/m1_cli_progress.json`）。`cargo test --workspace` **126 全过**（较 111 新增 14 个自包含集成测试 `crates/digital-components/tests/dig_test_components.rs` + 1 个组件测试）；fmt/clippy `-D warnings`/check_docs/gen_tokens `--check` 全过。
  - `scripts/check_cli_examples.py` 新增字段：`expected_failed`、`exit_code_matches`、`exit_code_mismatches`，`failures[]` 增加 `expected_exit`；原字段 `total/passed/failed/passed_files/failure_reasons` 保持不变。看第二套基线时请读「exit-code parity」，不要把 4 个预期失败当成未修复缺陷。
  - 关键实现与坑（详见 §10.2）：Java `TestExecutor` 在 `model.init()` **之后**才挂 `ERROR_OCCURRED` 监听和 CLI `ErrorDetector`，故 init 期 burn 只关闭模型、随后各行照常比对（`failed (N%)`、退出码 = 失败用例数）；init 后的步进 burn 才报 `failed due to an error` 并被 `ErrorDetector.check()` 二次计错（exit 2）。

- **第二轮 M1 GUI 基础验证（2026-12-24，`6c9c237`）**：
  - `cargo test -p digital-ui`：**10/10** 通过（四主题令牌解析与关键值/布局字号动效字体令牌/主题 lerp 插值/系统明暗默认/配置原子保存往返/损坏文件备份恢复/部分 JSON 默认字段/191 键中英齐备无重复/查找与语言切换）。
  - `python scripts/check_i18n.py`：`ok (191 keys, zh/en parity)`（当前跳过待重写的旧 `main.rs`/`text_input.rs`）；`cargo fmt --all`、`cargo clippy -p digital-ui -p digital-scene --all-targets -- -D warnings`、`check_docs.py`、`gen_tokens.py --check` 通过。
  - 本轮未改 `digital-core`/`formats`/`components`/`cli`，两套 CLI 基线（examples 98/98、dig/test 180/180）未重跑，下次全量回归时确认。

- **CLI 子命令验证（2026-12-23，`a1da6f5`）**：
  - `svg`：v0.31 `combinatorial` 34 个示例默认模式 **33/34** 与 Java 归一化后逐行一致（差异仅 `MultiplyTest.dig`，因未实现 `Seven-Seg-Hex` 图元）；10 个开关（`-ieee`/`-LaTeX`/`-pinsInMathMode`/`-hideTest`/`-noShapeFilling`/`-smallIO`/`-noPinMarker`/`-thinnerLines`/`-highContrast`/`-monochrome`）× `FullAdder`/`Adder8bit`/`CompRC` = **30/30** 一致；省略 `-svg` 生成 `<dig>.svg` 一致；输出为已存在目录时退出码 200 与错误文案一致（注意 Java 失败时会删除该目录）。全语料 `*/*.dig` 探测中 52/123 精确一致，其余主要为未实现的 Seven-Seg/LightBulb/DIL/LAYOUT/Counter 等图元（见 `cli.md` §13）。
  - `stats`：v0.31 `examples` 189 个 `.dig`：**169 精确一致**、19 个因未实现元件 Rust 返回 200（Java 成功）、1 个两边均非 0 且退出码一致、**0 个输出差异**；`-csv` 两个代表电路 2/2 一致。
  - `run`：临时夹具 6/6 一致：无时钟/时钟未 `runRealTime`/两个高频时钟（>500 kHz）→ exit 200 且错误首两行归一化一致；缺失文件 → exit 200；单高频与实时时钟进程均保持运行、stdout 为空。`preloadProgram` 走 `preload_program_memory`（ROM 文件解析/`isProgramMemory` 标记），尚未建立独立对拍夹具。
  - 关键实现/坑（详见 §10.2）：Java `GraphicLineCollector` 用 `HashMap<Style,...>`（Style 无 `equals/hashCode`，按 identity hash 迭代），不同 JVM 运行合并线路径顺序不稳定，对拍脚本将首段合并线路径排序归一化；SVG 字体宽度取自 JDK 27 AWT Dialog 字体度量（`svg_metrics.rs`）；`-LaTeX` 使用 v0.31 `LaTeXFormatter`/`TextFormatLaTeX` 语义（含 `\&`、`\geq\!\!{}`、字号包裹 `{\footnotesize …}` 与 `-pinsInMathMode`）；`-thinnerLines` 用 double 宽度（`6.0*0.7` 输出 `4.199999999999999`）；子电路 CUSTOM 形状解析 `customShape.drawables`/pins/label，Generic 形状使用 `subcircuit_ports` 端口与子电路 `Width`/`backgroundColor`；Decoder/Demultiplexer 使用 DemuxerShape 梯形、Multiplexer 使用 MuxerShape，Switch 区分 `Closed` 大小写，Splitter/BusSplitter 读 `splitterSpreading`；`stats` 的 pull 电阻仅在该网存在真实 Java Node 驱动时计数、开关网仅含 NFET/PFET/FG/TG/Relay 等节点时计数；`run` 在 `model.init()` 后若模型已关闭（如 init 期 burn）直接正常退出 0。

- **UI 重做与 M2–M4 并行补齐验证（2026-12-24，`ba00724`…`98e89d5`）**：
  - `cargo test --workspace`：**575 通过 / 0 失败**（app 68 = 单元 56 + `atomic_save` 12；digital-ui 127；digital-scene 48 = 37 + `text_format` 11；digital-components 71 = 15 + `dig_test_components` 14 + `model_probes` 6 + `peripherals` 36；digital-hgs 58；digital-core 48 = 25 + `data_table` 7 + `noise_oscillation` 6 + `recorder` 10；digital-fsm 43 = 33 + `fsm_core` 7 + `fsm_file_roundtrip` 3；digital-formats 31 = 30 + `corpus_roundtrip` 1；digital-cli 31 = 13 + `cli_golden` 17 + `sup14_timeout` 1；digital-plugin-host 25；digital-hdl 11；digital-analysis 6）。
  - `cargo clippy --workspace --all-targets -- -D warnings` exit 0；`cargo fmt --all -- --check` exit 0；`python scripts/check_docs.py` 通过（11 文件 / 146 ID / 0 错）；`python scripts/check_i18n.py` ok（222 新 UI 键、1634 语言键）；`python scripts/check_lang.py` ok（1634 键、7 语言、zh 100%）；`python scripts/gen_tokens.py --check` 无输出（通过）。
  - 两套 CLI 基线无回归：examples **98/98**、退出码 98/98；dig/test **176/180**、退出码 **180/180**（4 个 Java 预期失败）。
  - 新 UI 真机验证（debug 构建 + 截图 `E:/digital-rs-target/shot_*.png`）：清透·晨/夜、毛玻璃·昼/夜四主题正常渲染（毛玻璃主题窗口亚克力背景生效）；标题栏（渐变 Logo、菜单、文档胶囊、主题切换胶囊、语言、窗口按钮）、标签栏、胶囊工具栏、玻璃左右面板、画布（FullAdder 居中绘制）、状态栏徽标；工具菜单下拉锚定在按钮下方；设置对话框（8 主题卡片分现代/经典两组 + 跟随系统 + 弹簧开关 + 语言）；快捷键/关于对话框；命令面板（搜索、↑↓ 选择、Enter 执行、点击执行）；主题下拉切换并持久化 `config.json`；浮层点击穿透已修复。
  - Windows 打包：`scripts/package.ps1 -GuiSmoke` exit 0（release 2m16s → rcedit → 便携 zip 7.11 MB / 340 项 → NSIS 4.83 MB → 冒烟 CLI passed + GUI 存活 4s）；release `digital-rs.exe CLI test -circ FullAdder.dig` → `unnamed: passed` exit 0；`dist/stage/digital-rs.exe` 版本资源 0.1.0.0。
  - 未验证/遗留：S10 视图组件（波形/测试/FSM/HDL/真值表/数据编辑器/属性对话框/插件管理器/帮助中心）尚未接入 `app.rs` 外壳；`remote.rs`/`update.rs` 未接入；S9 的 `config.rs` 可靠性改动未合并进主树；外设未接入 `.dig` 构建流程；`peripherals::instantiate_peripheral` 未接入 `elements::instantiate`；无 ghdl/iverilog 未真实编译 HDL；`check_cli_commands.py` 未跑完；毛玻璃浅色壁纸观感未验证；CI 未在 GitHub 实跑。

- **视图接线与 S11–S16 并行补齐验证（2026-12-25，`43600da`…`47d7c0d`）**：
  - `cargo test --workspace`：**753 通过 / 0 失败**（app 128 = 单元 116 + `atomic_save` 12；digital-ui 160；digital-scene 48；digital-components 80 = 15 + `dig_test_components` 14 + `model_probes` 6 + `peripherals` 36 + `peripheral_builder` 9；digital-hgs 58；digital-core 48；digital-fsm 43；digital-formats 31；digital-cli 38 = 13 + `cli_golden` 17 + `sup14_timeout` 1 + `svg_shapes` 7；digital-plugin-host 25；digital-hdl 11；digital-analysis 75 = 6 + `analyser_tests` 25 + `builder_tests` 19 + `circuit_builder_tests` 17 + `dependency_tests` 4 + `stats_tests` 4）。
  - `cargo clippy --workspace --all-targets -- -D warnings` exit 0（仅既有 `digital-ui` manifest 未使用依赖 `digital-scene` 警告）；`cargo fmt --all -- --check` exit 0；`python scripts/check_docs.py` 通过（11 文件 / 146 ID / 0 错）；`python scripts/check_i18n.py` ok（446 新 UI 键、1634 语言键）；`python scripts/check_lang.py` ok（1634 键、7 语言、zh 100%）；`python scripts/gen_tokens.py --check` 通过。
  - `python scripts/check_cli_commands.py`（快照 `docs/parity/tools/m1_cli_commands_progress.json` 已重新生成）：`svg` 默认 **34/34 精确**（`MultiplyTest.dig` 的 Seven-Seg-Hex 已补齐）、11 开关 **30/30**、默认输出名与写错误文案一致；`stats` 189 示例 **177 精确**、11 未支持元件、1 同错误、**0 差异**、`-csv` 2/2；`run` **6/6**。全语料 SVG 探测 114/123 精确（剩余 9 个为 Java 中文偏好导致的 Counter/Terminal 短名本地化差异）。
  - 两套 CLI 基线无回归：examples **98/98**、退出码 98/98；dig/test **176/180**、退出码 **180/180**（4 个 Java 预期失败）。
  - 真机冒烟（debug 构建 + 截图 `E:/digital-rs-target/shot_{tests_view2,truth_view_full,tools_menu,palette_test}.png`）：Tests 视图对 `Adder8bit.dig` 显示「1 通过 · 0 失败」行与 Toast；Waveform 视图渲染 `WaveView`（采样 1、信号 out×6、工具条 适应/放大/缩小/清空/关闭）；工具菜单显示 FSM/真值表/HDL/数据编辑器/属性/插件管理/帮助中心/检查更新/远程控制；命令面板 `Ctrl+K` 可打开（"truth" 查询时元件组排在命令前，命令需滚动）。
  - 修复：`remote.rs` 的 `handle_connection` 在 Windows 上 accept 的连接继承监听套接字非阻塞模式，客户端稍晚发送数据时 `read_exact` 立即 `WouldBlock` 并断开；现显式 `set_nonblocking(false)`，并把绑定端口的 remote 单测串行化（25 次并行复跑 0 失败）。
  - 未逐一真机验证：FSM/HDL/真值表/数据编辑器/属性/插件管理/帮助中心 7 个覆盖层的渲染与交互（仅编译 + 控制器单测）；`update.rs` HTTPS 未联网实测；外设运行时 handle 未暴露给 GUI；`FsmView` 缩放按钮仅改状态、未实现拖动；`TruthView` 输入上限 4；`PluginView`/`HelpView` 搜索为根焦点键盘过滤（非 TextInput）。

- **第四轮 S17–S23 并行补齐 + 外壳接线验证（2026-12-25，`4fbbc63`…`2f872d0`）**：
  - `cargo test --workspace`：**944 通过 / 0 失败 / 3 ignored**（app 264 = 单元 252 + `atomic_save` 12；digital-ui 171；digital-scene 48；digital-components 90 = 16 + `dig_test_components` 17 + `model_probes` 6 + `peripherals` 41 + `peripheral_builder` 10；digital-hgs 58；digital-core 48；digital-fsm 43；digital-formats 31；digital-cli 38；digital-plugin-host 25；digital-hdl 28 = `hdl_parity` 17 + `hdl_tests` 11；digital-analysis 92 = 16 + 25 + 19 + 17 + 6 + 4 + 4 + `sup01_throughput` 1；scene 8）。
  - `cargo clippy --workspace --all-targets -- -D warnings` exit 0（仅既有 `digital-ui` manifest 未使用依赖 `digital-scene` 警告）；`cargo fmt --all -- --check` exit 0；`python scripts/check_docs.py` 通过（11 文件 / 146 ID / 0 错）；`python scripts/check_i18n.py` ok（704 新 UI 键、1634 语言键）；`python scripts/check_lang.py` ok（1634 键、7 语言、zh 100%）；`python scripts/gen_tokens.py --check` 通过。
  - `python scripts/check_cli_commands.py`（快照 `docs/parity/tools/m1_cli_commands_progress.json` 已重新生成）：`svg` 默认 **34/34 精确**、11 开关 **30/30**、默认输出名与写错误文案一致；`stats` 189 示例 **188 精确**、**0 未支持**、1 同错误（`hdl/BASYS3_IOs.dig` 两边均 exit 200）、**0 差异**、`-csv` 2/2；`run` **6/6**。`RS_FF`/`RS_FF_AS`/`BitCount`/`Seven-Seg`/`Seven-Seg-Hex`/`SixteenSeg`/`LightBulb`/`AsyncSeq` 落地后 `stats` 从 177 升至 188（`74xx/counter.dig`、`74xx/traficDiodeInv.dig`、`74xx/traficInv.dig`、`combinatorial/MultiplyTest.dig`、`misc/DebugExample.dig`、`generic/modify/Conway/discrete.dig`、`sequential/conway/{cell,descrete}.dig`、`sequential/async/{muller-pipeline,oscillator}.dig` 全部转为精确一致）。
  - 两套 CLI 基线无回归：examples **98/98**、退出码 98/98；dig/test **176/180**、退出码 **180/180**（4 个 Java 预期失败）。
  - 新增/增强测试：`hdl_parity` 17（15 份 Java golden 精确、重命名 16 例、125 文件导出统计 111 成功 / 14 已知缺口、GHDL 6.0.0 与 iverilog 12.0 真实编译仿真 5 个代表电路）；`update::` 19 过 / 3 ignored（3 个 live 联网实测 `--ignored` 通过）；`sup01_throughput` 1（release Adder8bit 14.78 M 节点更新/秒）；`dig_test_components` 17（新增 RS_FF/RS_FF_AS/BitCount/七段数码管）；`peripherals` 41 + `peripheral_builder` 10；app 单元 252（新增 9 个视图控制器单测）。
  - 便携版 zip 重新打包并冒烟：`dist/Digital-RS-0.1.0-portable-win64.zip`（见 §9.7）。
  - 未逐一真机验证：9 个新视图（表达式/外设/测试编辑器/目录测试/查找/自定义图形/通用参数/教程/关闭确认）与 7 个覆盖层的渲染与交互（仅编译 + 控制器单测）；外设视图仅接入仿真 tick 刷新，未做真机点击验证；`update.rs` HTTPS 联网实测通过但 GUI 内更新检查未真机验证；CI 失败原因待推送后确认。

- **第五轮 S24–S29 并行补齐 + Apple HIG 新 UI 合并验证（2026-12-25，`54f7018` + `62e09b5` + `5f706d7` + `119b0b8`）**：
  - `cargo test --workspace`：**1050 通过 / 0 失败 / 3 ignored**（1053 项；app 300 = 单元 278 + bin 3 + `atomic_save` 12 + `nfr_startup` 1 + `sup_bench` 6；digital-ui 181（3 ignored）；digital-scene 49 = 37 + `nfr_5000` 1 + `text_format` 11；scene 8；digital-components 99 = 20 + `dig_test_components` 22 + `model_probes` 6 + `peripheral_builder` 10 + `peripherals` 41；digital-core 54 = 28 + `data_table` 7 + `noise_oscillation` 6 + `recorder` 10 + `sup_samples` 3；digital-formats 33 = 32 + `corpus_roundtrip` 1；digital-fsm 43 = 33 + `fsm_core` 7 + `fsm_file_roundtrip` 3；digital-hdl 33 = 3 + `hdl_parity` 19 + `hdl_tests` 11；digital-hgs 65 = 3 + `control_flow` 14 + `generic_smoke` 12 + `host_interaction` 13 + `sup11_diagnostics` 7 + `values` 16；digital-plugin-host 25；digital-analysis 117 = 16 + `analyser_tests` 25 + `atf_fitter_tests` 8 + `builder_tests` 19 + `circuit_builder_tests` 17 + `core_tests` 6 + `dependency_tests` 4 + `karnaugh_tests` 17 + `stats_tests` 4 + `sup01_throughput` 1；digital-cli 43 = 18 + `cli_golden` 17 + `sup14_timeout` 1 + `svg_shapes` 7）。
  - `cargo clippy --workspace --all-targets -- -D warnings` exit 0（仅既有 `digital-ui` manifest 未使用依赖 `digital-scene` 警告）；`cargo fmt --all -- --check` exit 0；`python scripts/check_docs.py` 通过（11 文件 / 146 ID / 0 错）；`python scripts/check_i18n.py` ok（738 新 UI 键、1634 语言键）；`python scripts/check_lang.py` ok（1634 键、7 语言、zh 100%）；`python scripts/gen_tokens.py --check` 通过。
  - 两套 CLI 基线无回归：examples **98/98**、退出码 98/98；dig/test **176/180**、退出码 **180/180**（4 个 Java 预期失败）。
  - `python scripts/check_cli_commands.py`（快照 `docs/parity/tools/m1_cli_commands_progress.json` 已重新生成）：`svg` 34/34 精确、开关 30/30、`stats` **188/189 精确**（0 未支持、1 同错误、0 差异）、`-csv` 2/2、`run` 6/6。
  - S24：`karnaugh.rs`（2–6 变量卡诺图布局/取反/拖动交换/覆盖分组，17 测试，与 Java oracle 对拍）；`truth_table.rs` 卡诺图分组着色/变量 chip 点击交换/双击取反/拖动交换/5–6 变量固定标签；`truth_view.rs` 单元格 0→1→X 循环/撤销/布局/覆盖/F1 切换；`analysis_view.rs` 速度测试（kHz/周期/耗时/Hz）、最长路径、依赖分析、环路检测（9 测试）；主代理接线 `AnalysisView` 覆盖层 + `Analysis` 命令（工具菜单/命令面板）+ 34 个 i18n 键。
  - S25：HDL 泛型导出 14 文件缺口全修（125/125 语料导出成功，14 个泛型文件 VHDL/Verilog 与 Java v0.31 逐字节一致，8 个新 golden）；`AsyncInfo`/`Model` async API + `AsyncSeq` 读取 `runRealTime`/`Frequency`；`atf.rs` `FitterConfig/FitterResult/FitterError/run_fitter/run_fitter_with_dir`（8 测试）；`toolchain.rs` GHDL/iverilog 探测/编译/仿真辅助（GHDL 6.0.0 编译 9 设计/仿真 7 testbench、iverilog 编译仿真 7 设计全过）；主代理接线 `simulation.rs`（async_mode 在 init 前设置、异步时钟按 `max(100, 1_000_000/frequency)` µs 调 `do_micro_step(false)`、`Clock` 与异步时钟冲突报 `Clock elements can not be used in asynchronous mode.`、async 模式 `step/tick/advance/set_input` 走微步，4 个新测试）；`template.rs` `loadHex` 去尾零；`digital-analysis` re-export fitter 类型。
  - S26：`sup_bench.rs` 6 测试（SUP-03 10k 历史 undo 中位 0.35 ms/p95 0.43 ms；SUP-09 123 例恶意/随机 XML 0 panic；SUP-08 24 例损坏配置 0 panic）；`sup_samples.rs` 3 测试（SUP-04 10M×4 记录 651/774 ms、滚动 1M 窗口 504/526 ms、零拷贝 502×/905×、采样开销 0.17%/0.15%）；`digital-hgs` 多错诊断（`Diagnostic/Severity/Span/Fix`、`parse_program_diagnostics`/`parse_template_diagnostics`/`diagnostics_to_json`，10 错报 10 处，7 测试）；`digital-cli --diagnostics=json`（6 单测，默认输出不变）；`sup_kill_test.py` 200 次强杀 doc/config 各 0 损坏。
  - S27：真机 GUI 验证（新 UI 主界面/6 菜单/命令面板/工具栏/元件库折叠分组/检查器/状态栏/100% 居中、9 个新视图中的 7 个（表达式/外设/自定义图形/通用参数/教程/查找/关闭确认）+ 测试编辑器/测试运行器（布局问题）、7 个覆盖层（FSM/HDL/真值表/数据编辑器/属性/插件管理/帮助中心）、多窗口/演示模式/锁定/收藏/关闭确认/更新检查/外设（Telnet 示例仿真 + 发送 `hello` + Probe）），约 60 张截图 `E:/digital-rs-target/round5_shots/`，报告 `E:/digital-rs-target/round5_gui_report.md`；发现 4 高（H1 交通灯关闭绕过未保存确认、H2 覆盖层关闭后焦点丢失/命令面板打开视图不聚焦、H3 画布吞 Esc 致 F4/F6/F9 无法 Esc 关闭、H4 TestEditor/TestRunner/FindPanel 超出窗口被裁）+ 3 中（M1 主窗口 DPI 二次缩放/新窗口超屏、M2 外设窗口挤出屏幕、M3 卡诺图表头重叠）+ 6 低（L1–L6）。
  - S28：146 ID 逐项核对（`docs/parity/parity-matrix.md` §1 状态列改为「已实现（待验收）/部分/未实现/暂缓」+ 证据/缺口；合计 **65 已实现（待验收）/ 74 部分 / 5 未实现 / 2 暂缓；0 已验收**）；逐 ID 报告 `E:/digital-rs-target/round5_acceptance_report.md`（51 KB）。未实现 5 项：FILE-10（GIF）、EDIT-07（吸管）、EDIT-10（编号/标签工具）、EDIT-11（测量排序）、SIM-12（GlobalValues）；暂缓 PLAT-02/03。
  - S29：`nfr_5000.rs`（5000 元件+5000 导线 release 复测：构建 6.4 ms、裁剪 0.029 ms、draw list 0.35 ms、fit-all 4.32 ms、1000 次命中 131.6 ms）；`nfr_startup.rs`（Conway 无头打开修复前 release 727.3 ms，`compute_pin_names` 缓存修复后 release 复测 **312.8–340.6 ms**（解析 115–130、库 6.3–6.7、模型 154–216、`Simulation::new` 152–174、场景 29–33、首帧 draw 1.4–2.1）；FullAdder 7.0 ms）；`nfr_bench.py`（release 复测 7 次：CLI 启动 33.5 ms / 9.1 MB、FullAdder test 45.5 ms / 9.9 MB、Conway svg 1162.2 ms / 48.0 MB / 6,010,158 B、Conway stats 294.8 ms / 76.1 MB，`all_targets_met=true`）；DPI 契约测试 + IME/快捷键守卫 3 测试；报告 `E:/digital-rs-target/round5_nfr_report.md`。
  - S27 发现并修复（`5f706d7`）：H1 `traffic_light` 关闭改走 `on_window_should_close`（脏文档弹确认）；H2 所有覆盖层 Close 分支置 `refocus_canvas` 在渲染时回焦画布、命令面板执行后 `focus_overlay` 聚焦顶层覆盖层（`active_overlay_focus`，PluginView/HelpView 补 `Focusable`、PeriphView 暴露 `focus_handle`、CommandPaletteDialog 暴露 `input_focus_handle`）；H3 `canvas.rs` 仅在连线/框选/拖动或非选择工具时消费 Esc；H4 `skin::fit_overlay_size` 按视口钳制全部覆盖层尺寸；M1 `app::clamped_window_bounds` 按逻辑像素工作区钳制主窗口与新建窗口（删除 `main.rs` 的 DPI 二次缩放）；M2 `periph_view.rs` `clamp_placement_to_bounds` 用于默认排布/打开/渲染；M3 `truth_table.rs` `kmap_corner_width` 加宽角标/行头列；L1 `TestRunner` 关键字补 `test runner`；L2 收藏提示编号改为按键位；L3 `open_data_editor` 校验存储元件；L4 `probe_rows_from_model` 命名信号排在内部 `out` 之前；L5 `localize_status_note` 本地化导线错误（新键 `status.err_no_out`）；L6 锁定状态栏显示「已锁定」；新增 7 个单测（app 3、commands 1、periph_view 2、truth_table 1）。
  - CI 修复（`e72d0c1`）：`nfr_startup.rs` 内嵌 `SAMPLE_XML` 的 XOr 输出线原接在 (140,20) 而 XOr 输出引脚在 (140,80)，且 And/XOr 有未连接输入引脚（Java `Net.interconnect` 同样报 `err_noOutConnectedToWire`），导致 GitHub runner（无 `D:/digital-ref` 语料）走内嵌示例时 `sample model build failed`；改为 3 个 In + And + XOr + Out、6 条导线全部连接的合法示例，本地模拟无参考路径通过（6 元件/6 导线/105 绘制命令）。
  - 性能修复（`119b0b8`）：`dig.rs` 无 XStream `reference` 属性时走无路径快速解析（`read_attrs_plain`/`attr_value_plain`，跳过 `child_paths` 逐节点路径分配；含 reference 保持原路径）；`document.rs` undo/redo 用 `mem::replace` 交换 XML 根不再克隆整棵树；release `sup_bench`：2000 元件文档 undo p95 32.6→**3.2 ms**、redo **4.5 ms**（≤16 ms 预算达标），10k 编辑 32 元件文档 undo p95 0.56→**0.062 ms**；新增 2 个 `dig.rs` 单测。
  - 主代理其他：合并 `digital-rs-theme` Apple HIG 新 UI（`54f7018`，系统色主题/SF Symbols 风格图标/交通灯标题栏/可折叠元件库/100% 缩放居中）并删除 `C:\digital-rs-theme` 与 `E:\digital-rs-theme-target`；9 个缺失元件实例化（Div/BarrelShifter/ROMDualPort/SwitchDT/Button/DipSwitch/RGBLED/PolarityAwareLED/ButtonLED，`dig_test_components` 17→22）；BitSelector 引脚顺序对齐 Java `BitSelShape`（`sel,in,out`，BitSelect/BitSelect2 VHDL+Verilog 与 Java 逐字节一致）；剪贴板导线按引脚坐标筛选 + `ClipboardFragment::from_xml/to_xml`；`.fsm`/`.tru` 启动参数与拖放/最近文件打开路由；12px 最小字号（菜单快捷键/元件库分类/状态栏/画布标签与引脚名）；`digital-scene/draw.rs` 元件名 13px、标签/引脚名 12px。
  - 便携版 zip 重新打包并冒烟：`dist/Digital-RS-0.1.0-portable-win64.zip`（10.92 MB；解压复测 `CLI test -circ examples/combinatorial/FullAdder.dig` → `unnamed: passed` exit 0、`CLI stats -dig examples/sequential/conway/Conway.dig` exit 0；GUI 冒烟 4s 存活）。
  - GitHub Actions CI：`54f7018`、`e72d0c1`、`14c5982` 全步骤 success（fmt/clippy/docs+i18n/test/release/package/upload）；`62e09b5`、`043fcea` 因 `nfr_startup` 内嵌示例在无 `D:/digital-ref` 语料的 runner 上模型构建失败（已由 `e72d0c1` 修复）。

**尚未验证（接手者注意）**：

- SUP-01…18 的验收指标目前都是**目标值**，尚未实测（M4 同机实测后回填 `design/surpass.md` §3 与 §4；任何未达标项须记录实测值、差距原因与后续计划）。

- GPUI spike 的**真实环境验收**全部未做：真实 Windows 微软拼音 IME 组合输入、原生打开/保存对话框点击、系统剪贴板往返、完整快捷键/撤销链、真实显示器上 5000/5000 元件 60 fps（M0 清单，M4 前必须补；M1 的 TextInput/画布也要真机试）。
- `.github/workflows/ci.yml` 从未在 GitHub 上运行（origin 已配置但 Actions 首跑未核验；Q10）；NSIS 安装包未做。macOS/Linux 打包/签名/公证已按用户 2026-12-22 决定**暂缓**（PLAT-02/03，不属于当前验收范围）。
- release 构建下 `windows_subsystem = "windows"` 不弹控制台未实测。
- master `src/main/dig` 的 198 个非 lib 示例未用 jar 跑基线（含 master 新增 10 个示例；其中 `test/CounterWithTest.dig` 有 `Failing` 标签）。
- `docu/*.pdf` 随包分发的许可证核对（Q8）；SVG 图元覆盖仍有长尾：`Seven-Seg`/`Seven-Seg-Hex`、`LightBulb`、74xx 的 `DIL`/`LAYOUT` 芯片形状、`Counter`/`CounterPreset` 等尚未实现（`svg` 全语料 123 个中 52 个精确一致；combinatorial 33/34）。
- 中文/英文之外语言的 CLI 文案未实跑（仅按 `lang_*.xml` 核对）；CLI 当前文案仍固定英文。

**第六轮（2026-12-26，`3ce4026`）已验证**：

- `cargo test --workspace` **1215 通过 / 0 失败 / 3 ignored**（65 个测试二进制；第五轮 1050 通过）；`cargo clippy --workspace --all-targets -- -D warnings` exit 0；`cargo fmt --all -- --check` exit 0。
- `check_docs.py`（14 文件/146 ID/0 错）、`check_i18n.py`（914 新 UI 键、1634 语言键、zh/en 占位符一致）、`check_lang.py`（1634 键 7 语言 zh 100%）、`gen_tokens.py --check` 通过。
- 两套 CLI 基线：examples **98/98**（退出码 98/98）；dig/test **退出码 180/180**（4 个 Java 预期失败精确复现）。
- `check_cli_commands.py`：`svg` 34/34 精确、开关 30/30、`stats` **188/189 精确**（0 未支持、1 同错误、0 差异）、`-csv` 2/2、`run` 6/6；快照已更新。
- release NFR 复测：`nfr_startup` Conway 342.9 ms（解析 112.5、库 6.8、模型 167.9、`Simulation::new` 181.7、场景 39.6、draw 2.2）/ FullAdder 7.8 ms；`nfr_5000` 构建 7.4 ms、裁剪 0.048 ms、draw 0.40 ms、fit-all 4.21 ms、1000 命中 134.8 ms；`nfr_bench.py`（7 次）CLI 启动 42.4 ms、FullAdder test 65.2 ms（≤150 达标）、Conway svg 1246.4 ms、Conway stats 309.9 ms（≤500 达标）、`all_targets_met=true`；`sup_bench` release 2000 元件 undo p95 4.9 ms / redo 4.5 ms（≤16 ms 达标）、10k 编辑 undo p95 0.061 ms。
- 便携版 zip 重新打包并解压复测：`dist/Digital-RS-0.1.0-portable-win64.zip`（11.52 MB）；解压后 `CLI test -circ examples/combinatorial/FullAdder.dig` → `unnamed: passed` exit 0、`CLI stats -dig examples/sequential/conway/Conway.dig` exit 0；GUI 冒烟存活 4s；真机截图确认左侧元件库「图标 + 中文名 + 英文短名」（`E:/digital-rs-target/round6_shots/r6_*.png`）。

### 9.3 当前待办（下一步）

1. **两套测试基线均已完成对齐**：v0.31 `examples` `CLI test` **98/98** 通过；master `dig/test` 180 个带测试文件**退出码 180/180 与 Java 一致**（176 通过 + 4 预期失败），36 个无测试文件退出码均为 1（`6fe1b2d`）。
2. **CLI 四个子命令已落地（`a1da6f5`）**：`test` 98/98 与 `dig/test` 退出码 180/180；`svg`/`stats`/`run` 已实现并有 `scripts/check_cli_commands.py` 快照（`svg` combinatorial 33/34、开关 30/30；`stats` 169/189 精确、19 未支持元件；`run` 6/6）。剩余为 SVG 形状覆盖长尾（Seven-Seg/Seven-Seg-Hex、DIL/LAYOUT 芯片、Counter 等）与 Rust 侧黄金 CLI 集成测试，随 M2/M3 补。
3. **UI 重做已落地（`ba00724`）**：八主题两族（清透·晨/夜、毛玻璃·昼/夜 + 经典墨线/石墨/蓝图/荧光）、玻璃皮肤外壳、交互动效、命令面板/设置/快捷键/关于/Toast、主题切换持久化；真机截图验证（详见 §9.2、§9.5）。
4. **M2–M4 功能并行补齐（`8f968ef`…`98e89d5`）**：core 波形/数据表/噪声诊断/文本格式化、components 引脚几何 + 外设模型 + WASM 插件宿主、FSM、analysis 核心、HDL/HGS、CLI ROM 导入/PNG/ZIP/表格导出/并行测试、打包/CI/基准/原子保存测试；`cargo test --workspace` 575 通过。
5. **2026-12-25 已完成（`43600da`…`47d7c0d`）**：8 个视图控制器接入 `app.rs` 外壳（FSM/HDL/真值表/数据编辑器/属性/插件管理/帮助中心/波形）、Tests 视图真实运行、仿真波形记录、远程控制与检查更新接入；S11 analysis（真值表分析/依赖/统计/电路生成/GAL/ATF，75 测试）；S12 SVG 图元长尾（svg 34/34、stats 177/189、run 6/6）；S13 外设接入 `.dig` 构建；S14 config 可靠性 + remote 幂等关闭；`cargo test --workspace` 753 通过。详见 §9.2 与 §9.6。
6. **2026-12-25 第四轮已完成（`4fbbc63`…`2f872d0`）**：S17–S23 并行补齐（表达式/真值表增强、外设运行时句柄与 `PeriphView`、视图细节打磨、测试编辑器/目录测试运行器、查找替换/视图收藏/锁定模式、自定义图形/通用参数/教程、HDL 对拍与 update HTTPS/bench 实测）；主代理实现 `RS_FF`/`RS_FF_AS`/`BitCount`/`Seven-Seg`/`Seven-Seg-Hex`/`SixteenSeg`/`LightBulb`/`AsyncSeq`（`stats` 188/189 精确、0 未支持）并把全部新视图接入 `app.rs` 外壳（命令面板新命令与按组最高分排序、F1/F4–F9/F11 与 Ctrl+0..9 收藏、未保存关闭确认、多窗口、演示模式、锁定、拖放打开、外设视图刷新）；`cargo test --workspace` 944 通过。详见 §9.2 与 §9.7。
7. **2026-12-25 第五轮已完成（`54f7018` + `62e09b5` + `5f706d7` + `119b0b8`）**：S24 卡诺图/AnalysisView、S25 HDL 泛型导出/AsyncSeq/ATF fitter、S26 SUP 无头验证与 HGS 多错诊断、S27 真机 GUI 验证（发现并修复 H1–H4/M1–M3/L1–L6）、S28 146 ID 验收核对（69/70/5/2/0）、S29 NFR 基准；主代理合并 Apple HIG 新 UI 并删除 digital-rs-theme、修复新 UI 居中、AsyncSeq 接线、`compute_pin_names` 缓存、9 个缺失元件、BitSelector 引脚顺序、剪贴板导线、`.fsm`/`.tru` 启动参数、AnalysisView 接线；`cargo test --workspace` 1050 通过。详见 §9.2 与 §9.8。
8. **下一步（按优先级）**：
   - 5 个未实现 ID：FILE-10（GIF 导出）、EDIT-07（吸管）、EDIT-10（编号/标签工具）、EDIT-11（测量排序）、SIM-12（GlobalValues）；以及 S28 报告中的高优先缺口（GUI SVG/PNG/ZIP 导出入口、最近文件菜单、设置对话框 ~20 项、F6 数据表/Data 图、B/G/F7 断点、实时时钟 GUI、FSM 运行高亮接线、TEST-03 行恢复、Transitions UI、ATF 导出 UI、WASM 示例插件/迁移指南、CLI 7 语言、docu PDF 随包、tag/CHANGELOG）。
   - 真机验收：SUP-06 60 fps/首窗 260 ms、SUP-17 微软拼音/200% DPI/Narrator、SUP-16 标签/命令面板计时；`nfr_startup` release 复测（重建 release 后）。
   - 继续等待用户评审项（视觉稿、D-01…D-04、Q1/Q12/Q13 等，见 §11）；未答复项仍按临时默认推进。

9. **2026-12-26 第六轮已完成（`3ce4026`）**：S30 编辑主链路、S31 GUI 外壳与对话框、S32 仿真交互（断点/实时时钟/F6 数据表/测量图/GlobalValues）、S33 FSM/TEST/编号/统计/外设持久化、S34 WASM 示例插件/External 协同仿真/工具链菜单/CLI 7 语言、S35 GIF 导出/真值表新建重排/JK 方程/MINIMIZED + SVG 导入；主代理接线全部新模块与命令，左侧元件库改为图标 + 中文名 + 英文短名；`cargo test --workspace` 1215 通过；146 ID 核对更新为 **103 已实现（待验收）/ 41 部分 / 0 未实现 / 2 暂缓 / 0 已验收**。详见 §9.2 与 §9.9。
10. **下一步（按优先级）**：
    - 剩余 41 个部分实现 ID 的缺口（见 `docs/parity/parity-matrix.md` §1 与 §9.9）：GUI 菜单/工具栏/元件树/对话框长尾、EDIT-03 自动连线、EDIT-06 粘贴为新窗口、SIM-07 Data/ScopeTrigger 元件实例化、SIM-05 Stop 元件、ANALYSE-04 JK 方程 UI、ANALYSE-09 ATF GUI、FSM-03 OptimizerDialog、EXT-03 ATF GUI、I18N-05 字体缩放、PLAT 文件关联/发布流程。
    - 真机验收：SUP-06 60 fps/首窗 260 ms、SUP-17 微软拼音/200% DPI/Narrator、SUP-16 标签/命令面板计时；第六轮新增视图（导出/错误/数据表/测量图/统计/文本提示）与命令（B/G/F7/F6/导出/统计/编号/工具链）真机点击验收。
    - 继续等待用户评审项（视觉稿、D-01…D-04、Q1/Q12/Q13 等，见 §11）；未答复项仍按临时默认推进。

### 9.4 未完成工作树快照（2026-12-23 · 另一编辑器额度耗尽中断，接手必读）

> **已解决（2026-12-23）**：本节记录的 WIP 已由 `49a4e12` 完成接线与验证（`Model`/`elements`/`testing_executor` 见 §9.1），保留原文仅作历史线索。

> **已提交部分干净**：`HEAD = origin/main = a954e77`，87/98 通过、47 测试全过。以下仅存在于本地工作树，**尚未提交、当前不可编译**；接手者先按本清单收尾，再跑验证、提交、推送。

**工作树状态**
- `M crates/digital-core/src/model.rs`（+218/-3）
- `M crates/digital-components/src/elements.rs`（+94/-1）
- `?? .security/scan-config.json`（内容仅 `{"scanTimeoutMinutes": 30}`，与功能无关，提交前确认是否忽略/保留）

**WIP 已完成的代码（目标：解锁 `processor/HDLExample.dig`、`processor/ProcessorTest.dig` 的 `init`/`memory`/`program`/`valueIsProbe`/`Reset` 语义）**
- `model.rs`：
  - 新增 `SignalSetter`（`None`/`Drive`/`Node(NodeId)`）与 `SignalRegistration`（按注册顺序保存，Java `Model.getSignalSetter` 取首个同名信号）、`ResetRef { id, invert_out }`。
  - `Signal::set_value_hz` 公开 `apply`，供 probe setter 发布输出。
  - `Node` trait 新增 5 个默认方法：`is_program_memory()`、`set_program_memory(&[u64])`、`ram_label()`、`set_ram_word(addr, value)`、`set_probe_value(&mut [Signal], value, high_z) -> CoreResult<Vec<SignalId>>`（对应 Java `ProgramMemory`、`RAMInterface`、`Signal.Setter`）。
  - `Model` 新增 `registered_signals`、`resets` 字段；`register_signal()`、`add_probe_signal()`、`add_reset()`；`set_signal_by_name()`（getName 不 trim、首个匹配只读则返 `Ok(false)`）、`program_memory_nodes()`、`set_program_memory()`、`ram_nodes()`、`set_ram_word()`；`add_input` 注册 `Drive`、`add_output`/`add_test_output`/`add_clock` 注册 `None`。
  - `init_noise()` 在首个 `do_step_internal(noise)` 后释放 `resets`（按 `invert_out` 驱动一次并无噪声 `do_step_internal(false)`），对应 Java `Model.resets` / `Reset.clearReset`。
- `elements.rs`：
  - `DffNode`、`FfBitNode`、`CounterNode` 实现 `set_probe_value()`（更新内部状态并发布 Q/QN 或 out/ovf）。
  - 新增辅助 `attr_is_program_memory(a)`（`label().contains("PROGRAM MEMORY") || bool_or("isProgramMemory", false)`）与 `data_field_set()`（扩容 `max(addr*2, 32)`，对齐 Java `DataField.setData`）。
  - `RamDualPortNode` 增加 `label`/`is_program_memory` 字段，并实现 4 个 trait 方法（`is_program_memory`、`set_program_memory`、`ram_label`、`set_ram_word`）。
  - `EepromNode` 结构体已增加 `label`/`is_program_memory` 字段，但**方法未实现**。

**中断点（精确报错）**：`cargo check --workspace --all-targets` 报 2 个 `E0063`：
- `crates/digital-components/src/elements.rs:1586` `RamDualPortNode` 初始化缺 `is_program_memory`、`label`
- `crates/digital-components/src/elements.rs:1644` `EepromNode` 初始化缺 `is_program_memory`、`label`

**尚未接线（全部新 `Model` 接口目前 0 个调用点）**：
1. 补两处初始化字段，并给 `EepromNode` 补 4 个 trait 方法（以及 `RamSinglePortSelNode`/`RegisterNode` 的 `ram_label`/`set_ram_word`/`set_probe_value`）。
2. `builder.rs`：创建 `Reset` 时调 `model.add_reset()`；为带 `Label` 的 `Register`/`D_FF`/`Counter` 按 Java `registerNodes` 调 `model.add_probe_signal()`；为 RAM/ROM 节点传入 `label` 与 `is_program_memory`。
3. `testing_executor.rs`：`init <name>=...` 改调 `model.set_signal_by_name()`；`memory <label>(addr)=...` 调 `ram_nodes()` + `set_ram_word()`；`program(...)` 调 `program_memory_nodes()` + `set_program_memory()`，替换原先 `err_noMemoryFound`/`err_noRomFound` 占位。
4. 元件缺口仍在：`Mul`、`Neg`、`Reset`、`RAMSinglePort`、`GraphicCard`（`pins.rs` + `elements.rs`）。
5. Java 参考：`de/neemann/digital/core/{arithmetic/Mul.java,arithmetic/Neg.java,wiring/Reset.java,memory/ProgramMemory.java,memory/RAMInterface.java,memory/RAMSinglePort.java,memory/Register.java}`，GUI 侧 `gui/components/graphics/GraphicCard.java`；初始化语义见 `core/Model.java` 与测试向量执行器。

**接手纪律**：先 `cargo check` 恢复可编译 → 补接线 → 跑 §9.3 的全套验证与 98 文件 sweep → 再提交；提交信息**必须用中文**（§1 第 6 条）。

### 9.5 第二轮 M1 GUI + M2–M4 并行推进交接快照（2026-12-24 晚 · 另一编辑器接管必读）

> **已提交并推送 `main`，工作树干净（除未跟踪 `.security/`，不要提交/改动）**：`HEAD = 98e89d5`。本轮 8 个中文提交：`ba00724`（UI 重做）、`8f968ef`（core 波形/数据表/诊断/文本格式化）、`e76a945`（元件引脚几何/外设/WASM 插件宿主）、`a63b269`（FSM）、`af82882`（analysis 核心）、`00c4795`（HDL/HGS）、`c53726b`（CLI/formats）、`98e89d5`（打包/CI/基准/原子保存测试）。10 个子代理已全部结束并收敛，成果均已在上述提交中。

**本轮已落地（可直接使用的 API / 入口）**
- **UI 重做（`ba00724`）**：
  - `docs/design/tokens.json` 扩为 8 主题：现代族 `ClearLight`（清透·晨）/`ClearDark`（清透·夜）/`FrostLight`（毛玻璃·昼）/`FrostDark`（毛玻璃·夜），`style=clear|frost`、`backdrop=opaque|blurred`；经典族 `Inkline/Graphite/Blueprint/Phosphor` 保留。`ThemeChoice::{System,ClearLight,ClearDark,FrostLight,FrostDark,Inkline,Graphite,Blueprint,Phosphor}`，`System` 解析到清透晨/夜。`scripts/gen_tokens.py --check` 通过。
  - `crates/app/src/skin.rs`：环境渐变/光晕（`ambient_backdrop`）、玻璃面板/浮层/胶囊（`glass_*`/`pill_group`）、三级柔和阴影（`shadow_*`）、淡入上滑（`fade_slide_in`/`fade_in`）、弹簧悬停/宽度/滑块（`spring_*`）、运行脉冲点（`pulse_dot`）、`hover_key`/`alpha`/`mix`/`swatch`。
  - `crates/app/src/app.rs`：新外壳（36px 自绘标题栏：渐变 Logo、菜单、文档胶囊、主题切换胶囊、语言、窗口按钮；标签栏、胶囊工具栏、玻璃左右面板、画布、状态栏徽标）；`overlay_scrim` 与下拉容器 `stop_propagation` 修复点击穿透；菜单/主题下拉锚定按钮下方。
  - `crates/app/src/dialogs.rs`：命令面板（搜索/↑↓/Enter/点击）、设置（8 主题卡片分现代/经典两组 + 跟随系统 + 弹簧开关 + 语言）、快捷键、关于、Toast。
  - `crates/app/src/canvas.rs`：`pending_fit`（`Shell::new` 调 `fit`，启动即适配视图）；`main.rs` 用 `GetDpiForSystem` 计算逻辑尺寸并居中（GPUI 0.3 Windows display bounds 为物理像素）；毛玻璃主题启用窗口 Blurred 亚克力背景，画布底色用 `window_tint`。
  - `crates/app/src/document.rs`：并发原子保存竞态修复（`temp_sibling_path` 加 pid+序号+时间戳唯一后缀，仅删自己创建的 tmp，rename 重试 8 次）；`crates/app/tests/atomic_save.rs` 12 项故障注入测试。
  - `crates/app/src/commands.rs`：`theme_commands` 9 项（System + 8 主题）+ `ThemeClearLight/ThemeClearDark/ThemeFrostLight/ThemeFrostDark` 命令；工具菜单新增「打开设置」；主题切换 Toast 显示主题名。
  - `crates/digital-ui`：`i18n_data.rs`（7 语言 1634 键，`scripts/gen_i18n_data.py` 生成）、`help.rs`/`help_data.rs`（离线帮助中心，`scripts/gen_help_data.py` 生成）、`value_format.rs`（数值格式）、`remote.rs`（远程控制协议）、`update.rs`（更新检查）、`widgets.rs` + `views/**`（视图组件库，**尚未接入 `app.rs`**）。`scripts/check_lang.py` 校验 7 语言键齐备（zh 100%）。
- **core/scene（`8f968ef`）**：`digital-core::recorder`（列式分块环形缓冲、版本化零拷贝快照、触发条件、ValueTable 导出）、`digital-core::data`（数据表模型 + CSV 读写）、`model` 的 SplitMix64 可设种子噪声与振荡诊断报告（周期/振荡节点/增长节点）；`digital-scene::waveform`（时间轴刻度、信号行布局、阶梯/总线波形、双光标测量、事件表与统计）、`digital-scene::text_format`（`~` 上划线、`_` 下标、`^` 上标、`$` 数学、转义与命令符号）。
- **components/外设/插件（`e76a945`）**：`pins.rs` 补齐 Div/BarrelShifter/BitCount/RS_FF/Button/DipSwitch/七段/LED/矩阵/VGA/Keyboard/MIDI/Telnet/External 端口位宽与引脚几何 + DIL/LAYOUT 布局信息；`peripherals.rs` 实现 Terminal/Keyboard/VGA/GraphicCard/LedMatrix/Telnet/MIDI/RotEncoder/StepperMotor 纯逻辑与 Node 模型及统一实例化入口（`tests/peripherals.rs` 36 项）；`digital-plugin-host`（`plugin.toml` 清单、ABI 1、wasmi 沙箱 fuel/内存上限/无 host import/SHA-256 校验、插件注册表安装/启停/卸载/热重载、`PluginNode`，25 项测试）。
- **FSM（`a63b269`）**：`digital-fsm` 模型、`.fsm` 无损读写（保留未知属性/子元素、Java Float 表示、条件缺失区分）、`value_parser`/`expr`（多 bit 总线、Java 运算符与隐式 AND、let）、`transition_table`/`qm`/`truth_table`、`optimizer`/`permute`/`transitions`（状态编码优化可取消并行、排列枚举、迁移测试生成）、`editor`/`svg`/`model`/`demos`（视图变换、拖拽/新建迁移、三种自动布局、SVG 导出、内置示例）。
- **analysis（`af82882`）**：`truth_table`（TruthTable/BoolTable、自动命名、CSV/LaTeX/Hex/TestCase 导出、`.tru` 往返）、`expression`（AST、Parser/Tokenizer 含 let/多表达式/Unicode 运算符、9 种格式化器、LaTeX、NAnd/NOr/NInputs 修改器）、`quinemc`（QuineMcCluskey、素项选择器 Default/BruteForce/LargestFirst、IndependentChecker、TableReducer，与 Java oracle 对拍）、`misc`（LabelNumbering、SplitPinString）。
- **HDL/HGS（`00c4795`）**：`digital-hdl`（HDL 模型与优化管线、VHDL/Verilog 生成器与 testbench、`skipHDL`、时钟分频、External/ExternalFile 与 stdio 协议、GHDL/iverilog 工具链配置与 67 个内嵌模板）；`digital-hgs` 模板模式 `<? ?>`/`<?= ?>`/`<?- -?>`、内建函数、运行期错误行号、`loadFile`/`loadHex` 宿主接口与模板宿主（elem 属性、`vhdl.*` 函数、generics）。
- **CLI/formats（`c53726b`）**：`digital-formats::importer`（Logisim hex、Intel HEX、raw binary、DataField 与文件定位）、`png_export`（resvg 0.49 + tiny-skia 渲染 SVG 为 PNG 1×/2×）、`zip_export`（手写 stored ZIP + CRC32，递归子电路与外部文件、MANIFEST）、`table_export`（三态/真值表 CSV/Hex/LaTeX/TestCase 导出与 QMC 素项）；`digital-cli` 新增 `--jobs/--timeout/--report=json|junit/--fail-fast`、目录测试运行器、`--lang`/`DIGITAL_LANG`、SVG 像素尺寸导出与 `tests/cli_golden.rs` 17 项、`tests/sup14_timeout.rs`。
- **打包/CI（`98e89d5`）**：`packaging/`（NSIS 安装器按用户安装、可选 `.dig` 关联、卸载、图标、README、`smoke.ps1`）、`scripts/package.ps1`（release → rcedit 图标/版本 → NSIS → 便携 zip → 冒烟）、`scripts/bench.py`、`.github/workflows/ci.yml`（fmt/clippy/docs/tokens/i18n 门禁、测试、release 打包与产物上传）。

**验证（本轮全部通过）**
- `cargo test --workspace`：**575 通过 / 0 失败**（app 68、digital-ui 127、digital-scene 48、digital-components 71、digital-hgs 58、digital-core 48、digital-fsm 43、digital-formats 31、digital-cli 31、digital-plugin-host 25、digital-hdl 11、digital-analysis 6）。
- `cargo clippy --workspace --all-targets -- -D warnings` exit 0；`cargo fmt --all -- --check` exit 0；`python scripts/check_docs.py`（11 文件/146 ID/0 错）；`python scripts/check_i18n.py` ok（222 新 UI 键、1634 语言键）；`python scripts/check_lang.py` ok（1634 键、7 语言、zh 100%）；`python scripts/gen_tokens.py --check` 通过。
- 两套 CLI 基线：examples **98/98**、退出码 98/98；dig/test **176/180**、退出码 **180/180**（4 个 Java 预期失败）。
- 真机截图（`E:/digital-rs-target/shot_{clear_light,clear_dark,frost_light,frost_dark,settings,shortcuts,about,palette,theme_menu,menu,switch_frost}.png`）：四现代主题、标题栏/标签栏/工具栏/玻璃面板/画布/状态栏、工具菜单、设置/快捷键/关于/命令面板/主题下拉切换并持久化 `config.json`。
- 打包：`scripts/package.ps1 -GuiSmoke` exit 0；`dist/Digital-RS-0.1.0-setup.exe`（4.83 MB）、`dist/Digital-RS-0.1.0-portable-win64.zip`（7.11 MB，340 项）；release `digital-rs.exe CLI test -circ FullAdder.dig` → `unnamed: passed` exit 0；`dist/stage/digital-rs.exe` 版本资源 0.1.0.0。

**尚未接线 / 遗留缺口（按优先级）**
1. **S10 视图组件未接入外壳**：`crates/digital-ui/src/views/**` 与 `widgets.rs`（波形/测试/FSM/HDL/真值表/数据编辑器/属性对话框/插件管理器/帮助中心）已实现并有测试，但 `app.rs` 中对应视图仍是占位或未接线；菜单/工具栏/命令面板需补入口。
2. **`remote.rs`/`update.rs` 未接入 `app.rs`**（GUI-10 远程控制 TCP、GUI-09 检查更新；`update.rs` HTTPS 未联网实测）。
3. **S9 的 `config.rs` 可靠性改动未合并进主树**：主树 `config.rs` 为 8 主题版本（仅含 `ThemeChoice` 扩展）；S9 的未知键保留、损坏备份、`ConfigLoadReport` 等改动需重新合并并补测试。
4. **外设未接入 `.dig` 构建流程**：`peripherals::instantiate_peripheral` 未接入 `elements::instantiate`；`StepperMotor invertOutput` 默认值应为 `true`（S1 报告）。
5. **S4 剩余 ANALYSE 项**：ANALYSE-01/05/07/08/09/11 未完成，ANALYSE-04/10 部分完成（卡诺图、生成电路、GAL/ATF、依赖分析、速度测试）。
6. **S1 剩余元件/SVG 图元长尾**：Seven-Seg-Hex、DIL/LAYOUT 芯片、Counter 等；`scripts/check_cli_commands.py` 未跑完，快照需更新。
7. **S5 环境无 ghdl/iverilog**：生成的 VHDL/Verilog 未真实编译；EXT-01/02 协同仿真未实测。
8. 真实 Windows IME/原生对话框/剪贴板/60fps 验收未做；SUP-01…18 同机实测未回填；CI 未在 GitHub 实跑；毛玻璃浅色壁纸观感未验证。

**环境与纪律提醒**：cargo 前设 `$env:CARGO_TARGET_DIR='E:\digital-rs-target'; $env:PATH="C:\Users\zhang\.cargo\bin;$env:PATH"`；Java oracle `D:\digital-ref\Digital-v0.31\Digital\Digital.jar`，参考源码只读 `D:\digital-ref\Digital`；设备频繁掉线（约 10–30 分钟一次），后台操作可能被中断，重连后先查 op 状态与日志；禁止改 `.security/scan-config.json`；进入 M4 或遇到改变旧可观察行为前必须向用户确认 D-01…D-04 与 §11 的 Q 项；视图代码禁止裸色值/魔法数（用 `Theme` 令牌），所有 UI 文案走 `digital_ui::t`，中文优先；Git 提交信息必须中文；NSIS 脚本需 UTF-8 BOM；bash heredoc 大脚本会被截断，长脚本用 write 工具写文件再执行。

### 9.6 第三轮：视图接线 + S11–S16 并行补齐交接快照（2026-12-25 凌晨 · 另一编辑器接管必读）

> **已提交并推送 `main`，工作树干净（除未跟踪 `.security/`，不要提交/改动）**：`HEAD = 47d7c0d`。本轮 6 个中文提交：`43600da`（analysis：真值表分析/依赖/统计/电路生成/GAL/ATF）、`4f95151`（CLI SVG 图元长尾 + 快照）、`c242a80`（外设接入实例化）、`c1ed16c`（config 可靠性 + remote 幂等关闭）、`42f2554`（app 视图接线 + 测试运行/波形/远程/更新）、`47d7c0d`（remote Windows 阻塞模式修复 + 端口测试串行化）。6 个子代理（S11–S16）全部结束并收敛。

**本轮已落地（可直接使用的入口）**
- **视图控制器（`crates/app/src/*_view.rs`，约 7200 行、60 单测）**：`FsmView`（状态机编辑器：状态/迁移编辑、自动布局、SVG 导出、生成迁移表/计数器电路）、`HdlView`（VHDL/Verilog 导出与 testbench）、`TruthView`（真值表分析当前电路、由真值表生成电路）、`DataView`（数据编辑器：Data 属性 ↔ bytes）、`AttrView`（属性对话框：全部属性作为 Text 字段写回 `set_element_attribute`）、`PluginView`（插件管理器：安装/启停/卸载/热重载）、`HelpView`（离线帮助中心搜索）、`WaveView`（波形视图：时间轴/信号行/光标/缩放/适应/清空）。
- **外壳接线（`app.rs`/`commands.rs`/`simulation.rs`）**：`CommandId` 新增 `FsmEditor/HdlExport/TruthTable/DataEditor/Attributes/PluginManager/HelpCenter/CheckUpdate/RemoteControl`（工具/帮助菜单 + 命令面板 + 关键词）；`any_overlay_open`/`close_overlays`/`set_language` 覆盖全部视图；覆盖层统一 `overlay_scrim + fade_slide_in/fade_in`；`ViewMode::Waveform` 渲染 `WaveView` 实体；`Simulation` 集成 `Recorder`（`MAX_RECORD_SAMPLES=4096`、`MAX_RECORD_SIGNALS=64`，按元件标签+引脚命名信号，`recorder_snapshot/clear_recorder/set_recording`）；Tests 视图用 `parse_test` + `create_model_with_testcase_generic` + `run_test` 真实运行并显示行结果（`TestResult::row_results`）；`toggle_remote` 用 `RemoteServer` + thread_local `Simulation` 后端；`check_update`/`poll_update` 后台线程 + mpsc。
- **S11 `digital-analysis`**：`analyser`（`ModelAnalyser`/`analyse_truth_table`）、`dependency`、`stats`、`builder/{circuit,gal,atf,cupl,jedec,pinmap,collector}`（`build_circuit_from_truth_table`/`circuit_to_dig_xml`）；测试 75。
- **S12 `digital-cli` SVG**：`svg.rs` +1418/-132、`svg_metrics.rs` Unicode 宽度表、`tests/svg_shapes.rs` 7 项；`svg` 34/34、`stats` 177/189、`run` 6/6；全语料 114/123（剩余 9 个为 Java 中文偏好导致的 Counter/Terminal 短名差异）。
- **S13 `digital-components`**：`elements::instantiate` 优先 `peripherals::instantiate_peripheral`（删除旧 TerminalNode/GraphicCardNode）；`StepperMotor invertOutput` 默认 true；`tests/peripheral_builder.rs` 9 个 `.dig` 集成测试；共 80 测试。
- **S14 `digital-ui`**：`config.rs` 未知键保留（`extra`）、`ConfigLoadReport`/`load_with_report`、`corrupt_backup_path`、`write_atomic`；`remote.rs` `shutdown` 幂等 + `stop`；`lib.rs` 导出 `remote`/`update` 与 `ConfigLoadReport`；共 160 测试。
- **i18n**：`i18n.rs` 新增约 230 键（共 446 新 UI 键；`check_i18n.py` ok）。

**验证（本轮全部通过）**
- `cargo test --workspace`：**753 通过 / 0 失败**；`cargo clippy --workspace --all-targets -- -D warnings` exit 0；`cargo fmt --all -- --check` exit 0；`check_docs.py`（11 文件/146 ID/0 错）、`check_i18n.py`（446 新 UI 键、1634 语言键）、`check_lang.py`、`gen_tokens.py --check` 通过。
- `check_cli_commands.py`：`svg` 34/34 精确、开关 30/30、`stats` 177/189 精确（11 未支持、0 差异）、`run` 6/6；快照 `docs/parity/tools/m1_cli_commands_progress.json` 已更新。
- 两套 CLI 基线：examples **98/98**、退出码 98/98；dig/test **176/180**、退出码 **180/180**。
- 真机截图：`E:/digital-rs-target/shot_{tests_view2,truth_view_full,tools_menu,palette_test}.png`（Tests 视图、Waveform 视图、工具菜单、命令面板）。
- 便携版 zip 重新打包并冒烟：`dist/Digital-RS-0.1.0-portable-win64.zip`（9.64 MB，340 项），smoke CLI passed + GUI 存活 4s，解压后 `CLI test -circ examples\combinatorial\FullAdder.dig` → `unnamed: passed` exit 0。

**尚未验证 / 遗留缺口（按优先级）**
1. 7 个覆盖层（FSM/HDL/真值表/数据编辑器/属性/插件管理/帮助中心）未逐一真机截图验证渲染与交互（仅编译 + 控制器单测）。
2. 视图细节：`FsmView` 缩放按钮仅改状态、未实现拖动移动；`TruthView` 输入上限 4；`PluginView`/`HelpView` 搜索为根焦点键盘过滤（非 TextInput，IME 未验证）；命令面板 "truth" 查询时元件组排在命令前。
3. 外设运行时 handle 未暴露给 GUI（Terminal/Keyboard/VGA/LedMatrix/Telnet/MIDI 对话框、Probe 窗口/窗口位置管理未做）；`RotEncoder` 无输入引脚。
4. `update.rs` HTTPS 未联网实测；CI 未在 GitHub 实跑；真实 Windows IME/原生对话框/剪贴板/60fps 验收未做；SUP-01…18 未实测；毛玻璃浅色壁纸观感未验证。
5. 剩余 ANALYSE：卡诺图、速度测试等（电路生成/GAL/ATF/依赖分析/统计已落地）。
6. `remote.rs` 修复记录：Windows 上 `accept` 的连接继承监听套接字非阻塞模式，`handle_connection` 现显式 `set_nonblocking(false)`；绑定端口的 remote 单测用 `PORT_TEST_LOCK` 串行化。

**环境与纪律提醒**：同 §9.5 末段；用户 2026-12-25 指示「以后交付给我测试的只需要便携版就好」——只交付 `dist/Digital-RS-0.1.0-portable-win64.zip`，不必交付安装包。

### 9.7 第四轮：S17–S23 并行补齐 + 外壳接线交接快照（2026-12-25 · 另一编辑器接管必读）

> **已提交并推送 `main`，工作树干净（除未跟踪 `.security/`，不要提交/改动）**：`HEAD = 2f872d0`（代码）+ 本轮文档提交。本轮 10 个中文提交：`4fbbc63`（元件：RS_FF/RS_FF_AS/BitCount/七段数码管/LightBulb/AsyncSeq）、`e7fd4ab`（S17 表达式/真值表增强）、`4f03374`（S18 外设运行时句柄与 PeriphView）、`03533e7`（S19 视图细节打磨）、`ecb7fe9`（S20 测试编辑器/目录测试运行器）、`6086a0d`（S21 查找替换/视图收藏/锁定模式）、`25e5ca5`（S22 自定义图形/通用参数/教程）、`6753015`（S23 HDL 对拍/update HTTPS/bench/surpass §7）、`5f7f4d0`（app 外壳接线第四轮新视图与交互）、`2f872d0`（CI 失败注解）。7 个子代理（S17–S23）全部结束并收敛（S21 因模型地区限制停在 working，代码已写完并由主代理接线，已停止）。

**本轮已落地（可直接使用的入口）**
- **新视图控制器（`crates/app/src/*.rs`，约 19,800 行）**：
  - `expr_view.rs`（`ExprView`：表达式输入/补全/真值表与电路生成事件 `ExprViewEvent::{Close, Toast, OpenTruthTable, CreateCircuit}`）；
  - `periph_view.rs`（`PeriphView`：外设对话框/Probe 窗口/窗口位置管理，事件 `Close/Toast/WindowClosed/Focused/Input`，API `new/set_language/set_instances/set_probe_rows/refresh/drive_direct_peripherals/close_all`、`probe_rows_from_model`）；
  - `test_editor_view.rs`（`TestEditorView`：用例列表/编辑/属性，事件 `Close/Toast/Apply/ApplyCases`，`test_case_attributes`/`all_test_cases`）；
  - `test_runner_view.rs`（`TestRunnerView`：目录测试运行/并行/超时/报告，事件 `Close/Toast/OpenFile`）；
  - `find_panel.rs`（`FindPanel`：搜索/下一个/上一个/替换/全部替换/高亮居中，事件 `SearchRequested/ResultsChanged/Replaced/ReplacedAll/ReplaceCurrentRequested/ReplaceAllRequested/Close/Toast`）；
  - `favorites.rs`（`ViewFavorites`：`save/get/save_to_document/load_from_document`、`ViewBookmark::apply_to`）；
  - `shape_view.rs`（`ShapeEditorView`：`CustomShapeData` 图元/引脚/标签编辑，`CUSTOM_SHAPE_KEY`/`SHAPE_TYPE_KEY`）；
  - `generic_dialog.rs`（`GenericDialog`：通用电路参数键值编辑，`GENERIC_KEY`/`format_generic_args`）；
  - `tutorial_view.rs`（`TutorialView`：11 步交互教程，事件 `Close/Skip/Finished`）。
- **视图增强**：`truth_view.rs`（输入上限 10、撤销重做、增删输入输出、纯文本/LaTeX/HEX/CSV/精简 CSV/测试用例导出、所有解、行为测试、`.tru`/CSV 打开保存）；`fsm_view.rs`（`set_running_state`/`transform`/真实缩放拖动/运行高亮）；`wave_view.rs`（滚轮缩放/平移/光标拖动/概览 scrub）；`data_view.rs`（撤销重做/复制粘贴/错误条）；`attr_view.rs`/`hdl_view.rs`（Focusable/Tab 导航/错误条）；`plugin_view.rs`/`help_view.rs`（TextInput 搜索）；`canvas.rs`（锁定指示/元素高亮/居中/相机保存恢复）；`document.rs`（锁定模式/电路属性增删/`try_add_element`）。
- **外壳接线（`app.rs`/`commands.rs`/`palette_state.rs`/`shortcuts.rs`/`simulation.rs`）**：`CommandId` 新增 `NewWindow/DemoMode/ToggleLock/RunTests/TestRunner/TestEditor/ExpressionDialog/CustomShape/GenericArgs/Peripherals/Tutorial`（菜单/命令面板/快捷键标签）；F1/F4/F5/F6/F7/F8/F9/F11 映射；命令面板精确/前缀加权 + 非空查询按组最高分排序；`Ctrl+0..9`/`0..9` 视图收藏；未保存关闭确认覆盖层（保存/不保存/取消）；多窗口（`cx.open_window`）；演示模式（Esc 退出）；锁定模式；拖放 `.dig` 打开；仿真 tick 刷新 `PeriphView` 与 Probe 行；`Simulation::peripherals()`。
- **元件（`elements.rs`）**：`RS_FF`/`RS_FF_AS`（`RsFfNode`/`RsFfAsyncNode`，对齐 Java `FlipflopRS`/`FlipflopRSAsync` 语义与探针 setter）、`BitCount`（popcount）、`Seven-Seg`/`Seven-Seg-Hex`/`SixteenSeg`（显示输出注册）、`LightBulb`、`AsyncSeq`；`element_stats` 补 `FlipflopRS`/`FlipflopRSAsync`/`BitCount`；`library.rs` 加入 `RS_FF`/`RS_FF_AS`。
- **S17 analysis**：`expression/parser.rs` 新增 `ParseErrorAt`/`parse_expression_positioned`；`expression/truth.rs` 新模块；`truth_table.rs` 新增 `remove_result_checked`/`remove_variable`/`format_test_case_auto`/`minimize_result`/`all_solutions`/`format_plain_text`/`format_latex_export`；`digital-ui/src/views/truth_table.rs` 新增 `render_with_handlers_and_scroll`/`TruthTableScroll`/`InputClicked`/`on_input`/`selected_input`。
- **S18 components**：`peripherals.rs` 新增 `PeripheralKind`/`PeripheralState`/`PeripheralInput`/`PeripheralHandle`/`PeripheralInstance`、`collect_peripherals` 与各外设 snapshot/input API；`tests/peripherals.rs` +434、`tests/peripheral_builder.rs` +54。
- **S19 digital-ui views**：`views/fsm.rs`（`FsmTransform`/`DragPhase`/拖动/平移/缩放事件）、`views/waveform.rs`（滚轮缩放/平移/光标拖动/概览 scrub）、`views/help.rs`/`views/plugin_manager.rs`（TextInput 搜索）。
- **S23**：`crates/digital-hdl/tests/hdl_parity.rs`（17 项）+ `tests/data/**`（220 文件）；`digital-hdl/src/{model,vhdl,verilog}.rs` 修复 5 处生成器缺陷；`digital-ui/src/update.rs` http→https 重定向由 WinHTTP 接管 + 19 测试（3 live ignored）；`scripts/bench.py` 扩展；`docs/design/surpass.md` §7 实测记录；`crates/digital-analysis/tests/sup01_throughput.rs`。
- **i18n**：`i18n.rs` 新增 258 键（共 704 新 UI 键；`check_i18n.py` ok）。

**验证（本轮全部通过）**
- `cargo test --workspace`：**944 通过 / 0 失败 / 3 ignored**；`cargo clippy --workspace --all-targets -- -D warnings` exit 0；`cargo fmt --all -- --check` exit 0；`check_docs.py`（11 文件/146 ID/0 错）、`check_i18n.py`（704 新 UI 键、1634 语言键）、`check_lang.py`、`gen_tokens.py --check` 通过。
- `check_cli_commands.py`：`svg` 34/34 精确、开关 30/30、`stats` **188/189 精确**（0 未支持、1 同错误、0 差异）、`run` 6/6；快照 `docs/parity/tools/m1_cli_commands_progress.json` 已更新。
- 两套 CLI 基线：examples **98/98**、退出码 98/98；dig/test **176/180**、退出码 **180/180**。
- 便携版 zip 重新打包并冒烟：`dist/Digital-RS-0.1.0-portable-win64.zip`（见 §9.1 行与交付记录）。

**尚未验证 / 遗留缺口（按优先级）**
1. 9 个新视图（表达式/外设/测试编辑器/目录测试/查找/自定义图形/通用参数/教程/关闭确认）与 7 个覆盖层（FSM/HDL/真值表/数据编辑器/属性/插件管理/帮助中心）均未逐一真机截图验证渲染与交互（仅编译 + 控制器单测）。
2. 外设视图仅接入仿真 tick 刷新（`refresh` + `set_probe_rows`），未做真机点击/输入验证；`drive_direct_peripherals` 未在 GUI 中触发。
3. `update.rs` HTTPS 联网实测通过（`--ignored` 3 项），但 GUI 内检查更新未真机验证；CI 失败原因待推送后确认（已加 `::error::` 注解输出与共享 `PORT_TEST_LOCK`）。
4. 剩余 ANALYSE：卡诺图、速度测试等（电路生成/GAL/ATF/依赖分析/统计已落地）。
5. 真实 Windows IME/原生对话框/剪贴板/60fps 验收未做；SUP-01…18 已回填 2026-12-25 实测（`surpass.md` §7），未测项见 §7.6；毛玻璃浅色壁纸观感未验证。
6. HDL 泛型电路导出 14 个文件为已知缺口（`Variable not found: args` 11、`no output connected to net` 3、ROM 缺 label 1）；`AsyncSeq` 仅占位（未实现异步实时时钟）。

**环境与纪律提醒**：同 §9.5 末段；用户 2026-12-25 指示「以后交付给我测试的只需要便携版就好」——只交付 `dist/Digital-RS-0.1.0-portable-win64.zip`，不必交付安装包；`crates/app/src/bin/` 已删除（无临时检查程序）。

### 9.8 第五轮：S24–S29 并行补齐 + Apple HIG 新 UI 合并交接快照（2026-12-25 · 另一编辑器接管必读）

> **已提交并推送 `main`**：`HEAD = e72d0c1`（修复 `nfr_startup` 内嵌示例电路，CI 无参考语料时可过；其上 `119b0b8` `DigFile::circuit`/undo 性能修复、`5f706d7` S27 真机验证修复、`62e09b5` 第五轮代码、`54f7018` Apple HIG 新 UI 合并）。本轮 6 个子代理（S24–S29）全部结束并收敛；S25/S28/S26/S29 已完成，S24/S27 恢复后完成。`C:\digital-rs-theme` 与 `E:\digital-rs-theme-target` 已按用户指示删除（`C:\digital-rs-plat` 旧克隆仍在，未删，待用户确认）。

**本轮已落地（可直接使用的入口）**
- **Apple HIG 新 UI（`54f7018` 合并）**：系统色主题（清透/毛玻璃/墨线/石墨/蓝图/荧光 8 主题）、SF Symbols 风格图标 `digital-ui/src/icons.rs`、交通灯标题栏（右上角）、可折叠元件库（9 分类 + 库电路，默认全部折叠）、搜索框占位居中、标题栏可拖动、默认缩放 100% 且打开电路居中（`canvas.rs::reset_zoom` 修复：`pending_reset` + `center = scene.bbox.center()`）。
- **S24 卡诺图 + AnalysisView**：`digital-analysis/src/karnaugh.rs`（`KarnaughMap::new/new_multi`、`MapLayout` 交换/取反/拖动、`KarnaughCover` 分组/断开/四角/竖分、`bool_table_row`）；`digital-ui/src/views/truth_table.rs`（`render_with_kmap`、`KarnaughLayout/KarnaughCover/KarnaughProps`、`KmapCellClicked/KmapVarClicked/KmapVarDragStart/KmapVarSwap/KmapVarDragCancel`、`kmap_cover_color` 8 令牌）；`app/src/truth_view.rs`（单元格 0→1→X、变量点击/双击取反/拖动交换、F1 切换、`show_karnaugh/set_show_karnaugh/toggle_karnaugh/kmap_layout/kmap_covers/on_kmap_*`）；`app/src/analysis_view.rs`（`AnalysisKind::{SpeedTest,MaxPathLen,Dependency,Cycles}`、`AnalysisView::{new,from_circuit,set_language,set_circuit,run,run_speed_test,run_max_path_len,run_dependency,run_cycles,run_all,clear_results,set_active}`、`AnalysisViewEvent::{Close,Toast,Run}`、`format_frequency_khz/format_seconds`）；主代理接线 `app.rs`（`analysis_view` 字段/覆盖层/`open_analysis_view`/`Analysis` 命令/工具菜单/命令面板/语言切换/`any_overlay_open`/`close_overlays`）+ i18n 34 键（`kmap.fixed/kmap.hint` + `analysis.*`）。
- **S25 HDL 泛型 + AsyncSeq + ATF fitter**：`digital-hdl/src/model.rs` 顶层/嵌套泛型解析与缓存、泛型子电路命名 `{base}_gen{n}.dig`、ROM Data 归一化、多语言描述、`RemoveConstantSignals` 修正；`toolchain.rs` `HdlTools::detect`/`find_ghdl/find_iverilog/find_vvp`/`ghdl_analyze/ghdl_elaborate/ghdl_simulate`/`iverilog_compile`/`vvp_simulate`/`compile_and_simulate_vhdl/verilog`；`digital-core/src/model.rs` `AsyncInfo{frequency,run_real_time}`、`set_async_infos/async_infos/set_async_mode/is_async_mode/has_async_clock/async_frequency`、`init_noise` async 模式释放 Reset 后只做一次 `do_micro_step(false)`；`digital-components/src/elements.rs` `AsyncSeq` 读取 `runRealTime`/`Frequency`；`digital-analysis/src/builder/atf.rs` `FitterConfig/FitterResult/FitterError/run_fitter/run_fitter_with_dir/default_fitter_dir/fitter_executable_name/jed_file_for/DEFAULT_FITTER_DIR/FITTER_SUCCESS_MARKER`（`digital-analysis` 与 `builder` re-export）；主代理接线 `app/src/simulation.rs`（`prepare_async_mode` 在 `init()` 前设置 async_mode、`Clock` + 异步时钟报 `Clock elements can not be used in asynchronous mode.`、`async_clock_interval_us = max(100, 1_000_000/frequency)`、`tick_async(elapsed)` 累加 µs 调 `do_micro_step(false)` 上限 `MAX_ASYNC_CATCHUP=64`、`tick_micro`、async 模式 `step/tick/advance/set_input` 走微步；`app.rs` 仿真 tick 在 `has_async_clock()` 时调 `tick_async(elapsed)`）；`template.rs` `parse_hex_file` 去尾零（Java `DataField.trim()`）。
- **S26 SUP 无头验证与 HGS 多错诊断**：`crates/app/tests/sup_bench.rs`（6：SUP-03 撤销计时、SUP-09 剪贴板三向 + 123 例恶意/随机 XML、SUP-08 24 例损坏配置、SUP-07/08 强杀入口）；`crates/digital-core/tests/sup_samples.rs`（3：SUP-04 10M 样本/滚动窗口/零拷贝/采样开销）；`crates/digital-hgs/src/{lexer,parser,lib}.rs`（`Diagnostic/Severity/Span/Fix`、`parse_program_diagnostics`/`parse_template_diagnostics`/`diagnostics_to_json`、错误恢复；旧 `parse_program`/`parse_template` 行为与错误文本不变）；`crates/digital-hgs/tests/sup11_diagnostics.rs`（7）；`crates/digital-cli/src/lib.rs` `--diagnostics=json` 全局扩展（6 单测，默认输出不变）；`scripts/sup_kill_test.py`（200 次强杀 doc/config 各 0 损坏）；`docs/design/surpass.md` §7.1/§7.6/§7.8。
- **S27 真机 GUI 验证**：报告 `E:/digital-rs-target/round5_gui_report.md`（27 KB），截图 `E:/digital-rs-target/round5_shots/`（`r5_*` 约 60 张 + 脚本 `scripts/{drive2,grid,shot_windows}.ps1`）；新 UI 主界面/6 菜单/命令面板/工具栏/元件库折叠分组/检查器/状态栏/100% 居中、表达式/外设（空态+Probe+Telnet 示例仿真发送 `hello`）/自定义图形/通用参数/教程/查找/关闭确认、FSM/HDL/真值表/数据编辑器/属性/插件管理/帮助中心、多窗口/演示模式/锁定/收藏/关闭确认（文件→退出与 WM_CLOSE）/更新检查（GUI 链路正常，本机 IP 被 GitHub API 限流 403）/外设视图均能渲染无崩溃；发现 4 高（H1–H4）、3 中（M1–M3）、6 低（L1–L6）问题；未验证：拖放打开、F1/F5/F8 单项截图、除 Telnet/Terminal/Keyboard/Probe 外的外设窗口、更新成功路径、各视图深度编辑交互。
- **S27 发现并修复（`5f706d7`）**：H1 交通灯关闭走 `on_window_should_close` 未保存确认；H2 覆盖层关闭回焦画布 + 命令面板打开视图自动聚焦（`refocus_canvas`/`focus_overlay`/`active_overlay_focus`）；H3 画布仅交互/非选择工具时消费 Esc（F4/F6/F9 可 Esc 关闭）；H4 `skin::fit_overlay_size` 按视口钳制全部覆盖层（TestEditor/TestRunner/FindPanel 等）；M1 `app::clamped_window_bounds` 修复主窗口 DPI 二次缩放并钳制新建窗口；M2 `periph_view.rs` 窗口排布/打开/渲染钳制到根边界；M3 卡诺图角标列宽 `kmap_corner_width`；L1 `TestRunner` 关键字；L2 收藏编号；L3 数据编辑器元件校验；L4 Probe 命名信号优先；L5 `status.err_no_out` 本地化；L6 锁定状态栏；新增 7 单测。
- **S28 146 ID 验收核对**：`docs/parity/parity-matrix.md` §1 状态列改为「已实现（待验收）X / 部分 Y / 未实现 Z（暂缓 W）」+ 证据/缺口，§4 追加第五轮核对行，§5 更新；逐 ID 报告 `E:/digital-rs-target/round5_acceptance_report.md`（51 KB，146 行）。合计 **65 已实现（待验收）/ 74 部分 / 5 未实现 / 2 暂缓；0 已验收**。未实现 5 项：FILE-10（GIF）、EDIT-07（吸管）、EDIT-10（编号/标签工具）、EDIT-11（测量排序）、SIM-12（GlobalValues）；暂缓 PLAT-02/03。
- **S29 NFR 基准**：`crates/digital-scene/tests/nfr_5000.rs`（5000 元件+5000 导线 release 复测：构建 6.4 ms、裁剪 0.029 ms、draw list 0.35 ms、fit-all 4.32 ms、1000 次命中 131.6 ms）；`crates/app/tests/nfr_startup.rs`（Conway 无头打开修复前 release 727.3 ms，`compute_pin_names` 缓存修复后 release 复测 312.8–340.6 ms；FullAdder 7.0 ms）；`scripts/nfr_bench.py`（release 复测 7 次：CLI 启动 33.5 ms、FullAdder test 45.5 ms、Conway svg 1162.2 ms、Conway stats 294.8 ms，`all_targets_met=true`）；`crates/digital-ui/src/tokens.rs` DPI 契约测试；`crates/app/src/text_input.rs` IME/快捷键守卫 3 测试；报告 `E:/digital-rs-target/round5_nfr_report.md`。
- **性能修复（`119b0b8`）**：`dig.rs` 无 `reference` 时走无路径快速解析、`document.rs` undo/redo `mem::replace` 交换根；release `sup_bench`：2000 元件文档 undo p95 3.2 ms / redo 4.5 ms（≤16 ms 达标），10k 编辑 undo p95 0.062 ms；新增 2 个 `dig.rs` 单测。
- **主代理其他修复**：`simulation.rs::compute_pin_names` 按 `element_name` 缓存 `library.load`（Conway 1,200 个 `cellLUT.dig` 实例不再重复解析）；9 个缺失元件实例化（`Div`/`BarrelShifter`/`ROMDualPort`/`SwitchDT`/`Button`/`DipSwitch`/`RGBLED`/`PolarityAwareLED`/`ButtonLED`，`elements.rs` + `builder.rs` SwitchDT 静态开关 + `apply_stored_roms` 含 `ROMDualPort` + `element_stats`）；`pins.rs` BitSelector 引脚顺序改为 Java `BitSelShape` 的 `sel,in,out`（`elements.rs` 输入索引同步交换；BitSelect/BitSelect2 VHDL+Verilog 与 Java 逐字节一致）；`document.rs` `copy_selection` 导线按元件位置+引脚坐标筛选、`ClipboardFragment::from_xml/to_xml`；`app.rs` `.fsm`/`.tru` 启动参数与打开路由（`open_fsm_editor_with`/`open_truth_table_path`/`install_truth_view`）；12px 最小字号（`app.rs` 菜单快捷键/元件库分类/状态栏，`digital-scene/src/draw.rs` 元件名 13px、标签/引脚名 12px）。

**验证（本轮全部通过）**
- `cargo test --workspace`：**1050 通过 / 0 失败 / 3 ignored**（1053 项；app 300 = 278 lib + 3 bin + 12 + 1 + 6；digital-formats 33 = 32 + `corpus_roundtrip` 1；digital-ui 181 + 3 ignored）；`cargo clippy --workspace --all-targets -- -D warnings` exit 0；`cargo fmt --all -- --check` exit 0；`check_docs.py`（11 文件/146 ID/0 错）、`check_i18n.py`（738 新 UI 键、1634 语言键）、`check_lang.py`、`gen_tokens.py --check` 通过。
- `check_cli_commands.py`：`svg` 34/34 精确、开关 30/30、`stats` **188/189 精确**（0 未支持、1 同错误、0 差异）、`-csv` 2/2、`run` 6/6；快照已更新。
- 两套 CLI 基线：examples **98/98**、退出码 98/98；dig/test **176/180**、退出码 **180/180**。
- 便携版 zip 重新打包并冒烟：`dist/Digital-RS-0.1.0-portable-win64.zip`（见 §9.1 行与交付记录）。

**尚未验证 / 遗留缺口（按优先级）**
1. 5 个未实现 ID：FILE-10（GIF）、EDIT-07（吸管）、EDIT-10（编号/标签工具）、EDIT-11（测量排序）、SIM-12（GlobalValues）；S28 报告中的高优先缺口（GUI SVG/PNG/ZIP 导出入口、最近文件菜单、设置对话框 ~20 项、F6 数据表/Data 图、B/G/F7 断点、实时时钟 GUI、FSM 运行高亮接线、TEST-03 行恢复、Transitions UI、ATF 导出 UI、WASM 示例插件/迁移指南、CLI 7 语言、docu PDF 随包、tag/CHANGELOG）。
2. 真机验收：SUP-06 60 fps/首窗 260 ms、SUP-17 微软拼音/200% DPI/Narrator、SUP-16 标签/命令面板计时（`nfr_startup` release 已复测 312.8–340.6 ms、`nfr_bench` 已复测、`sup_bench` release 已达标）。
3. FSM 撤销/重做未实现（`fsm_view.rs` 无撤销栈，`app.rs` Ctrl+Z/Ctrl+Y 只作用于主文档）；`ClipboardFragment` 真机剪贴板三向与多格式（JSON/SVG/PNG）未测；CLI 未依赖 `digital-hgs`，`--diagnostics=json` 只格式化 CLI/测试错误（不能一次报多处 HGS 语法错误）。
4. `C:\digital-rs-plat`（旧克隆 f51ab72，有未提交改动）未删除，待用户确认；`C:\digital-rs-theme` 与 `E:\digital-rs-theme-target` 已删除。
5. 继续等待用户评审项（视觉稿、D-01…D-04、Q1/Q12/Q13 等，见 §11）；未答复项仍按临时默认推进。

**环境与纪律提醒**：同 §9.5 末段；用户 2026-12-25 指示「以后交付给我测试的只需要便携版就好」——只交付 `dist/Digital-RS-0.1.0-portable-win64.zip`，不必交付安装包；用户 2026-12-25 指示「将当前项目使用新的 ui，然后将原有的项目删除掉，只保留当前这个即可」——`digital-rs-theme` 已合并并删除。

### 9.9 第六轮：S30–S35 并行补齐 P0 主链路缺口 + 长尾交接快照（2026-12-26 · 另一编辑器接管必读）

> **已提交并推送 `main`**：`HEAD = 3ce4026`（第六轮代码；其上为第五轮文档 `125b5a3`）。本轮 6 个子代理（S30–S35）全部结束并收敛；设备 2026-12-25 16:11 UTC 掉线约 11 小时期间子代理阻塞，重连后全部完成。工作树另有用户/其他工具生成的未跟踪文件（`.opencode/skills/`、`docs/design/proposals/`、`docs/design/redesign/`、`docs/design/ui-gap-and-redesign-plan.md`、`.security/`），未纳入本轮提交，不要删除。

**本轮已落地（可直接使用的入口）**
- **S30 编辑主链路**：`document.rs` `split_wire`/`merge_wires`/`copy_element_attributes`/`replace_element_type`；`canvas.rs` `WireMode::{Rect,Diag}`、`PipetteMode::{Copy,Replace}`、`CanvasTool::Pipette`、`CanvasEvent::{SplitWire,MoveWireEndpoint,MergeWires,PipetteApply,PlaceElement}`、导线直角/对角/拐弯（`D`/`F`）、点击中点或双击拆分、端点拖动吸附、合并（`M`）、吸管两击、`last_placed`/`repeat_last_placement`（`L`）、`viewport_center_snapped`、`on_drag_move`/`on_drop` 落点预览、滚动条绘制与拖动；`library.rs` `LibraryDragItem`/`LibraryDragPreview`；新建 `clipboard.rs`（Windows `CF_UNICODETEXT` FFI + 内存回退，`copy_fragment`/`paste_fragment`）。
- **S31 GUI 外壳**：新建 `export_dialog.rs`（`ExportKind::{Svg,Png,Gif,Zip}`、`ExportDialog`、`run_export` 走 `digital_cli::export_*`）；`config.rs` 新增 21 字段（`font_scale/reduce_motion/show_wire_width/auto_wire/show_pin_names/snap_to_grid/wheel_zoom/rename_tabs/rename_tunnels/equals_as_plus/realtime_clock/max_steps/oscillation_recovery/auto_save/auto_recover/recent_limit/tutorial_seen/window_bounds/check_update_on_startup/remote_enabled/remote_port` + 第六轮主代理追加 `toolchain_config/ghdl_path/iverilog_path`）、`WindowBoundsConfig`、`SettingValue`、`get_setting/apply_setting`、最近文件 `add_recent/remove_recent/prune_missing/existing_recent/effective_recent_limit`；`dialogs.rs` `SettingsDialog::new_with_config/update_config`（5 页签 22 控件、`SettingChanged`）、`ErrorDialog`、主代理新增 `TextPromptDialog`；`attr_view.rs` `fields_for_element`/`apply_pairs`/`parse_data_field`/`format_data_field`/`AttrView::set_element_name`/`AttrViewEvent::Help`；`help_view.rs` `open_element`；`views/attribute_dialog.rs` 类型化字段（`InverterConfig`、`BitWidth`、`Color`、`Data`、`Code`、`File`、`Choice`、`Boolean`、`Integer`、`Text`）+ 帮助按钮。
- **S32 仿真交互**：`digital-core/src/model.rs` 断点（`BreakRef/BreakInfo/add_break/run_to_break*/run_to_break_micro*`）、`GlobalValues` 单例（`register_global_value/refresh_global_values/global_value*`）、`recover_from_oscillation`/`max_step_count`；`simulation.rs` `toggle_breakpoint/breakpoints/run_to_break/fast_forward/run_micro/micro_step/clock_step`、`RunToBreakOutcome`、实时时钟线程（`start_real_time/stop_real_time/poll_real_time/tick_real_time/validate_real_time_clocks`）、测量表（`measurement_table/columns_info/mode/set_measurement_mode/apply_measurement_ordering/clear_measurement/measurement_save_csv`）、Probe 注册全局值；新建 `data_table_view.rs`（`DataTableView`，STEP/MICROSTEP、列拖拽排序、CSV 导出、复制）、`graph_view.rs`（`GraphView`、`EdgeTrigger`、`ScopeTriggerState`、游标 A/B、触发标记）。
- **S33 FSM/TEST/工具**：`fsm_view.rs` 另存为/Probe `.fsm`（`probe_label_from_circuit/resolve_probe_path/from_probe`）/运行高亮（`set_running_value/clear_running/state_signal_name`）/撤销重做（`MAX_UNDO=100`）/拖动模式（`MovingState`、`layout_tick`）/帮助；`views/fsm.rs` `running_transition` 高亮；`test_runner_view.rs`/`test_editor_view.rs` `RestoreRow` + `restore_row_inputs*`/`count_test_rows`；`truth_view.rs` Transitions 面板（`show_transitions/refresh_transitions/transitions_text`）；新建 `numbering.rs`（`NumberingWizard`、`label_pins`、`add_prefix`、`remove_prefix`、`remove_pin_numbers`、`apply_changes`）；新建 `stats_view.rs`（`StatsView`、CSV 导出/复制）；`periph_view.rs` Probe 行 ↑/↓ + 拖拽排序（`probe_order`）、`to_config`/`from_config`/`on_simulation_stopped`。
- **S34 长尾 A**：`digital-plugin-host` 官方示例插件 `and-gate`/`counter`（`plugins/**`、`examples.rs`、`examples/build_plugins.rs`、`tests/examples.rs` 6 测试）+ `docs/plugins/MIGRATION.md`；`digital-components/src/external.rs`（`StdIoProcess`/`ExternalConfig`/`ExternalProcess`/`start_external`/`ExternalNode`/`instantiate_external`、`find_ghdl/find_iverilog/set_tool_paths`，`tests/external_sim.rs` 10 测试含真实 GHDL/iverilog）；`builder.rs` `instantiate_with_root`；`digital-hdl` `toolchain.rs` `HdlTools`/`ToolchainMenu`/`load_toolchain`/`run_command_by_index`；`digital-cli/src/lang.rs` 7 语言（55 键 × 7）。
- **S35 长尾 B**：`digital-formats/src/gif_export.rs`（GIF89a 编码器、median-cut、LZW、`write_svg_frames_gif`）；`svg_import.rs`（`SvgImporter`/`SvgCustomShape`/`import_svg_file`）；`digital-analysis/src/truth_table.rs` `new_combinatorial/new_sequential/new_sequential_bidirectional/reorder_inputs/reorder_outputs`；`expression/jk.rs`（`jk_equations/jk_results/optimize_jk_results`）；`digital-scene` MINIMIZED（`MinimizedShape`、`from_circuit_with_loader`、`draw_minimized`）；`views/truth_table.rs` 新建/重排/删除 UI（`render_with_actions`、`TruthTableActions`、`TruthTableActionHandlers`）。
- **主代理接线**：`lib.rs` 新增 6 模块（`clipboard/export_dialog/data_table_view/graph_view/numbering/stats_view`）；`commands.rs` 新增 17 个命令（`Export/ImportSvg/RunToBreak/RunMicro/FastForward/ToggleBreakpoint/DataTable/DataGraph/Statistics/NumberingWizard/LabelPins/AddPrefix/RemovePrefix/RemovePinNumbers/OrderMeasurements/Toolchain` 等）与菜单/面板/快捷键（F6→数据表、F7→快进、B→运行到断点、G→微步运行、V→微步、C→时钟步进）；`shortcuts.rs` 更新；`i18n.rs` +171 键（→ 914）；`app.rs` 接线全部视图/对话框/命令/事件（`open_export_dialog/open_error_dialog/open_data_table/open_graph_view/open_stats_view/open_prompt/import_svg/run_to_break/toggle_breakpoint/apply_numbering*/apply_restore_inputs/reload_toolchain/run_toolchain_command/save_peripheral_config`、FSM 运行高亮与撤销路由、最近文件菜单、工具链动态菜单、设置项生效、窗口位置记忆、教程首次弹出、`build_scene` 改用 `from_circuit_with_loader`）；`pins.rs` `raw_pins_minimized`；`shape_view.rs` `CustomShapeData::from_svg_shape`；`digital-cli` `export_gif_file`；`digital-analysis` re-export JK；`icons.rs` 新增 19 个元件图标；`library.rs` `element_icon/localized_element_name/short_element_name`，左侧元件库行改为「图标 + 中文名 + 英文短名」。

**验证（本轮全部通过）**
- `cargo test --workspace`：**1215 通过 / 0 失败 / 3 ignored**；clippy `-D warnings`、fmt `--check` 通过；`check_docs`（14 文件/146 ID/0 错）、`check_i18n`（914 新 UI 键）、`check_lang`、`gen_tokens --check` 通过。
- 两套 CLI 基线：examples 98/98、dig/test 退出码 180/180；`check_cli_commands`：svg 34/34、开关 30/30、stats 188/189（0 未支持/1 同错误/0 差异）、csv 2/2、run 6/6。
- release NFR：`nfr_startup` Conway 342.9 ms / FullAdder 7.8 ms；`nfr_5000` 7.4/0.048/0.40/4.21/134.8 ms；`nfr_bench`（7 次）42.4/65.2/1246.4/309.9 ms `all_targets_met=true`；`sup_bench` 2000 元件 undo p95 4.9 ms / redo 4.5 ms、10k 编辑 undo p95 0.061 ms。
- 便携版 zip 11.52 MB 重新打包并解压复测通过；真机截图 `E:/digital-rs-target/round6_shots/r6_{main,lib_cats4}.png` 确认左侧元件库图标 + 中文名 + 英文短名。

**尚未验证 / 遗留缺口（按优先级）**
1. 146 ID 核对：**103 已实现（待验收）/ 41 部分 / 0 未实现 / 2 暂缓 / 0 已验收**；剩余部分实现缺口见 `docs/parity/parity-matrix.md` §1（GUI 菜单/工具栏/元件树/对话框长尾、EDIT-03 自动连线、EDIT-06 粘贴为新窗口、SIM-05 Stop 元件、SIM-07 Data/ScopeTrigger 元件实例化、ANALYSE-04 JK 方程 UI、ANALYSE-09/EXT-03 ATF GUI、FSM-03 OptimizerDialog、I18N-05 字体缩放、PLAT 文件关联/发布流程）。
2. 第六轮新增视图/命令（导出/错误/数据表/测量图/统计/文本提示、B/G/F7/F6/导出/统计/编号/工具链）只做了单元测试与主界面截图，未逐一真机点击；`Data`/`ScopeTrigger` 元件仍不能实例化；`auto_wire`/`font_scale`/`rename_tabs`/`rename_tunnels`/`equals_as_plus`/`auto_save`/`auto_recover` 设置项仅持久化，未全部消费。
3. `C:\digital-rs-plat`（旧克隆）未删除，待用户确认；工作树中用户/其他工具生成的未跟踪文件未提交。
4. 继续等待用户评审项（视觉稿、D-01…D-04、Q1/Q12/Q13 等，见 §11）。

### 9.10 第七轮：剩余 41 个部分实现 ID 补齐 + Apple Liquid Glass 全页面重写交接快照（2026-12-26 · 另一编辑器接管必读）

> **已提交并推送 `main`**：`f61204b`（第七轮代码）→ `a3ef7ee`（第七轮文档）→ `ee8a97a`（修复并发打开/关闭 MIDI 设备时 `winmm`/`wdmaud.drv` 崩溃：`midi.rs` 加进程级串行锁；修复后 `digital-components` 测试连跑 60 次 0 崩溃，CI 全绿）。`cargo test --workspace` **1258 通过 / 0 失败 / 3 ignored**（1261 项）；clippy/fmt/check_docs（14 文件/146 ID/0 错）/check_i18n（995 新 UI 键）/check_lang/gen_tokens 全过；便携版 zip 重新打包并解压复测。工作树另有用户/其他工具生成的未跟踪文件（`.opencode/skills/`、`docs/design/proposals/`、`docs/design/redesign/`、`docs/design/ui-gap-and-redesign-plan.md`、`.security/`），未纳入本轮提交，不要删除。

**146 ID 核对**：**136 已实现（待验收）/ 8 部分 / 0 未实现 / 2 暂缓 / 0 已验收**（第六轮 103/41/0/2/0）。本轮补齐 33 个部分实现 ID：FILE-02/04/06/13/15、EDIT-01/02/03/06/08/13/18、SIM-05/07/08/09、COMP-02/04/05/06/08/09、PERIPH-06/08、ANALYSE-09、FSM-03、EXT-03、GUI-02/15、I18N-05、PLAT-04/05/07；保留 8 个部分实现：FILE-14（`dialog_positions` API 已有但各对话框未写入位置）、SIM-10（`BacktrackException` 未单列）、ANALYSE-04（JK 方程库已具备但 UI 入口未接线）、GUI-01（6 菜单 ~84 命令 vs 原版 ~110 项）、GUI-03（元件树缺键盘导航）、GUI-04（缺进度对话框）、GUI-06（缺 `menu_newSub`）、GUI-07（缺 SingleValue/ShowString/ProgressDialog）。

**本轮新增/修改模块**：
- `crates/app/src/startup.rs`（新）：`StartupTarget{Circuit/Fsm/TruthTable/Empty}`、`StartupArgs{target,extra_lib_dirs,experimental}`、`classify_file`、`parse_startup_args(_with)`，5 单测；`main.rs` 改用该解析并安装 `logging::install_panic_hook()`。
- `crates/app/src/circuit_props.rs`（新）：`CircuitProps`（shapeType/width/description/backgroundColor/locked/preloadProgram/preloadProgramFile/bigEndian/measurementOrdering/romList）、`from_circuit/changes/apply/is_dirty/width_value`、`CircuitPropsDialog`（`CircuitPropsEvent::{Close,Apply}`），5 单测；`CircuitProps` 命令打开。
- `crates/app/src/atf_dialog.rs`（新）：`AtfGenerated`、`AtfExportState`（device/output_dir/project_name/username/date/fitter_dir/fitter_executable/atmisp_path/use_jk）、`expressions/generate`（写 CUPL/CHN/PL/TT2）/`run_fitter`/`atmisp_command`/`can_start_atmisp`、`AtfDialog`（`AtfDialogEvent::{Close,StartAtmisp}`），6 单测；`AtfExport` 命令打开。
- `crates/app/src/optimizer_dialog.rs`（新）：`OptimizerState`（初始/最优复杂度、`optimize_fsm_parallel_cancellable`、`cancel`、`apply_best`、`can_optimize`、`MAX_OPTIMIZE_STEPS=120_000`）、`OptimizerDialog`（`OptimizerDialogEvent::{Close,Apply{fsm:Box<Fsm>}}`），4 单测；FsmView 新增"优化器…"按钮 + `FsmViewEvent::OpenOptimizer` + `apply_optimized_fsm`。
- `crates/app/src/item_picker.rs`（新）：`ItemPickerState`（↑↓ 环绕、`select_index`、`pick`）、`ItemPickerDialog`（`ItemPickerEvent::{Close,Picked}`，单击选中/双击确认/Esc 取消），2 单测；`hit_test_all`（digital-scene）+ `CanvasEvent::PickElement` 触发。
- `crates/app/src/logging.rs`（新）：`log_dir`/`crash_log_path`/`write_crash_report(_to)`/`last_crash_report`/`format_panic`/`install_panic_hook`，2 单测。
- `crates/digital-components/src/midi.rs`（新）：Windows winmm FFI 真实 MIDI 后端（`midiOutGetNumDevs/midiOutOpen/midiOutShortMsg/midiOutClose/midiOutGetDevCapsW`、`short_message/note_on_message/note_off_message/program_change_message`、`WinMidiBackend`、`default_midi_backend`、`backend_info`、`output_device_count`、`MidiBackendInfo`），4 单测；`peripherals.rs` `MidiHandle/MidiSnapshot` 加 backend/device 字段 + `MidiNode::system_with_handle`；`periph_view.rs` 显示后端/设备/回退。
- `crates/digital-core/src/model.rs`：`WriteCtx::stop_requested/request_stop`（`do_micro_step` 两处检查后 `close()`）、`ScopeTriggerHandle{label,trigger,triggered,count}` + `Model::scope_triggers/add_scope_trigger`、`Model::button_keys/add_button_key`、`SignalRegistration::show_in_graph/set_show_in_graph`。
- `crates/digital-components/src/elements.rs`：`StopNode`、`ScopeTriggerNode`（Rising/Falling/Both）、`"Data" => Ok(())`、In/Out/LED/Probe/Button `set_show_in_graph`、Button `mapToKey`→`add_button_key`；`pins.rs`：`is_ignored_element` 移除 ScopeTrigger，新增 ScopeTrigger 引脚 `T`。
- `crates/app/src/document.rs`：`PROGRAMMABLE_ELEMENTS/is_programmable_element`、`set_element_attribute_raw`、`program_element`（Blown/Closed 切换，锁定也允许）、`restore_all_fuses`、`parse_clipboard_circuit`、`LabelInstance`、`rename_copied_labels`、`paste_renaming_labels`、`rename_tunnel_with_labels`、`unpaired_tunnels`、`subcircuit_source_path`、`swap_elements_on_overlap`、`auto_wire_placed_element`（Java `insertWirePin` 语义：朝外一格找兼容 input↔output 引脚，去重），新增 8 测试。
- `crates/app/src/canvas.rs`：`set_view_options(font_scale,show_wire_width,ieee_shapes,thin_lines,mac_mouse)`、`set_edit_options(snap_to_grid,wheel_zoom,show_pin_names)`、`set_wire_widths`、`hover_tooltip`、`square_marquee_end`、`scale_draw_text`、`PickElement`、Ctrl+单击保持插入、框选 `BoxSelectMode::Contain`、`CanvasEvent::PickElement`；`simulation.rs` `wire_widths()`。
- `crates/digital-scene/src/draw.rs`：`DrawOptions::{thin_lines,ieee_shapes,show_pin_names}`、`draw_gate_din`（DIN 矩形 + `&`/`≥1`/`=1`/`1` + 反相圆）、细线描边；`hit_test.rs` `hit_test_all`；`schematic.rs` `hit_test_all_screen`。
- `crates/digital-ui/src/config.rs`：+`library_path`、`experimental_mode`、`default_tree_select`、`dialog_positions`、`ieee_shapes`、`thin_lines`、`mac_mouse`；`theme.rs` 字体缩放（`FONT_SCALE_MIN/MAX`、`MIN_FONT_PX=12`、`clamp_font_scale`、`scale_sizes`、`scale_layout`、`Theme::from_id_with_scale/with_tokens_and_scale/set_font_scale/font_scale/scaled/font_px`）；`i18n.rs` +~80 键（→995 新 UI 键）。
- `crates/app/src/library.rs`：`library_dirs_with_extra`；`fsm_view.rs`：`set_experimental` + `one_bit_per_state` 计数器；`commands.rs`：+RestoreFuses/InsertAsNew/CircuitProps/AtfExport 与菜单项。
- **Apple Liquid Glass 重写**：`docs/design/tokens.json` 新增 9 个玻璃令牌（`glassRim/glassRimSoft/glassEdge/glassShadow/glassTint/glassSheen/ambientA/ambientB/ambientC`）并更新清透/毛玻璃四主题的玻璃透明度与环境光，圆角改为 6/8/12/16/22；`tokens.rs` `theme_colors!` 扩展；`skin.rs` 新增 `glass_shadows`（外阴影 + 顶部内高光 + 底部折射边 + 1px 内环）、`glass_fill`（顶部高光渐变）、`concentric_radius`、`glass_card`、`glass_pill`、`ambient_backdrop`（环境光斑 + 顶部 sheen）、`glass_panel/canvas_frame/glass_overlay/pill_group` 重写；`widgets.rs` 胶囊按钮（现代主题 `button_radius = radii.xl`）、`button_shadow`、玻璃 Secondary/Pill/Ghost、玻璃分段控件/开关/复选框、`panel_shadow` 用玻璃阴影；`app.rs` 浮动玻璃标题栏/工具栏/状态栏/标签胶囊/玻璃面板/菜单/Toast、`button_style` 玻璃变体、`title_icon_button/icon_button/tool_button/view_button` 胶囊化；`dialogs.rs` `toast_box` 玻璃化；`icons.rs` 描边 1.5→1.75px。
- **发布**：`scripts/package.ps1` `-DocuDir` + docu 暂存 + `/DHAVE_DOCU=1`；`packaging/installer.nsi` docu 段 + `.dig/.fsm/.tru` 关联（HKCU，卸载清理）；新建 `CHANGELOG.md`、`RELEASE_NOTES.md`、`scripts/release.ps1`。

**遗留缺口（8 个部分实现 ID）**：FILE-14 对话框位置写入、SIM-10 `BacktrackException`、ANALYSE-04 JK 方程 UI 入口、GUI-01 菜单补齐（~84/110）、GUI-03 元件树键盘导航、GUI-04 进度对话框、GUI-06 `menu_newSub`、GUI-07 SingleValue/ShowString/ProgressDialog。**真机验收待用户**：Liquid Glass 各页面目检、文件关联干净机验证、`experimental` 启动参数、ATF fitter/ATMISP 真机、MIDI 真机设备。

### 9.11 交互细节大修交接快照（2026-12-27 · 用户真机反馈后）

> **已提交并推送 `main`**：`2094a8d`（交互细节大修）→ `65a59d3`（旋转带动导线 + 修正宿主 MIDI 设备相关测试断言）。`cargo test --workspace` **1258 通过 / 0 失败 / 3 ignored**；fmt/clippy/check_i18n（1001 新 UI 键）/check_lang/check_docs 全过；便携版 zip 重新打包并冒烟。

**用户反馈与对应修复**：
1. 移动元件后连线断开 → `move_elements_with_wires` 按 `Schematic::wire_attachments` 同步移动相连导线端点（含实时拖拽预览），移动后 `auto_wire_placed_element` 自动连接相邻兼容引脚；旋转元件时 `rotate_elements` 把导线端点移到旋转后的引脚位置。
2. 开关 + LED 不亮 → `Simulation::element_levels` 驱动 `draw.rs`：LED 点亮（`led_on` 填充 + `led_on_soft` 光晕 + 白色符号）、`In` 显示 0/1 数值徽标与高电平底色；`Switch` 绘制真实开关符号（闭合直线/断开斜线 + 虚线执行器），点击切换 `Closed`（`ToggleSwitch` → `toggle_switch_element` 保留输入值与运行状态）。
3. 连线成功/断开不明显 → 吸附环半径 +3 并加中心实心点；`ConnectionMarks` 在 >2 端点交汇处画节点圆点、在悬空导线端点画红色圆环；悬停引脚显示吸附环与提示。
4. 需要手动切换选择/连线工具 → 智能选择模式：点击引脚直接开始连线（支持点击-点击与拖拽释放），悬停引脚十字光标、悬停元件抓手光标；放置元件后自动回到智能选择模式。
5. 删除操作繁琐 → 右键上下文菜单（删除/旋转/创建副本/复制/剪切/属性，空白处为粘贴）；Delete/Backspace 在未选中时删除鼠标悬停的元件或导线，且任意工具下可用。
6. 推断细节 → 状态栏显示当前工具操作提示；修复仿真成功后残留旧错误提示；右键菜单打开时隐藏悬停提示；`Switch` 命中区域包含执行器。

**真机验证截图**（`E:/digital-rs-target/round7_shots/`）：`led_lit.png`（LED 点亮 + In 数值徽标）、`sw_closed2.png`（开关闭合 + LED 亮）、`drag_preview.png`（拖拽实时预览 + 连线跟随）、`ctx_menu.png`/`ctx_deleted.png`（右键菜单 + 删除后断线红环）、`smart_wire_preview.png`/`smart_wire_done.png`（智能连线 + 悬空端点红环）、`and_rotated.png`（旋转后导线跟随）、`hover_pin.png`（引脚吸附环）。

### 9.12 交互体验第二轮大修 + 交互巡检体系交接快照（2026-12-27 · 用户真机反馈后）

> 本轮针对用户 2026-12-27 第二轮反馈：主题切换按钮多余、字体不够高级、窗口按钮悬停无动效、空电路运行/停止误报、滚轮在弹层/设置页穿透缩放画布，以及「不能靠用户逐条列问题」要求建立自动化巡检。

**用户反馈与对应修复**：
1. 右上角主题切换胶囊多余 → 移除标题栏 `theme-switcher` 与 `render_theme_dropdown`/`theme_menu_open`/`theme_btn_bounds`；主题仍在设置页与命令面板（`C::Theme*`）切换。
2. 字体不够苹果质感 → 随包内置 Inter（Regular/Medium/SemiBold/Bold）与 Noto Sans SC 中文子集（Regular/Medium/Bold，GB2312 + UI 符号），SIL OFL 1.1（`crates/app/assets/fonts/` + `OFL-*.txt` + `NOTICE`）；`main.rs::load_bundled_fonts` 通过 `cx.text_system().add_fonts` 注册；`tokens.json` ui/display 首选 `"Inter"`，回退 `"Noto Sans SC"` → `"Microsoft YaHei UI"` → `"Segoe UI"`；`app.rs::ui_font` 与 `canvas.rs` 文本 run 均带 `FontFallbacks`。
3. 最小化/最大化/关闭按钮悬停果冻放大 → `skin::SPRING_JELLY`（stiffness 560 / damping 16，阻尼比约 0.34），`traffic_light` 用 `with_spring` 把圆点尺寸从 12px 弹性放大到约 16.5px 再回落，悬停显示符号。
4. 空原理图点运行/停止显示「仿真已启动/已停止」→ `start_simulation` 在 `circuit_is_empty()` 时只提示 `toast.sim_empty`（「原理图为空，没有可仿真的元件」）并记录 `sim_empty`，不创建仿真；`stop_simulation` 仅在确实运行时停止并提示；`Step`/`ClockStep`/`ResetSim`/`RunMicro`/`RunToBreak` 空电路直接返回。
5. 部分运行 → 有选中元件时 `start_simulation` 用 `partial_circuit` 构造只含选中元件与电气相连导线（共享端点 + T 型节点扩展）的子电路，`SimScope` 保存 partial→full 的元件/导线索引映射；`wire_levels`/`wire_widths`/`element_levels` 映射回全图索引，`toggle_sim_input`/检查器输入列表/`toggle_switch_element` 按映射工作；Toast 显示「部分仿真已启动 (n)」，状态栏显示「部分仿真运行中 (n)」。选中集合变化后再次 Run 自动重建；取消选择后 Run 回到全图。
6. 滚轮穿透（搜索/设置等页面滚动会缩放原理图）→ 根因是 GPUI `Hitbox::should_handle_scroll` 对鼠标下所有命中盒返回 true。修复：`overlay_scrim`、菜单下拉、工具链下拉、右键菜单、查找面板、外设窗口全部 `.occlude()`；`Shell::render` 每帧计算 `canvas_input_blocked(overlay_open, menu_open, demo_mode)` 写入 `SchematicCanvas::set_input_blocked`，画布 `on_scroll_wheel`/`on_key_down` 开头直接返回；根 `on_key_down` 增加菜单打开与查找面板输入聚焦守卫（`FindPanel::is_input_focused`）。

**自动化巡检体系**：
- `crates/app/src/audit.rs`：`DIGITAL_RS_AUDIT_LOG` 开启时逐行追加 `zoom`/`view`/`overlay_open|close`/`menu_open|close`/`find_open|close`/`sim_start full|partial n`/`sim_stop`/`sim_empty`/`toast`/`cmd`/`theme`/`audit_open` 事件；`DIGITAL_RS_AUDIT_OPEN=<name>` 启动时打开指定弹层供巡检使用；未设置环境变量时为空操作。
- `scripts/ui_audit.ps1`：真实窗口消息驱动（`WM_MOUSEWHEEL`/`WM_KEYDOWN`/`WM_LBUTTONDOWN`），五组套件：`overlays`（26 个弹层滚轮隔离 + Esc 关闭）、`panels`（元件库/检查器/工具栏/状态栏滚轮不缩放、画布滚轮缩放）、`empty`（空电路运行/停止无仿真与 Toast）、`sim`（全选部分仿真 → 取消选择全图仿真）、`keys`（弹层/查找面板打开时快捷键隔离）。支持 `-Only` 分组运行与 `-OutDir` 截图。
- `docs/quality/interaction-audit.md`：根因、事件表、套件断言、运行方式与后续扩展说明。
- 单元测试：`canvas_input_blocked_while_overlay_or_menu_open`、`partial_circuit_keeps_selected_elements_and_attached_wires`；`tokens` 测试更新为 Inter。

**真机验证截图**：`E:/digital-rs-target/round8_shots/main_new.png`（新字体 + 无主题胶囊）、`hover_min.png`（最小化按钮果冻放大）、`settings_after_wheel.png`（设置页滚轮后缩放仍 100%）；`E:/digital-rs-target/audit_shots/partial_sim.png`（部分仿真 Toast + 状态栏 + 蓝色导线）。

### 9.13 运行态交互 + 元件库缩进交接快照（2026-12-27 · 用户真机反馈后）

**用户反馈与对应修复**：
1. 元件库每个分类下的元件行缩进不对 → `library_row` 改为 `.pl(px(24.)).pr(px(8.))`（分类标题 chevron 在 6px、标签在 20px，元件图标从 24px 起），分类与子项层级清晰；搜索/库电路行同样生效。
2. 点击运行后界面缺少运行态显示、运行按钮没有运行中标识、运行后仍显示「选择元件、导线」和元件/导线计数 →
   - 工具栏 `run_button`：运行中显示「运行中」（`toolbar.running`）+ 图标右上角脉冲绿点（`skin::pulse_dot("run-pulse", tk.ok, 5.0)`）+ Primary 高亮；停止后恢复「运行」。
   - 画布右上角运行态胶囊：`● 仿真运行中 · 步数 N` / `● 部分仿真运行中 (n) · 步数 N`（`render_center`）。
   - 检查器运行态（未选中元件时）：`● 仿真运行中`（或部分仿真 (n)）+ `步数` + `范围`（全图 / 部分 (n)）+ `输入`（可点击切换）+ `输出`（`Out`/`LED`/`Probe` 的标签与值）；不再显示 `panel.inspector_empty`（「选择元件、导线，或查看仿真状态」）与元件/导线计数。
   - 状态栏运行态：`仿真运行中 · 步数 N · 全图/部分 n`，不再显示元件/导线计数；运行中不显示放置/连线工具提示。
   - 新增 i18n 键：`toolbar.running`、`status.steps`、`status.scope_full`、`status.scope_partial`、`panel.sim_scope`。

**真机验证截图**：`E:/digital-rs-target/round8_shots/lib_indent.png`（元件库缩进）、`running_state3.png`（全图运行态：运行中按钮 + 画布胶囊 + 检查器 + 状态栏）、`partial_running.png`（部分仿真运行态）。

### 9.14 持续交互体验大修交接快照（2026-12-27 · 电流动画/过渡/运行锁定/高刷/展开动画/全控件动画）

**用户反馈与对应修复**：
1. 开关/输入开启后电流沿导线流向其他元件直到输出，要非常细节 → `draw.rs` 新增 `DrawOptions::flow_phase` 与 `draw_wire_flow`：仅对 `level == Some(1)` 的高电平导线绘制移动脉冲（4.2px 光晕 + 1.9px 亮核 + 两段渐隐尾迹，间距 30px，每线相位偏移 `i*0.173`，亮色 = `wire_high` 混白 55%）；`wire_flow_dirs` 用 BFS 从输出引脚（源）经导线节点到输入引脚（汇）统一定向，跨 T 型节点方向一致；`Shell::render` 运行中每帧用 `sim_clock` 计算 phase（周期 1.1s）→ `canvas.set_flow_phase(Some(phase))`，停止置 `None`。单元测试 `wire_flow_dirs_follow_source_to_sink`、`wire_flow_pulses_only_on_high_wires`。
2. 启动仿真要有过渡动画再进入运行中 → `Shell::run_transition: Option<Instant>`，420ms 内：画布绿色扫光带（30% 宽从左扫到右）+ 居中玻璃胶囊「● 启动仿真…」淡出 + 画布顶部 2px 绿色运行指示线；期间每帧 `request_animation_frame`。
3. 运行中屏蔽按钮（如颜色/主题操作）并做视觉区分 → `sim_running()` + `command_disabled(cmd)` 屏蔽新建/打开/关闭/导入/撤销/重做/剪切/粘贴/副本/删除/连线/标签/布线模式/旋转/翻转/拆分/隧道/吸管/编程/数据编辑/属性/恢复保险丝/插入为新/电路属性/ATF/测试编辑/自定义形状/通用参数/编号向导/标签引脚/前后缀/移除引脚号/全部主题命令；`execute_command` 守卫并弹 `toast.sim_locked`；`tool_button` 置灰（opacity 0.32、无 hover/指针）；`set_theme_choice` 守卫；设置页主题卡片 `SettingsDialog::set_locked` 置灰；`start_place`/`place_element_at`/`on_canvas_event` 编辑事件守卫；`SchematicCanvas::set_running` + `edit_allowed(locked, running)`（运行中仍可选中/查看/平移缩放/切换输入与开关/停止/单步/复位/保存/导出/视图切换，不可拖动/连线/放置/删除/属性）。
4. 拖动元件帧率低、适配 120/144/165Hz → `paint_commands` 轴对齐 `DrawCommand::Line` 改 `paint_quad`（网格线与正交导线不再逐条 tessellate）；`paint_commands` 字体只构造一次；`search_builtins`/`search_circuits` 空查询直接返回（不再逐帧对 2911 个库电路 fuzzy）；新增 `DIGITAL_RS_FPS_LOG` 帧率日志（`audit::log("fps N")`）；144Hz 显示器实测运行态 143.1 / 144.7 / 144.1 FPS。
5. 左侧元件库分类展开要加动画 → `LibToggle { index, started, opening }` + `LIB_TOGGLE_MS = 190`，`accordion_body` 按 `ease_standard` 对行高（`rows × (row + 1)`）与透明度做裁剪动画，`render` 期间请求动画帧。
6. 所有能点击的部分都要有动画 → 画布右键菜单项 `spring_hover` + 菜单入场 `fade_slide_in`；`item_picker` 行 hover 弹簧；主界面按钮统一 `spring_hover` + `.active()` 按压反馈；弹层统一 `fade_slide_in`/`fade_in`。

**真机验证截图**：`E:/digital-rs-target/round9_shots/flow_on_a.png` / `flow_on_b.png`（E1 开启后高电平导线脉冲沿 E1→节点→Q1/Y 方向移动，180ms 位移约 23px）、`run_transition.png`（启动扫光 + 「启动仿真…」胶囊 + 按钮置灰）、`locked_toast.png`（点击置灰连线按钮弹出「仿真运行中，请先停止仿真再编辑」）、`lib_expand_mid2.png` / `lib_collapse_mid2.png`（分类展开/收起中间帧裁剪）、`stopped3.png`（停止后恢复编辑态）。

### 9.15 Liquid Glass 视觉与交互高亮系统交接快照（2026-12-27 · 用户反馈后）

**用户反馈与对应修复**：
1. 不要传统科技蓝大面积选中背景，要珍珠白/银白/淡银蓝半透明玻璃叠层 + 柔和轮廓 + 内侧高光 + 轻浮阴影 → 每套主题新增 `selection/selectionStrong/selectionBorder/selectionInk/hoverGlass/focusRing/pressedShade/dragShadow`；`skin::{selection_fill,selection_shadows,hover_fill,press_shadow,drag_shadow,glass_overlay_shadows,press_feedback}`；`widgets::{button_colors,segment,tab,list_row,selection_shadow,press_shadow}` 与 `app.rs`（`BtnKind::Selected/ToolActive`、`view_button`、`library_row`、菜单项、`render_library_section`）、`dialogs.rs`（命令面板行、主题卡片、跟随系统行、字号胶囊、设置标签、语言分段）、`item_picker.rs` 及 7 个二级视图统一改为珍珠玻璃选中态。
2. Hover 轻微提亮 + 细腻边缘高光，不出现蓝色背景块 → `hoverGlass` 令牌 + `skin::hover_fill`，菜单/列表/工具按钮悬停均为半透明提亮。
3. Pressed 轻微缩小/内阴影/高光减弱 → `skin::press_feedback`（`active` 时 `opacity 0.90` + `pressedShade` 内阴影），应用于工具栏/标题栏/菜单/元件库/对话框/设置页控件。
4. Focus 柔和银色轮廓 + 轻微外发光，不用刺眼蓝色 → `focus` 令牌改银色、`focusRing` 柔光；`skin::focus_ring`、`widgets::{focus_ring_shadow,soft_focus_ring}`、`TextInput` 聚焦边框与光环全部银色。
5. 画布选中/拖动/网格 → `theme_map.rs` 将 `body_stroke_selected/pin_selected/hover/rubber_*/handle_fill` 映射到 `selectionBorder/selectionStrong`；`draw.rs` 选中元件银灰外晕 + 2px 轮廓 + 珍珠手柄、选中导线 6px 光晕 + 2.2px 芯线、悬停导线 5px 光晕、拖动元件 `dragShadow` 投影；`canvas.rs` 连线预览/吸附环/导线手柄/吸管/拖放预览改银灰，悬停提示改 `raised` + `hover` 边框；`tokens.json` 提升 `canvasGrid/canvasGridMajor` 与浅色 `wireLo` 对比度。
6. 浮层/输入框/开关 → `glass_overlay` 使用 `glass_overlay_shadows`（0 18 48 -12 + 0 4 12 -2 + 内高光/折射边），`glassStrong` 提亮到 0.80–0.84；`TextInput` 与 `input_container` 使用玻璃底 + 银灰边；`switch` 轨道内阴影 + 圆点投影；`LibraryDragPreview` 改玻璃卡片 + `drag_shadow`。
7. 背景层修正（用户反馈左侧面板出现黄色块）→ `ambient_backdrop` 移除蓝/橙/紫三团彩色环境光斑（橙色 `ambientB` 透过半透明玻璃面板显成黄色块），只保留窗口底色 + 极淡中性顶部高光；`ambientA/B/C` 令牌保留但不再使用。

**真机验证截图**：`E:/digital-rs-target/round10_shots/`：`lg_main.png`（浅色主界面：选择工具/元件树珍珠选中）、`lg2_hover_wire.png`（连线悬停玻璃提亮）、`lg2_tool_wire.png`（连线工具珍珠选中）、`lg_element_selected.png`（元件银灰外晕 + 珍珠手柄 + 检查器状态珍珠按钮）、`lg_settings.png`（设置页珍珠标签/主题卡片/字号/语言）、`lg_palette.png`（命令面板珍珠选中行）、`lg_ctx.png`（右键玻璃菜单）、`lg2_dark_main.png` / `lg2_dark_settings.png`（深色主题珍珠选中态）。

### 9.16 工具栏图标化 + 元件专用形状补齐 + 导线连接后可调整交接快照（2026-12-27 · 用户反馈后）

**用户反馈与对应修复**：
1. 工具栏除「原理图/波形/测试」外全部改为纯图标按钮（去掉中文文字）→ `app.rs` `tool_button`/`run_button`/`icon_button` 改 36×36 纯图标（16px），新增 `TooltipLabel`（`Render` 视图）经 GPUI `.tooltip()` + `.tooltip_show_delay(350ms)` 显示玻璃提示（`raised` 底 + `hover` 边 + `shadow_sm`，文案复用 `toolbar.*` 键）；运行中运行按钮保持 Primary 高亮 + 脉冲绿点，tooltip 显示「运行中」。
2. 元件形状（用户质疑全是通用矩形）→ 核对原版 `ShapeFactory.java`：RS_FF/D_FF/JK_FF/Monoflop/Counter/Register/RAM/EEPROM/子电路等在原版同样是 `GenericShape`（矩形 + 框内引脚名 + 框下短名 + 框上 Label），我们此前把短名画在框内导致文字重叠；原版有专用形状的元件我们此前缺失。本轮新增 `crates/digital-scene/src/symbols.rs`（`draw_custom_symbol`）与 `ElementShape` 新变体：Relay/RelayDT、NFET/PFET/FGNFET/FGPFET、Diode/DiodeForward/DiodeBackward、Fuse、PullUp/PullDown、Probe、PinControl、Multiplexer/Demultiplexer/Decoder、Splitter/BusSplitter、Driver/DriverInvSel、Break、Delay、SwitchDT、TransGate、BitSelector、Button/ButtonLED、LightBulb、RGBLED、PolarityAwareLED、Reset、Ground、VDD、NotConnected、ScopeTrigger、AsyncSeq、DipSwitch；`shapes.rs::small_local_body` 补齐各符号局部包围盒；`schematic.rs::compute_local_body` 对左右引脚通用元件按原版 `1..width*SIZE-1`、上下 10 边距计算；`draw.rs` 新增 `draw_generic_pin_names`（框内引脚名、时钟三角、反相气泡）与框下短名（`display_type_label` 对齐原版 `_short`：`RS`/`D`/`JK`/`Mono`/`Reg`/`RAM`/`EEPROM`/`Counter`/`Priority`/`LUT`/`SignEx` 等）。
3. 连线连接后不能再调整 → 根因：`on_mouse_down` 中引脚命中（8px）优先于导线端点拖动，连接在引脚上的端点永远无法拖动；且没有导线本体拖动。修复：`canvas.rs` 新增 `DragState::WirePoint`（端点/拐角/节点拖动，移动所有共点端点，`CanvasEvent::MoveWirePoint`）与 `DragState::WireMove`（导线本体拖动，共点端点跟随，`CanvasEvent::MoveWire`），均带实时预览；点击引脚不拖动仍起线（保留点击-点击/拖拽连线）；`S` 键拆分悬停导线；`document.rs` 新增 `move_wire_point`/`move_wire`（单步撤销、零长导线自动删除）；`app.rs` 接线新事件。
4. 左侧面板黄色块 → `skin.rs::ambient_backdrop` 移除彩色环境光斑（上一轮已改，本轮真机截图确认消失）。

**真机验证截图**：`E:/digital-rs-target/round11_shots/`：`shapes_fit.png`（48 元件总览）、`shapes_top.png`（Relay/RelayDT/FET/Diode/Fuse/PullUp/PullDown/Counter/Register/RAM/EEPROM/RS_FF/D_FF 100%）、`shapes_compact.png`（Probe/PinControl/Mux/Demux/Decoder/Splitter/BusSplitter/Driver/Break/Delay/SwitchDT/TransGate/BitSelector/Button/ButtonLED/LightBulb/RGBLED/PolarityAwareLED/Reset/Ground/VDD/NotConnected/Scope/Async/DipSwitch/RS_FF/D_FF/JK_FF/Monoflop 100%）、`tooltip_wire2.png`（工具栏纯图标 + 悬停「连线」玻璃提示）、`wire_leg_drag.png`/`wire_after_leg.png`（拖动导线本体，拐角跟随）、`wire_after_corner.png`（拖动拐角/节点）、`wire_after_endpoint.png`（拖动引脚上的端点脱离 + 悬空红环）、`wire_pin_click_fresh.png`（点击引脚仍可起线）。


## 10. 关键事实与记忆（含坑）

### 10.1 基线与规模数字（速查）

| 项 | 数值 |
|---|---|
| 参考源码规模 | `src/main/java` 840 文件 / 101,222 行；`src/test/java` 245 文件 / 24,528 行；v0.31→master 顶层类 750→840（+89 `package-info` + `CLI`，无新功能类） |
| 语料 `.dig` | 共 727：`src/main/dig` 330（含 `lib/` 132）+ `src/test/resources/dig` 390（`dig/test` 216 + 其他 171）+ `src/test/resources` 其余 7 |
| 元件 | 109 内置（108 树内 + 1 遗留 `Diode`）+ 126 库电路 + 6 个 `-inc` 片段 = 241 行；74xx 库电路 118 个 |
| 属性键 `Keys` | 138 个（`keys_full.tsv`） |
| 语言 | 7：en 1634 / de 1634 / es 1619 / fr 1616 / it 1535 / pt 1619 / zh 1615 键；zh 缺 19 键（`lang_missing.tsv`） |
| `.fsm` 示例 | 9 个（counter10、rotDecoderMealy/Moore、SevenSegCounter、stepperHalfStep/Simple、trafficLightBlink/Medwedew/Moore） |
| 功能审计 | 146 ID / 14 域（计数见 §9.1 第 4 行） |
| 测试基线 v0.31 examples | 189 文件 / 98 带测试 / 414 用例 / 98 文件通过 / 414 用例通过 / 79.6 s |
| 测试基线 master `dig/test` | 216 文件 / 180 带测试 / 201 用例 / 176 文件通过 + 4 预期失败 / 197 行过 + 3 行失败 + 1 错误 / 110.1 s |
| master `src/main/dig` | 330 文件 = 198 非 lib（102 带测试、420 用例，419 启用）+ 132 lib（53 带测试、103 用例）；启用合计 522 |
| 预期失败夹具（`dig/test`） | `fet/burn_Error.dig`（exit 1，33%）、`switch/burn2Error.dig`（exit 2，`err_pullUpAndDown`）、`switch/burnError.dig`（exit 2，`err_burnError`）、`transp/crossTestError.dig`（exit 1，`err_duplicatePinLabel`，0 行失败但退出 1） |
| 视觉稿 | 4 主题 × 6 屏幕 = 24 张 PNG（1440×900）；主题：`inkline`/`graphite`/`blueprint`/`phosphor` |
| 超越清单 | 18 项 SUP（SUP-01…18）+ 26 条源码证据 E01–E26 + 4 项行为偏差候选 D-01…D-04；`docs/design/surpass.md` |
| 原版基准（JDK 27 / v0.31） | JVM 启动 63 ms；`CLI` 帮助 612 ms；FullAdder `CLI test` 1.997 s；Conway `stats` 2.358 s；Conway `svg` 3.056 s（输出 5.73 MB）；examples 基线 79.6 s；dig/test 基线 110.1 s |
| 大电路语料 | `Conway.dig` 3,087 KB / 6,010 visualElement / 14,554 wire；`Multiply8BitTable.dig` 917 KB |

### 10.2 原版行为修正与怪癖（**不要"修正"**，对等优先）

- **Div 除零**：`core/arithmetic/Div.java` 有符号与无符号分支都在 `bv == 0` 时把除数置 1（`if (bv == 0) bv = 1;`）——不是报错也不是 X。
- **测试比较 64 位怪癖**：`MatchedValue.mask = (1L << bits) - 1`；`bits==64` 时 Java 移位取模 → `mask=0` → 走 `mask==0` 的完整 64 位精确比较；`bits<64` 时按 mask 截取（期望值高位被忽略）。详见 `test-corpus.md` §4.6。
- **测试时钟列**：`C` 行依次 `doStep` → 时钟拉高 `doStep` → 时钟取反恢复 → 最后再 `doStep`（共 3 次）；行发射流式执行（`while` 依赖实时输出）；零行用例不算通过（`failed (100%)`）。
- **测试环境细节**：`X` 输入展开成 `2^k` 行、描述追加 `;X=<n>`；`/pin` 按引脚号解析；`_out` 回读双向输入；`declare` 为 64 位输出；`init/memory/program` 在 `model.init()` 前一次性应用；`random()` 用 Java `Random` 无符号余数，seed 默认 `currentTimeMillis`；`resetRandom;` 复位到同一 seed。
- **`TestExamples` 语义**：`*Error.dig` 必须失败（14 个夹具，名字以 `Error.dig` 结尾）；标签含 `"Failing"` 期望不通过；lib 路径电路 `lockedMode=true`；泛型电路需解析并清理 `GEN_ARGS_KEY`/`GenericInitCode`；`dig/test` 静态 201 用例但断言 199（`crossTestError.dig` 与 `fet/burn_Error.dig` 在 `ToBreakRunner` 构造期抛错提前返回，不计入）。
- **v0.31 额外输出**：`74xx/CrazySmallCPU.dig` 模型加载期多 18 行旧 ROM 日志；`processor/ProcessorHDLTest.dig` 的 `JMP short back` 为禁用用例（144 总/143 启用）。
- **CLI 怪癖**：所有消息（含错误）走 **stdout**；布尔参数是开关（出现即取反、不消费值）；位置参数按非可选槽位顺序填，可覆盖先前 `-name` 值且不移动游标（`test -circ a.dig -verbose maybe` 会把 `-circ` 改为 `maybe`）；帮助里的 `(def: …)` 显示当前值（可能已被改写）；未知子命令含 `-h` → 101；`test` 退出码 = 失败计数（`ErrorDetector` 追加错误也各计 1）；`-tests` 只取测试文件的 Testcase。详见 `cli.md`。
- **原版快捷键事实**：**原版没有 `Ctrl+,` 设置快捷键**（仅菜单 Edit → Settings；`Ctrl+,` 是新设计新增）、没有 `Ctrl+Shift+N`、没有"双击进入子电路"（在自定义电路元件属性对话框点"打开电路"按钮 `attr_openCircuitLabel`）；`F11` = 运行全部测试；`Ctrl+0..9` 保存视图/`0..9` 恢复；`P`（烧录）在锁定电路中也可用；`F4` 演示模式、`F5` 元件树、`F6` 数据表、`F7` 快进到断点、`F8` 运行测试、`F9` 分析、`F1` 适应窗口。
- **v0.31 可作 master oracle**：无新功能类、132 库文件逐字节一致；master 示例多 10（`graphicRam/mandelbrot/*` 5、`test/*` 5）少 1（`hdl/BASYS3_IOs.dig`）；`test/CounterWithTest.dig` 含 `Failing` 标签。
- **设计数据**：四主题强调色 `inkline #B83A24`、`graphite #D68E58`、`blueprint #1565A8`、`phosphor #58E397`；画布底纹：墨线/石墨/荧光点阵、蓝图网格；标题栏 36 / 标签栏 34 / 工具栏 40 / 左面板 256 / 右检查器 296 / 状态栏 26；最小窗口 1120×720；动效 80/120/180/260/360 ms，缓动 `cubic-bezier(0.2,0,0,1)`；命令面板 `Ctrl+K` 宽 580、距顶 92；字号阶梯 12/13/15/20/28/40，最小 12px。
- **CLI 对拍归一化**：路径分隔符、换行（CRLF→LF）、locale（建议固定 `en` 或分别做 zh/en 两套快照）、过滤 `CrazySmallCPU` 的 18 行旧日志；`err_testDataExpected…` 英文原文尾部带 4 个空格+换行须照搬。
- **超越与"不修正怪癖"的边界**：`design/surpass.md` §5 的 D-01…D-04 是仅有的"改变旧可观察结果"候选（zh 缺 19 键补中文、启动不自动联网检查更新、自动保存/恢复默认开启、宽位宽 >64 位 opt-in），须用户确认后才改默认；其余 SUP 都是内部重实现（对拍证明等价）或默认关闭/纯增补，不触碰本节怪癖。
- **原版源码缺陷快查（详见 `surpass.md` §2.2）**：`UndoManager.undo` 从初始态重放 O(历史)；`ValueTable.add` 用 `remove(0)` 为 O(n)；`DataPlotter.drawTo` 每次重绘克隆整表；`Circuit.save` 直接截断写入无原子性；`SettingsBase` 解析/写入异常静默吞掉并写注册表 Preferences；`CircuitTransferable` 只有文本 XML 且直接 `fromXML`；`JarComponentManager` 全信任 `URLClassLoader` 无卸载；`Main` 每电路一个 JFrame、强制 Metal LAF、0 处 `AccessibleContext`/`setMnemonic`、启动自动联网检查更新；`lang_zh.xml` 比 en 少 19 键。
- **M1 切片 4（处理器元件 + 测试初始化 + Generic，2026-12-23）**：
  - `Mul`：输出位宽 `min(2*Bits, 64)`；`Bits>32` 在建模型期报 `Only 32 bits allowed, but {bits} bits found!`；`Signed` 时按输入位宽符号扩展后 i64 相乘，否则无符号乘，结果按输出位宽截断。
  - `Neg`：二进制补码取负（i64 wrapping，再按输出位宽截断）；引脚 `in`/`out`。
  - `Reset` 默认 `invertOutput = true`：构造时输出 `!invertOutput`（默认 0），`clearReset()` 后输出 `invertOutput`（默认 1）。`Model::init` 在**首轮 `doStep(noise)` 稳定之后**再释放所有 Reset 并追加一次无噪声 `doStep(false)`；任何测试行执行之前完成。
  - `valueIsProbe`：`Register`/`D_FF`/`D_FF_AS`/`JK_FF`/`T_FF`/`Counter` 在 `Label` 非空且 `valueIsProbe=true` 时额外注册一条带节点 setter 的测试输出信号（名字取 `Label`，子电路内 `*` 已替换为 `combineNames` 后的子实例名；值指向输出 Q/out，并进入 `getTestOutputs`）。`init <探针>=v` 会调用节点 setter 修改内部状态并立即更新输出；`Signal` 存储名会 trim 并把空格换 `_`，测试查找名不 trim。
  - `init`/`memory`/`program` 全部在 `model.init()` 之前按出现顺序执行；`program(...)` 替换（不是追加）唯一被 `isProgramMemory()` 标记的程序存储器内容（`ROM.setData` 换引用，RAM 系 `setDataFrom` 拷贝）；找不到报 `No program memory found! The program memory needs to be flagged as such.`、多个报 `Multiple program memories found! Only one program memory is allowed.`；`memory <label>(addr)=v` 只匹配 `RAMInterface` 且 `getLabel().equals(name)`，0 个报 `No memory "{name}" found in the model!`、多个报 `Multiple memories "{name}" found in the model!`（`GraphicCard` 也是 `RAMInterface`，但 `isProgramMemory()` 恒 false）。
  - `RAMSinglePort`：`A,str,C,ld` + 双向三态 `D`（第 5 个输入是 D 回读网）；C 上升沿且 `str` 时写 `D` 值；`ld` 为 1 输出 `memory[A]` 否则高阻；`addr` 仅在 `ld||str` 时更新。
  - `GraphicCard`：`A,str,C,ld,B` + 双向 `D`；`size = 2*graphicWidth*graphicHeight`、`addrBits` 为满足 `1<<a` ≥ size 的最小 a（默认 160×100；20×20 → size=800、addrBits=10；.dig 里的 `AddrBits` 属性被忽略）；`isProgramMemory=false`；非 GUI 下仅作为无声卡 RAM 仿真。
  - Generic 机制（`ResolveGenerics`）：复制电路 → 阶段 A 只跑 `GenericCode` 元件（第一个跑完即锁 `global` 写权限）→ 阶段 B 跑所有其余带 `generic` 的元件 → 追加 `addWire` 的新导线与 `addComponent` 的新元件；`this` 仅对非自定义（非 `.dig`）元件绑定，.dig 元件绑定 `setCircuit(name)` 改名；`args` 读取沿 `args` 链回退（子电路可读父电路解析时声明的变量，如 `inBits`）；`export x := e` 声明到元件根作用域，随快照成为子电路 args；`Testcase.hasGenericCode()` 判 `generic` 属性原串非空（不 trim），命中时用 Testcase 的 args 解析顶层 generic 电路，否则用 `GenericInitCode`（必须恰好 1 个 `enabled=true`）；`addWire`/`addComponent` 坐标单位为 20px 网格；`addComponent` 对泛型子电路返回的上下文只允许 `:=` 声明新参数，`=` 不可用。
  - HGS 值语义要点（供调试）：整型一律 i64 wrapping；`=` 是相等比较、`:=` 是声明；`>>` 为无符号右移；`& | ^` 两侧均为数字才按位否则按 bool 且不短路；字符串 `+` 拼接任意值；`random`/`panic`/`bitsNeededFor`/`int` 为内建。
- **M1 切片 3 后续实跑确认的细节（`a9af06a`，2026-12-22）**：
  - `Ground`/`VDD` 的输出位宽不是 1，而是按元素 `Bits`（未指定时由输出网推断）；`VDD` 输出 `mask(bits)`，两者均为常量（`is_constant = true`）。此前硬编码 1 位导致 `74157.dig` 的 Multiplexer at `(440,220)` 报 `There are 4 bits needed, but 1 bits found`。
  - `EEPROM` 与 `RAMSinglePortSel` 的数据引脚 `D` 在 Java 中是 `setBidirectional()`，网表构建需作为 `PinDir::Both` 回读（否则 builder 把输入数少算 1，报 `index out of bounds: the len is 4 but the index is 4`）。
  - `RAMSinglePortSel` 是电平写语义：`CS && WE` 写 `D` 到 `Addr`，`CS && OE && !WE` 输出存储值，否则 high-Z；`Terminal` 没有模型输出，只观察 `C`/`en`（GUI/console 侧消费）。
  - `InverterConfig` 在门元件内由 `GateNode` 消化；其余元件需为被选中的输入引脚插入独立反相节点（`NodeWithoutDelay`）。
  - 预初始化：Java 在 `Model.init()` 之前由构造函数/连线确定初值，Rust 需在 `build_into()` 末尾做 8 轮 `resync_buses()` + 反相信号同步 + `resync_dynamic_nets()`，否则开关网络/总线/反相输入在首个噪声微步前不一致。

- **M1 切片 3 实跑确认的细节（2026-12-22）**：
  - 坐标变换：Java `VisualElement.getTransform` = `mirror * TransformRotate(pos,rot)`，即**先本地镜像再旋转**（我们此前写反，`DaddaMultiplier` 旋转+镜像的 Splitter 引脚全错）。
  - 开关/晶体管网络：开关端子为双向引脚（Java `Pin.Direction.both`，驱动信号即自身输出、读取值为所在网段解析值）；双驱/带 pull 的网段为弱总线，闭合双向开关把两侧网段合并成同一组驱动解析，单向 FET 统一为 **S→D**（NFET 引脚序 D,S 取 FROM2TO1；PFET 引脚序 S,D 取 FROM1TO2）；短路（burn）与上下拉冲突延迟到模型稳态（Java `STEP` 事件）抛错，TransGate 两控制端同为非高阻且相等时报 `The two control inputs of a transmission gate must be inverted!`。
  - Splitter 端口语法：`b*count`、`from-to`、单个位宽三种；名称规则 bits=1→`pos`，bits=2→`pos,pos+1`，否则 `pos-pos+bits-1`；输入端口须覆盖且不重叠，输出总位宽不得超过输入。
  - DiodeForward/DiodeBackward 是带上/下拉电阻约束的弱驱动（Forward 需输出网有 PullDown、Backward 需 PullUp；不满足报 `Diode needs a pull ... resistor at its output!`）。
  - EEPROM / RAMDualPort / BusSplitter / PowerSupply 的读写边沿与高阻行为按 Java 源实现；DataField 文本格式为逗号分隔十六进制（`count*hex` 重复）。

- **M1 切片 2 实跑确认的细节（2026-12-22）**：
  - `Const` 的 `Keys.VALUE` 默认值是 **1**（不是 0），且输出 `setConstant()`；默认 0 会让 `CompRC`/`Comp7485Parall` 等把常量当 EN 的电路全错。
  - 子电路形状（`ShapeFactory.getShape`）：实例 `shapeType` 非 `DEFAULT` 时覆盖电路属性；`CUSTOM` 且 `customShape` 为空（`drawables` 与 `pins` 均空）时因 Java `switch` fallthrough 回退到默认 `GenericShape(shortName, inputs, outputs, label, showPinLabels=true, width=电路Width)`；缺端口引脚报 `The custom shape does not define a pin {name}`；`CUSTOM` 引脚查表顺序 outputs 再 inputs。
  - `LayoutShape`：`PinList.allHavePosDeltas` 恒为 false（源码 quirk，`layoutShapeDelta` 实际不生效），`height=max(left,right,Height)`、`width=max(top,bottom,Width)`（默认 3），`delta=(length+2)/(n+1)`、`pinsOnly=delta*(n-1)`、起始偏移 `(length-pinsOnly)/2`（Java 整除向零）；重复标签报 `Pin '{label}' in component '{name}' exists twice.`（name=实例 Label 否则子电路文件名）。
  - `DILShape`：`width=电路 Width+1`，`pinCount` 至少 2 且为偶（`assignNotAssigned` 首次即使空列表也会把 `num=1` 计入 `pinCount`），`pinNumber` 缺失/重复/非法依次补第一个空号；引脚坐标 `num<=pinCount/2` 在左 `(0,(num-1)*40)`，否则在右 `(20*width,(pinCount-num)*40)`。
  - 子电路扁平化语义：子电路 `In/Out/Clock` 不实例化为模型节点，父引脚坐标与子端口元素坐标并入同一并查集即等价于 `ModelCreator` 的 net 合并（含端口直连穿透、未连接输出网保留）；每个实例独立命名空间；Tunnel 只在同一电路实例内按 `NetName` 合并；子电路内 LED 等非 IO 元件仍按普通元件处理（其 Label 可成为模型输出）；嵌套 Label 中的 `*` 用 `combineNames`（父-子）替换；`isGeneric` 子电路当前明确报 `Generic circuit not supported yet: {name}`。
  - 库根：Java `ElementLibrary` 同时加载 jar 旁内置 `lib/`；`digital-rs` 对应 `DIGITAL_RS_LIB`（路径列表）+ exe 旁 `lib/`，与电路父目录主库合并（主库优先）。

- **M1 切片 1 实跑确认的细节（2026-12-22）**：
  - 失败单元格格式为 `E: {期望} / F: {实际}`（`MatchedValue.toString` 先传 `expected`；v0.31 jar 实跑 `E: 0 / F: 1` = 期望 0、实际 1）。`cli.md` §2 原先"实际/期望"的解读有误，已更正。
  - XStream 用 `reference="../../../../visualElement[N]/.../rotation"` 复用先前对象（`mux.dig` 第二个 `Not` 的旋转引用第一个；12 个语料 `.dig` 含 `reference=`，另有 1 处 `poly` 引用）；解析属性时必须按相对路径解析，否则旋转/镜像后的引脚坐标全错。
  - 属性键名：`In` 默认值键为 `InDefault`（值形如 `<value v="1" z="false"/>`）；Testcase 启用键为小写 `enabled`；`rotation` 值是 `<rotation rotation="3"/>` 对象；逆变配置为 `<inverterConfig><string>In_1</string>…</inverterConfig>`。
  - `Model.doMicroStep`：**无噪声**=先全部 `readInputs` 再全部 `writeOutputs`；**有噪声**=洗牌后逐节点 `readInputs(); writeOutputs();` 立即生效（RS 锁存器等靠这一点收敛；若错误地也做两阶段会振荡报错）。
  - `Model.modify`/输入驱动：设置信号后观察者节点按 `Node.version != stepCounter` 去重加入下轮更新队列；外部驱动输入后需 `doStep()` 才会传播并稳定。
  - `SignExtend(bits=0, v)` 按源码实际为：`mask=0`、`signBit = 1L << -1 = 1<<63`，故 `v<0` 时返回 `-1`、否则 `0`（与 `test-corpus.md` §4.5 的"返回 0"描述不一致，以源码为准）。

- **CLI `svg`/`stats`/`run` 实跑确认的细节（2026-12-23，`a1da6f5`）**：
  - `GraphicLineCollector` 的合并线分组存于 `HashMap<Style, PolygonSet>`，v0.31 `Style` 未覆写 `equals/hashCode`（按对象 identity 哈希迭代），同一 SVG 两次 Java 运行合并线顺序可能不同；对拍必须把 `<g stroke-linecap="square">` 后到首个 `<g>` 之前的线路径排序归一化，不能要求逐字节同序。
  - SVG 文本宽度依赖 AWT Dialog 字体度量（24/17.14/20/14.29/18/12.86/12/8.57/12.24 px × plain/italic ASCII 95 字符），已生成 `svg_metrics.rs`；`Index` 上下标宽度按基字号计算（不是 /1.4）；路径坐标为整数、圆/文本坐标为 Java float 格式（整数补 `.0`），`rotate(-90,x.0,y.0)` 用 float。
  - 文本标记解析 `$` 数学/斜体、`_` 下标、`^` 上标、`~` 上划线、`\` 命令；`-LaTeX` 按 v0.31 `LaTeXFormatter`/`TextFormatLaTeX`：非数学 `&` → `\&`、数学 `&` → `\ &\ `、`≥` → `\geq\!\!{}`、下标/上标顺序先 `^` 后 `_`、字号不等于 24 时包 `{\footnotesize …}`（字号名按 `(raw*24)/63` 取最接近）；`-pinsInMathMode` 把 `SHAPE_PIN` 强制斜体、`INOUT` 在未开启时取消斜体。
  - 子电路默认 Generic 形状端口取自 `pins::subcircuit_ports`（不是 `element_pins`），框宽取子电路 `Width`、背景取 `backgroundColor`（默认 `(255,255,180,200)`）；`shapeType=CUSTOM` 解析 `customShape.drawables` 的 poly/line/circle/text 与 pins/label；Decoder/Demultiplexer 画 DemuxerShape 梯形+右侧 `0`，Multiplexer 画 MuxerShape 梯形+左侧 `0`；Switch 的闭合键是 `Closed`（大写 C），打开时斜线 `(0,40i)→(36,40i-10)`、虚线 `(20,-y3+(poles-1)*40)→(20,-y3-20)`、细线 `(10,-y3-20)→(30,-y3-20)`；Splitter/BusSplitter 的展开键是 `splitterSpreading`（默认 1）。
  - `stats` 复刻 Java `Statistics`：按 `(类名, inputs, bits, addrBits)` 排序，CSV 列 `Component,Inputs,Bits,Addr. Bits,Number`；`pullUp`/`pullDown` 行仅当对应网有真实 Java Node 驱动时才计数（`has_node_driver`），开关网仅当含 NFET/PFET/FGNFET/FGPFET/TransGate/Relay/RelayDT 等节点时计数；`element_stats` 映射元素到 Java 节点类名与 Countable 元数据（Multiplexer `inputs=1<<sel`、Decoder `bits=1`、GraphicCard `ceil(log2(w*h*2))` 等）。
  - `run`：无时钟或时钟未 `runRealTime` → `No running clock found in circuit!`；`500000/freq < 1`（freq > 500 kHz）的时钟多于 1 个 → `Only one clock component with high frequency is allowed.`；`model.init()` 后模型已关闭（如 init 期 burn）则无 STARTED、正常退出 0；否则按实时时钟 toggle 并 `do_step()` 直到模型关闭。`preloadProgram` 在 init 前按电路根属性 `preloadProgramFile`/`bigEndianSetting` 解析 hex 写入程序存储器（0 个报 `No program memory found! The program memory needs to be flagged as such.`，多个暂报错未实现 MultiValueArray）。
  - SVG 写文件失败时 Java 会**删除目标路径**（若传已存在目录则目录消失），Rust 仅报 `Error writing file {path}.` 不删除；对拍写错误需为两侧分别创建输出目录。

### 10.3 尚未实现的承诺（防止误以为已完成）

- 146 个产品功能：**65 已实现（待验收）/ 74 部分实现 / 5 未实现 / 2 暂缓；0/146 已验收**（第五轮 S28 逐项核对，见 `docs/parity/parity-matrix.md` §1 与 `E:/digital-rs-target/round5_acceptance_report.md`）。未实现 5 项：FILE-10（GIF 导出）、EDIT-07（吸管）、EDIT-10（编号/标签工具）、EDIT-11（测量排序）、SIM-12（GlobalValues）；暂缓 PLAT-02/03（macOS/Linux，用户 2026-12-22 决定）。
- 高优先缺口（详见 S28 报告）：GUI SVG/PNG/ZIP 导出入口、最近文件菜单、设置对话框 ~20 项、F6 数据表/Data 图、B/G/F7 断点、实时时钟 GUI、FSM 运行高亮接线、TEST-03 行恢复、Transitions UI、ATF 导出 UI、WASM 示例插件/迁移指南、CLI 7 语言、docu PDF 随包、tag/CHANGELOG；FSM 撤销/重做未实现。
- 真机验收未做：SUP-06 60 fps/首窗 260 ms、SUP-17 微软拼音/200% DPI/Narrator、SUP-16 标签/命令面板计时、原版 Digital 真机剪贴板三向与多格式剪贴板；`nfr_startup` release 复测待重建 release 后执行。
- `docs/design/mockups/index.html` 中数据（`count4.dig`、`traffic_fsm.dig`、`count4_tb.dig`）是设计示例，未替换为真实 `.dig`/仿真结果。
- 视觉稿未覆盖：HDL 编辑器、设置对话框、插件管理器、导入向导的详细稿（进入对应里程碑前按 design brief 补）。
- 对拍脚本 `scripts/check_cli_examples.py`、`scripts/check_cli_commands.py`、`scripts/bench.py`、`scripts/nfr_bench.py`、`scripts/sup_kill_test.py` 已创建；`scripts/compare_cli.py` 未创建；NSIS/便携打包脚本 `scripts/package.ps1` 已可用。

## 11. 开放问题（待用户确认）

> 来源：`parity/feature-audit.md` §17（Q1–Q10）+ 本次设计与交接新增（Q11–Q13）。**未答复前按"当前建议"作为临时默认值**，不阻塞 M1 骨架；涉及对外发布的（Q1/Q10）在 M4 前必须确认。
>
> **用户答复记录（2026-12-22）**：对上一条评审消息（6 问）回答"**5.先只做windows 6.合适**"——即本表 **Q7 关闭**（先只做 Windows，macOS/Linux 暂缓，详见 §4/§7.1 与 parity-matrix §3 第 8 条）与 **Q11 关闭**（文档位置/格式保持现状）。其余问题仍待答复。
>
> **超越清单待确认（2026-12-22 新增）**：D-01 zh 缺 19 键补中文、D-02 启动不自动联网检查更新、D-03 自动保存/恢复默认开启、D-04 宽位宽信号（>64 位）opt-in——详见 [`design/surpass.md`](design/surpass.md) §5；未答复前按"建议"列准备实现，默认值保持原版行为。

| # | 问题 | 当前建议（临时默认） | 阻塞/影响 |
|---|---|---|---|
| Q1 | 应用显示名与可执行文件名、包标识、发布者 | 显示名 **Digital RS**（标题栏暂用 `Digital-RS` 字标），可执行文件 `digital-rs.exe`，包标识 `dev.zsf0201.digital-rs` | NSIS、文件关联、图标、关于页；M1 内可先占位 |
| Q2 | 是否保留原版 `ColorScheme` 预设/自定义配色（四主题之外） | 四主题取代；SVG/PNG 的 `-highContrast`/`-monochrome` 保留；自定义配色不进 M1–M4 | 仅 GUI-13 标记 |
| Q3 | 是否读取旧 `.digital.cfg`/Java Preferences 迁移设置 | 不读取；M3 可加低优先级"导入 Java 设置"工具 | 无 |
| Q4 | `experimental` 模式（动画 GIF 导出）是否保留 | 保留隐藏开关/CLI 标志，M4 补齐 | FILE-10 排期 |
| Q5 | MIDI / Telnet 后端优先级与许可 | Telnet 用纯 Rust 标准库；MIDI 用 `midir`（MIT）或延后到 M4 | PERIPH-05/06 |
| Q6 | CI 是否安装 JRE + 下载 v0.31 `Digital.jar` 作对拍 oracle | jar 不进仓库；CI 可选 job 用 `DIGITAL_REF_JAR` secret/缓存；默认 `cargo test` 只跑内嵌黄金用例 | PLAT-04、test-corpus L4 |
| Q7 | macOS 签名/公证证书；Linux 发行格式 | **已确认（2026-12-22，评审消息第 5 问）：先只做 Windows**——macOS/Linux 打包、签名与 CI 暂缓，待用户后续指示恢复；恢复时再定证书与发行格式 | **已关闭（暂缓，非偏差）** |
| Q8 | 是否随包分发原版 `docu/*.pdf` 与示例 | `lib/`（132）+ `examples/`（v0.31 189 + master 增补，按 GPL-3.0 保留 NOTICE）随包；PDF 许可证核对后再定，帮助中心提供中文重写版 | PLAT-05、GUI-11 |
| Q9 | 四主题之外是否加高对比度主题 / 紧凑密度（行高 24） | 不做；四主题已含浅色/深色各二且对比度全过 | I18N-04 范围 |
| Q10 | GitHub 仓库 URL（推送与 CI 实跑） | **已提供（2026-12-22）**：`origin=https://github.com/zsf0201/digital-rs.git`，已推送多次；GitHub Actions 首跑结果尚未核验 | **已关闭**（CI 实跑待核验） |
| Q11 | 交接/进度文档的位置与格式偏好（当前 `docs/PROJECT.md` + `docs/parity/` + `docs/design/`） | **已确认（2026-12-22，评审消息第 6 问）：合适**——保持现状：单一 `PROJECT.md` 总文档 + `parity/` 专项文档；每次任务追加进度日志 | **已关闭** |
| Q12 | 四主题与视觉稿评审意见：首选主题/默认策略、是否调整布局或配色 | 首次启动跟随系统浅/深（映射墨线/石墨），之后以用户选择为准；四主题等权 | M1 主题落地 |
| Q13 | 应用正式命名相关的中文名/字标写法（`Digital-RS` 或 `Digital RS`） | 标题栏 `Digital-RS`（`RS` 用强调色），安装包/关于页用 `Digital RS` | 同 Q1 |

## 12. 接手手册：如何继续

### 12.1 开工检查清单

1. 读 §9（当前进度）、§11（开放问题），再看 `parity/parity-matrix.md` §0/§1/§5。
2. `git -C C:\digital-rs log --oneline -8` 与 `git status`（应干净；`main` 分支；origin 已配置，推送走代理 `127.0.0.1:7897`）。
3. 检查环境：`D:\digital-ref\Digital` 与 `D:\digital-ref\Digital-v0.31\Digital` 存在；`.tools/fxc/fxc.exe` 存在（否则 `powershell -ExecutionPolicy Bypass -File scripts/fetch-fxc.ps1`）；`E:\digital-rs-target` 可用。
4. 跑基线：`python scripts/check_docs.py`；`python scripts/gen_tokens.py --check`；`cargo test --workspace`（按 §8.2 设置环境变量与日志重定向）。
5. 如用户已给远程 URL：`git remote add origin <url> && git push -u origin main`，观察 GitHub Actions 首次运行（`.github/workflows/ci.yml` 未经实测，失败先修 CI）。

### 12.2 M1 建议顺序（评审通过后；可按用户明确指示调整）

1. **契约与骨架（wk3 前半）**：
   - 定义 `digital-core` 公共接口：`Bits`/`ObservableValue`（多比特、每比特 0/1/X/Z）、`Signal`、`Clock`、`Model` 事件与观察者、`Node` trait、`ErrorDetector` 接口；写接口级单元测试（值模型/网络合并/驱动冲突）。
   - 定义 `digital-formats::Circuit` 数据结构（元素/属性/导线/测量顺序/测试数据，未知属性保原始值）与 `.dig` reader（先覆盖 727 语料的读；writer 随后做往返测试）；解析器/写入器对应的 XStream 类型标签清单见 feature-audit FILE-01。
   - `digital-ui`（或先在 `crates/app` 内分模块）加载 `tokens.json` 为 `Theme` Global；实现四主题切换（260 ms 过渡、持久化）与最小窗口骨架（TitleBar/TabBar/Toolbar/左右面板/StatusBar）。
   - 拆分 `crates/app/src/main.rs`（当前含 spike 与 `text_input.rs`），保留可执行名 `digital-rs`；`CLI` 子命令分支必须不初始化窗口/GPU。
   - 同步落实超越基线（`design/surpass.md` §6 M1 切片）：保存走原子写（SUP-07 基础）、编辑走统一命令栈（SUP-03 基础）、仿真快照无锁版本化（SUP-01/04 接口预留）、`check_i18n` 门禁与运行时语言切换（SUP-13）、配置不写注册表（SUP-08）、剪贴板安全解析（SUP-09）、标签/命令面板/查找（SUP-16）、UIA 能力技术验证（SUP-17）；较重的 SUP 先留接口，M2/M3 补齐。
2. **画布 + 仿真最小闭环（wk3–4）**：加载 `lib/` 元件库目录；用 `crates/scene` 相机/裁剪渲染真实 `.dig`（只读）；`digital-core` 事件驱动 + 基础元件（And/Or/Not/XOr/In/Out/Clock/Switch/LED/Tunnel/Splitter/Const/Ground/VDD/Probe）→ 跑通 `combinatorial/FullAdder.dig` 等简单示例；画布缩放/平移/适应窗口/选择（`shortcuts.md`）。
3. **编辑主链路（wk4–5）**：放置/移动/连线/折线/删除/撤销重做/复制粘贴/属性对话框/标签与隧道/查找；快捷键与鼠标按 `shortcuts.md` 逐项核对。
4. **测试解析器 + 执行器 + CLI `test`（wk5–6）**：按 `test-corpus.md` 实现 `digital-core::testing` 与 `digital-cli test`；目标：v0.31 `examples` 98 文件/414 用例全过（`test_baseline.json`），`dig/test` 4 个 `*Error` 行为一致。
5. **并行展开**：接口冻结后按 §7.2 启动 A–E 子代理（元件全量、格式往返/对拍、UI 面板/波形/主题、分析/FSM、i18n/打包），每完成一个切片即合并、跑测试、更新 §9 日志与 `parity-matrix` 状态。
6. **契约变更**：任何公共数据结构/接口变化，先改文档/接口再通知全部流；不要在一个 PR 中同时改多个流的核心数据结构。

### 12.3 每任务收尾模板（照抄执行）

1. 验证：`cargo fmt --check`（若已配置）、`cargo test --workspace`、`python scripts/check_docs.py`、`python scripts/gen_tokens.py --check`（涉及设计时）；把命令与结果写进日志。
2. 更新本文档 §9.1：追加一行 `| YYYY-MM-DD | 任务摘要 | 产出路径 | \`hash\` | 验证结果 |`（未提交时 hash 暂写 `pending`，提交后回填）。
3. 更新 `parity/parity-matrix.md`：§1 对应能力域状态/备注；§4 证据（若有）；§5 快照；新偏差 → §3。
4. 更新 §10（新坑/新事实）与 §11（用户答复）。
5. 提交：`git add -A && git commit -m "<type>(<scope>): <摘要>"`（type：`feat`/`fix`/`docs`/`design`/`chore`/`test`/`refactor`；scope 如 `core`、`ui`、`parity`、`progress`、`design`）。有远程后：`git push` 并确认 CI 通过。
6. 告知用户：完成了什么、怎么验证、下一步/需要用户决定的事（中文、简洁）。

### 12.4 给新编辑/模型的续作提示词（可直接粘贴）

> **2026-12-23 更新**：跨编辑器完整接管时，优先使用 [`HANDOFF_PROMPT.md`](HANDOFF_PROMPT.md) 中的完整详细提示词（含真实状态、过时文档口径警告、执行顺序决策、精确命令、陷阱与完成定义）；下面短版仅作快速续作参考。

```text
你在接手 C:\digital-rs 的 Digital-RS 项目：用 Rust + GPUI 0.3 原生重写 Helmut Neemann 的 Digital（逻辑电路设计与仿真器），GPL-3.0；用户要求功能对等“一个功能不落”（146 个审计 ID），唯一有意功能性偏差是 Java 元件 jar → WASM 插件 ABI；界面按四主题重设计（墨线/石墨/蓝图/荧光）。用户 2026-12-22 新要求：功能对等是下限，还要深入研究原版实现缺点并用 Rust/GPUI 换方式完全超越（docs/design/surpass.md 的 SUP-01…18）。用户已明确要求你全面接手开发、测试、验证、文档与提交推送，且每次完成都要记录进度/记忆（多编辑器协作）。

请先按顺序阅读（不要跳过）：
1) docs/PROJECT.md —— 背景、需求、硬约束、决策、架构、环境与工具链坑、进度日志（§9.1）、原版怪癖与切片实跑确认（§10.2）、接手手册（§12）。
2) docs/parity/README.md 与 docs/parity/parity-matrix.md（§0 口径、§1 能力域状态、§2 里程碑出口、§3 偏差、§5 当前完成度）；docs/parity/cli.md §9 与 test-corpus.md §8。
3) 跨编辑器记忆：E:\software\WorkBuddy_project\2026-12-22-12-10-31\.workbuddy\memory\MEMORY.md 与 2026-12-22.md / 2026-12-23.md（包含未写入总文档的调试细节与工作树中断快照）。
4) docs/design/design-brief.md 与 docs/design/tokens.json（四主题、版式、组件、动效、GPUI 视图树）；docs/design/surpass.md（E01–E26、SUP-01…18、D-01…D-04）。
5) 按当前任务读专项文档：docs/parity/feature-audit.md、shortcuts.md、cli.md、test-corpus.md、components.csv，以及 Java 参考源码。

环境和操作要点：
- 仓库 C:\digital-rs（main，origin=https://github.com/zsf0201/digital-rs.git，推送需走代理 127.0.0.1:7897）；参考树 D:\digital-ref\Digital（master d4f2825）与 D:\digital-ref\Digital-v0.31\Digital 只读；v0.31 的 examples/ 与 lib/ 是唯一对拍 oracle。
- 所有 cargo 命令：设置 CARGO_TARGET_DIR=E:\digital-rs-target，PATH 含 C:\Users\zhang\.cargo\bin（见 PROJECT.md §8.2）；中文乱码/管道写法见 §8.5。
- 98 文件 CLI 对拍复跑：
  python scripts/check_cli_examples.py --examples "D:/digital-ref/Digital-v0.31/Digital/examples" --exe "E:/digital-rs-target/debug/digital-rs.exe" --baseline docs/parity/tools/test_baseline.json --lib "D:/digital-ref/Digital-v0.31/Digital/lib" --out docs/parity/tools/m1_cli_progress.json
- 不要“修正”原版怪癖（Div 除数为 0 按 1、测试 64 位掩码、CLI 位置参数覆盖、mirror 后再 rotation、Const 默认值 1、NFET/PFET 单向均 S→D 等，见 PROJECT.md §10.2）；新功能偏差须登记并让用户确认。
- 超越项三条边界：旧协议冻结（.dig/CLI/测试语义/旧快捷键）；内部重实现须以差分对拍证明等价；改变旧可观察结果须登记偏差并经用户确认（D-01…D-04 待确认，默认保持原版行为）。
- 设计先行、令牌唯一来源 tokens.json；禁止视图代码裸色值/魔法数。
- **Git 提交信息必须使用中文描述**（保留 `feat(...):` / `docs(...):` 等约定式前缀，摘要与正文用中文；用户 2026-12-23 要求）。

当前基线（2026-12-24 晚，代码提交 HEAD=98e89d5，已推送 main）：CLI test v0.31 examples **98/98**（退出码一致 98/98），master dig/test 180 个带测试文件**退出码 180/180 与 Java 基线一致**（176 通过 + 4 个预期失败，注意 dig/test 下脚本输出的 `passed 176/180` 不含预期失败，看 `exit-code parity`），36 个无测试文件退出码均为 1。`cargo test --workspace` **575** 通过 / 0 失败，fmt/clippy/check_docs/check_i18n/check_lang/gen_tokens --check 全过。CLI 子命令对拍：`svg` combinatorial 33/34、开关 30/30；`stats` 169/189 精确（19 未支持元件、0 差异）；`run` 6/6。对拍快照：`docs/parity/tools/m1_cli_progress.json`、`m1_dig_test_progress.json`、`m1_cli_commands_progress.json`（前两者需带 `--lib D:/digital-ref/Digital-v0.31/Digital/lib`）；复跑：`python scripts/check_cli_commands.py --exe E:/digital-rs-target/debug/digital-rs.exe --jar D:/digital-ref/Digital-v0.31/Digital/Digital.jar --examples D:/digital-ref/Digital-v0.31/Digital/examples --lib D:/digital-ref/Digital-v0.31/Digital/lib --out docs/parity/tools/m1_cli_commands_progress.json`。
**下一步（按优先级）**：① 把 `digital-ui::views`/`widgets.rs`（波形/测试/FSM/HDL/真值表/数据编辑器/属性对话框/插件管理器/帮助中心）接入 `app.rs` 外壳与菜单/对话框；② 接入 `remote.rs`（GUI-10）与 `update.rs`（GUI-09）；③ 合并 S9 的 `config.rs` 可靠性改动；④ 外设接入 `.dig` 构建流程（`peripherals::instantiate_peripheral` → `elements::instantiate`；`StepperMotor invertOutput` 默认 true）；⑤ S4 剩余 ANALYSE-01/05/07/08/09/11 及 04/10 部分；⑥ S1 剩余元件/SVG 图元长尾 + `check_cli_commands.py` 重跑；⑦ 真实 Windows IME/对话框/剪贴板/60fps 验收、SUP-01…18 实测回填、CI 在 GitHub 实跑。详见 §9.5。
**关键约束与陷阱**：Git 提交信息用中文（保留 `feat(m1):` 等前缀）；HGS `Host` 公共 API 冻结，宿主函数 id 用 `< 0x4000_0000`（`generic.rs` 已占宿主函数 id 0/1/2 = `addWire`/`addComponent`/`setCircuit`；HGS 内建 `loadHex`/`loadFile` 桥接占用 id 3/4；今后新增宿主函数请从 id 10 起分配避免混淆）；HGS `loadHex` 返回逗号分隔 hex 字符串供 `Data` 使用；`Model::clear_init_error_notification` 必须在 `run_test` 的 `model.init()` 后调用以对齐 Java 监听注册时机；ROM 文件路径走 `resolve_rom_file`（支持外部绝对路径回退到电路目录同名文件）。改开关元件/元件包时同步 `pins.rs`（几何/`is_switch_element`）与 `elements.rs`/`builder.rs`。

完成定义：跑验证（cargo fmt --all -- --check、cargo clippy --workspace --all-targets -- -D warnings、cargo test --workspace、python scripts/check_docs.py、python scripts/gen_tokens.py --check、v0.31 examples 98 文件 sweep、dig/test sweep 及退出码核对）→ 在 docs/PROJECT.md §9.1 追加进度行并回填提交 hash → 同步 parity-matrix/cli.md/test-corpus.md/进度 json → 更新 .workbuddy/memory 两份记忆 → 用中文提交并推送 → 用中文向用户汇报（完成内容、验证方式、待确认事项）。```

## 13. 文件地图与术语表

### 13.1 仓库文件地图

```text
C:\digital-rs
├─ README.md                 项目简介（中文）、构建/开发说明
├─ LICENSE (GPL-3.0) / NOTICE
├─ Cargo.toml / Cargo.lock / .cargo/config.toml
├─ crates/
│  ├─ scene/                 相机/裁剪/LOD/绘制列表（8 tests）
│  ├─ app/                   GPUI spike 二进制 digital-rs（main.rs, text_input.rs；`CLI` 参数在 GPUI 初始化前分流到 digital-cli）
│  ├─ digital-core/          值模型 bits/attrs + 事件驱动 model（总线/burn/振荡/复位/探针）+ testing_parser/testing_executor（18 tests）
│  ├─ digital-formats/       无损 XML DOM、`.dig` 视图（含 XStream reference 解析）、库扫描（6 tests + corpus_roundtrip）
│  ├─ digital-hgs/           HGS 脚本解释器（Generic 电路用；lexer/ast/parser/ops/eval，不依赖其他 crate）
│  ├─ digital-components/    DIN 引脚几何、子电路形状/扁平化、Generic 解析（generic.rs）、Key 元数据（keys.rs）、网表/总线构建、元件行为
│  └─ digital-cli/           Muxer/BasicCommand 参数引擎 + `CLI test`/`svg`/`stats`/`run`（含 Testcase generic 解析入口、SVG 导出与 AWT 字体度量表）
├─ docs/
│  ├─ PROJECT.md             ★ 本文档（交接/进度总账）
│  ├─ design/
│  │  ├─ design-brief.md     设计契约
│  │  ├─ surpass.md          ★ 原版缺陷研究（E01–E26）+ 超越清单 SUP-01…18 + 偏差候选 D-01…D-04
│  │  ├─ tokens.json         令牌单一来源（四主题 + 尺寸/字体/动效）
│  │  ├─ tokens.css          生成物（勿手改）
│  │  └─ mockups/            index.html + assets + shots/（24 PNG）
│  └─ parity/
│     ├─ README.md           索引 + 方法 + tools 清单
│     ├─ feature-audit.md    ★ 146 ID 功能审计（含 §15 偏差、§16 版本对账、§17 开放问题）
│     ├─ parity-matrix.md    ★ 对等矩阵与状态总账
│     ├─ shortcuts.md        快捷键与鼠标契约（§8 新增快捷键）
│     ├─ cli.md              CLI 契约 + 实跑样本 + 退出码
│     ├─ test-corpus.md      测试语料 + 向量语言规范 + 对拍方案
│     ├─ components.csv      241 行元件清单
│     └─ tools/              派生数据与可复跑 Python 脚本（见 parity/README）
├─ scripts/
│  ├─ dev.ps1 / fetch-fxc.ps1 / gen_tokens.py / render-mockups.ps1 / check_docs.py / check_cli_examples.py
├─ .github/workflows/ci.yml  CI 草稿（未验证）
├─ .opencode/skills/         Taste Skill 2.6（design-taste-frontend, taste-copywriting）
└─ .tools/                   本地 fxc.exe（gitignore）
```

### 13.2 术语表

| 术语 | 含义 |
|---|---|
| `.dig` | Digital 电路文件（XStream XML：`<circuit>` + `<visualElements>` + `<wires>` + `<attributes>` 等；版本 1） |
| Testcase / Testdata | `.dig` 中的测试向量元素（`Label`/`Testdata`/`Enabled`/可选泛型代码）；`dataString` 为测试向量文本 |
| 测试向量语言 | 表头 + 行 + 语句（`repeat`/`loop`/`while`/`let`/`declare`/`init`/`memory`/`program`/`resetRandom`）+ 表达式/函数（详见 `test-corpus.md`） |
| `X` / `Z` / `C` | 不关心（输入展开为 0/1 组合；输出恒通过）/ 高阻 / 时钟列（走完整时钟周期） |
| `_out` / `/pin` | 双向输入的回读输出列 / 按引脚号绑定表头名 |
| 隧道（Tunnel） | 同名隧道跨区域/跨页连接网络 |
| 通用电路（Generic） | 参数化子电路：`GenericCode`/`GenericInitCode` + `ResolveGenerics` 生成具体电路 |
| `lockedMode` | 电路只读属性；库电路必须为 true（`TestExamples` 断言） |
| `ErrorDetector` | 模型运行中的节点/引脚/网络错误收集器；`*Error.dig` 与 CLI 退出码依赖它 |
| 烧录（burn / CHECKBURN） | Fuse/Diode/FGFET 等可编程元件的检查与编程阶段（`P` 键） |
| 微步 / 数据表 / 数据图 | `doMicroStep` 逐门推进；`F6` 值表；`ScopeTrigger`/波形视图 |
| 真值表 / `.tru` / QM / 卡诺图 | 分析模块：`TruthTable`、Quine-McCluskey 最小化、`KarnaughMap` |
| `CircuitBuilder` | 由真值表/表达式生成电路（AND/OR/NOT、仅 NAND、仅 NOR、JK、LUT） |
| FSM / `.fsm` | 有限状态机文件与编辑器；Moore/Mealy/Medwedew；状态值、迁移条件、编号优化 |
| HGS | "Digital HDL Generator Script"（HDL 导出的脚本引擎） |
| HDL / testbench / External | 电路导出 VHDL/Verilog 与 testbench；`External`/`ExternalFile` 内嵌或外链 HDL 与 GHDL/iverilog 协同仿真 |
| GAL / ATF150x / JEDEC / CUPL | 可编程逻辑器件：GAL16v8/22v10 熔丝图 `.jed` 与 `.pld`；ATF1502/1504/1508 的 CUPL/CHN/TT2/PL 与 fitter |
| `-inc.dig` | 通用电路的包含片段（不作为独立元件出现在树中） |
| IEEE / DIN | 两套元件符号风格（IEC/DIN 德式与 IEEE）；可切换 |
| Probe / Data / ScopeTrigger | 探针输出、数据表信号、数据图/示波器触发元件 |
| WASM 插件 ABI | 取代 Java 元件 jar 的插件机制（WASI 子集 + `digital:element` + `plugin.toml`）——唯一有意偏差 |
| 四个里程碑 | M0 审计/设计；M1 核心+格式+编辑器+基础元件+四主题；M2 全元件/测试/FSM/分析；M3 HDL/PLD/插件/i18n；M4 对拍/性能/打包 |
| 超越清单（SUP） | `docs/design/surpass.md`：18 项针对原版实现缺陷的体验/性能/可靠性/可扩展性超越目标（SUP-01…18），不计入 146 个对等 ID，M4 附加验收并回填实测 |
| D-01…D-04 | 超越清单中 4 项会改变旧可观察结果（或新增不兼容原版语义）的候选，须用户确认（`surpass.md` §5） |
| E01–E26 | 原版 master `d4f2825` 源码缺陷证据编号（`surpass.md` §2.2） |




