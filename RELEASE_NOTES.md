# Digital-RS 0.1.0 发布说明

发布日期：2026-12-26

Digital-RS 是 Digital（Helmut Neemann，GPL-3.0）的 Rust + GPUI 原生重写版本，面向 Windows 10/11 x64。本版本完成 M1–M4 全部里程碑与 146 个对等 ID 中除暂缓项外的全部功能（144 / 146；PLAT-02 macOS、PLAT-03 Linux 按用户决定暂缓）。

## 交付物

| 文件 | 说明 |
|---|---|
| `Digital-RS-0.1.0-portable-win64.zip` | 便携版：解压即用，含 `digital-rs.exe`、`examples/`、`lib/`、`docu/`、`LICENSE`、`NOTICE`、`README.txt` |
| `Digital-RS-0.1.0-setup.exe` | 按用户安装包（无需管理员），可选关联 `.dig` / `.fsm` / `.tru` 文件 |

## 亮点

- **左侧元件库**：图标 + 中文名 + 英文短名（AND / NAND / OR / NOR / XOR / XNOR / NOT / BUF 等）。
- **编辑主链路**：导线直角/对角/拐弯/拆分/合并/端点拖动、元件树双击/拖放/`L` 重复、系统剪贴板、吸管、滚动条、IEEE/DIN 符号切换、自动连线、ItemPicker、粘贴为新窗口、隧道重命名联动、子电路打开、MINIMIZED 形状 + SVG 导入。
- **仿真交互**：断点 B/G/V/F7、实时时钟、F6 数据表、测量图、Stop / Data / ScopeTrigger 元件、P 烧录与 restoreAllFuses。
- **分析与 FSM**：真值表新建/重排、JK 方程、ATF150x 导出 + fitter 对话框 + ATMISP、状态编号优化对话框、oneBitPerState。
- **长尾**：WASM 示例插件与迁移指南、External/ExternalFile 协同仿真、工具链菜单注入、CLI 7 语言、GIF 导出、MIDI 真实后端（winmm）、字体缩放 100–200%、崩溃日志与进度对话框、文件关联、docu PDF 随包。

## 验证摘要

- `cargo test --workspace`：全部通过（0 失败）。
- `cargo clippy --workspace --all-targets -- -D warnings`、`cargo fmt --all -- --check`：通过。
- 文档与 i18n 门禁：`check_docs`、`check_i18n`、`check_lang`、`gen_tokens --check` 通过。
- CLI 对拍：examples 98/98、dig/test 退出码 180/180、svg 34/34、开关 30/30、stats 188/189、csv 2/2、run 6/6。
- 性能（release）：`nfr_bench` 全部达标（FullAdder test ≤150 ms、Conway stats ≤500 ms）；`sup_bench` 2000 元件 undo/redo p95 ≤16 ms。
- 便携版解压复测：`CLI test` FullAdder 通过、`CLI stats` Conway 退出码 0、GUI 冒烟通过。

## 已知限制

- 仅支持 Windows；macOS / Linux 暂缓。
- Java 元件 jar 不再加载，由 WASM 插件 ABI 取代。
- 部分功能标记为「已实现（待验收）」，欢迎试用后反馈问题。

## 许可证

GPL-3.0-or-later。基于 Helmut Neemann 的 Digital 项目；详见 `LICENSE` 与 `NOTICE`。
