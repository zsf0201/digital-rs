# Digital-RS 对等审计文档索引（Parity Docs）

本目录回答一个问题：**原版 Digital 到底有什么、`digital-rs` 怎样才算"一个功能不落"地把它重写出来。**
全部结论都从两份只读参考树核对而来（不在本仓库内）：

| 参考 | 路径 | 角色 |
|---|---|---|
| master 源码 | `D:\digital-ref\Digital`（commit `d4f2825`，2026-11-20） | 功能/行为/文件格式的最终依据 |
| v0.31 发行包 | `D:\digital-ref\Digital-v0.31\Digital`（`Digital.jar`、`examples/`、`lib/`、`docu/`） | 行为 oracle（CLI 实跑基线、示例语料、105 页英文手册） |

## 文档地图

| 文件 | 回答什么 | 规模 |
|---|---|---|
| [`feature-audit.md`](feature-audit.md) | 原版有哪些功能？每项的源码依据、验收要点、优先级、里程碑、crate；有意偏差登记；v0.31→master 对账；开放问题 Q1–Q10 | 146 个 ID，14 个域 |
| [`components.csv`](components.csv) | 元件全集：109 个 Java 内置（108 树内 + 1 遗留 `Diode`）+ 126 个库电路 + 6 个 `-inc` 片段；中英文名/帮助、目录、三套语料使用次数、备注 | 241 行 |
| [`shortcuts.md`](shortcuts.md) | 原版全部快捷键、鼠标状态机、Button 键绑定、各对话框内快捷键；新设计新增快捷键单列 | 205 行 |
| [`cli.md`](cli.md) | `CLI test/svg/stats/run` 的参数语法与怪癖、stdout 协议、v0.31 实跑样例、退出码 0/N/100/101/104/105/106/200/203 | 234 行 |
| [`test-corpus.md`](test-corpus.md) | 测试语料清单与基线（189/414、216/201、330/522）、`TestExamples` 语义、**测试向量语言完整规范**、执行/比较怪癖、错误消息表、对拍方案 L1–L5 | 441 行 |
| [`parity-matrix.md`](parity-matrix.md) | 能力域 × 对等目标 × 里程碑 × 状态；DEVIATION-01；验收证据链；进度总账（每完成一项更新状态） | 146 ID 总览 |
| [`tools/`](tools/) | 原始派生数据与可复跑脚本（见下） | JSON/TSV/CSV/Python |

配套设计文档在 [`../design/`](../design/)：`design-brief.md`、`tokens.json`、`tokens.css`、`mockups/shots/`（24 张 PNG）。
项目交接与进度日志在 [`../PROJECT.md`](../PROJECT.md)。

## 建议阅读顺序

- **新接手编辑**：`../PROJECT.md` → 本文件 → `parity-matrix.md` §0/§1/§5 → 按任务进入 `feature-audit.md` 对应域名与源码依据。
- **实现 M1 内核/编辑器**：`feature-audit.md` §1–§5、§12–§13 → `shortcuts.md` → `../design/design-brief.md` → `components.csv` 的 `builtin` 行。
- **实现测试/CLI**：`cli.md` → `test-corpus.md` → `tools/test_baseline*.json`。
- **验收/对拍**：`parity-matrix.md` §2/§4 → `test-corpus.md` §5 → `cli.md` §7。

## 口径速查

- **ID**：`域-序号`（FILE、EDIT、SIM、COMP、PERIPH、TEST、ANALYSE、FSM、HDL、EXT、CLI、GUI、I18N、PLAT）；共 146 个，**不改号**，只追加。
- **优先级**：P0 = M1 必须；P1 = 核心/主要功能；P2 = 进阶/长尾（最迟 M4）。
- **对等**：同一输入的**语义结果**一致（文件往返、仿真值、测试结论/失败行、CLI 退出码与文本协议）；不要求像素级外观一致。
- **唯一有意功能性偏差**：Java 元件 jar → **WASM 插件 ABI**（`parity-matrix.md` §3 DEVIATION-01；涉及 FILE-06、COMP-13、EXT-06）。
- **参考树只读**：所有脚本只读 `D:\digital-ref\…`，输出写回 `docs/parity/tools/` 或仓库外临时目录。

## `tools/` 清单

| 文件 | 用途 |
|---|---|
| `inventory.py` / `inventory.json` / `inventory_out.txt` / `DumpLib.java` | 元件清单/库树/`.dig` 用量/元件声明的原始提取（`components.csv` 的数据来源） |
| `gen_components_csv.py` | 由 `inventory.json`、`keys_full.tsv` 等生成 `docs/parity/components.csv`（241 行；可重复运行） |
| `keys_dump.py` / `keys.tsv` / `keys_out.txt` | `Keys` 属性键基础清单 |
| `keys_full.py` / `keys_full.tsv` | 138 个 `Keys` 属性键的完整元数据（XML 别名、默认值、仿真/重绘/重启标记） |
| `shortcut_scan.py` / `shortcut_scan.txt` | 源码快捷键/键绑定扫描底稿（`shortcuts.md` 依据） |
| `lang_dump.py` / `lang_flat.tsv` / `lang_menu.tsv` / `lang_missing.tsv` | 7 语言键表、菜单键、zh 缺失的 19 键 |
| `lib_v031.tsv` / `compare_v031.py` / `v031_diff.txt` | v0.31 库文件清单与 v0.31→master 差异对账（`feature-audit.md` §16） |
| `api_docs.txt` / `api_dump.py` / `api_dump.txt` / `pkg_tree.py` / `pkg_tree.txt` | Javadoc 索引、类/包结构清单 |
| `gui_scan.py` / `gui_classes.tsv` | GUI 类扫描（对话框/菜单清点） |
| `test_scan_corpus.py` | 静态扫描 `.dig` 内嵌 `Testcase`（标签、启用、向量文本、特性频次）；可对任意语料重跑 |
| `test_run_baseline.py` | 调 v0.31 `Digital.jar CLI test` 采集基线（并发、超时、解析 passed/failed/exit） |
| `test_baseline.json` / `test_baseline.csv` | v0.31 `examples` 基线（189 文件 / 98 带测试 / 414 用例，全通过） |
| `test_baseline_dig_test.json` / `test_baseline_dig_test.csv` | master `src/test/resources/dig/test` 基线（216 / 180 / 201；176 过 + 4 预期失败） |

复跑示例：

```powershell
python docs\parity\tools\gen_components_csv.py
python docs\parity\tools\test_scan_corpus.py D:\digital-ref\Digital\src\test\resources\dig\test
python docs\parity\tools\test_run_baseline.py --examples <语料根> --jar D:\digital-ref\Digital-v0.31\Digital\Digital.jar `
  --out-json <out.json> --out-csv <out.csv> --workers 4
```

## 方法与已知限制

- 功能清单以**源码为准**：先扫类/包/`Keys`/元件声明/快捷键/菜单/语言键，再逐域读实现写成可验收的条目；文档（v0.31 英文 105 页 PDF）用于交叉校验。
- 基线用 **v0.31 `Digital.jar`** 实跑：`feature-audit.md` §16 已证明 v0.31→master 无新增功能类、库电路逐字节一致，故对 master 目标有效；master 独有的 10 个示例待 M2 自测（见 `test-corpus.md` §6）。
- 控制台/文件编码：所有文档 UTF-8；从 PowerShell 读取中文请用 `-Encoding UTF8` 或 `chcp 65001`；Python 脚本输出中文时用显式 UTF-8。
- 审计中产生的临时源码摘录（`_ctx_*.txt` 等）已清理，关键结论已内联进上述文档；需要追溯时直接查参考树 + 对应源码依据列。
- 修改文档后运行 `python scripts/check_docs.py`（校验 Markdown 表格列数、相对链接目标与 ID 引用）；文档间存在交叉引用（`feature-audit.md` ↔ `cli.md` ↔ `test-corpus.md` ↔ `parity-matrix.md`），改动口径时需同步。
