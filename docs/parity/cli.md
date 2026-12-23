# 命令行接口（CLI）

> 依据：master `cli/Main.java`、`cli/cli/{Muxer,BasicCommand,Argument,ArgumentKey,CLIException}.java`、`cli/{CommandLineTester,SVGExport,StatsExport,Runner,CSVWriter}.java`；并用 v0.31 `Digital.jar` 实跑采样（2026-12-21，JDK 27，`-Dstdout.encoding=UTF-8`）。
> 目标：`digital-rs CLI <子命令> …` 与 `java -cp Digital.jar CLI <子命令> …` **参数、输出文本协议、退出码逐项兼容**；消息文案随语言（中文优先），英文文案与 `lang_en.xml` 一致。

## 0. 入口与调用

| 原版 | digital-rs |
|---|---|
| `java -cp Digital.jar CLI <args…>`（顶层类 `CLI` → `de.neemann.digital.cli.Main`） | `digital-rs CLI <args…>` |
| `java -cp Digital.jar <文件.dig>` 或双击打开 GUI | `digital-rs [文件.dig / .fsm / .tru]`（无 `CLI` 子命令即 GUI） |

- CLI 为**纯无界面进程**（不初始化窗口/GPU），服务器、CI、无显示环境可运行（CLI-06）。
- 语言：原版 CLI 文案随 `Lang` 的偏好语言（优先用户设置中的 `LANGUAGE`，否则 JVM 默认 locale）。digital-rs 的优先级：命令行 `--lang <code>` > 环境变量 `DIGITAL_LANG` > 配置中的语言 > 操作系统 locale；支持 `en/de/es/fr/it/pt/zh`，缺键回退英文。
- `digital-rs --help` / `--version` 为**新增**便捷入口（原版无）；原版的所有输入模式保持不变（例如 `digital-rs CLI -h` 仍按原版报未知子命令、退出码 `101`）。

## 1. 参数语法（`Muxer` / `BasicCommand` / `Argument` / `ArgumentKey`）

1. `argv[0]` 为子命令名；没有参数 → 退出码 `100`（`cli_notEnoughArgumentsGiven`，"缺少参数/There are not enough arguments."），打印错误消息 + 空行 + 根帮助。
2. 子命令名不在 `{test, svg, stats, run}` → 退出码 `101`（`cli_command_N_hasNoSubCommand_N`："The command {0} has no sub-command {1}."），打印帮助。
3. 子命令内参数逐个扫描：
   - 以 `-` 开头 → 去掉前导 `-` 后按**参数名**匹配（区分大小写：`-LaTeX`、`-allowMissingInputs`）。
     - `Boolean` 参数是**开关**，出现即取反（`toggle()`），**不消费**后续值；因此多次出现可反复翻转。
     - 非布尔参数消费下一个 argv 作为值；值可以是任何字符串（即使以 `-` 开头也会被当作值）。缺少值 → 退出码 `100`。
     - 未匹配任何参数名 → 退出码 `104`（`cli_noArgument_N_available`）。
   - 不以 `-` 开头 → 位置参数：按声明顺序依次填入下一个**非可选**参数（跳过可选参数）；非可选参数已填满后再出现位置参数 → 退出码 `105`（`cli_toMuchArguments`）；位置参数可以覆盖此前用 `-name` 设置的值，且不改变"下一个非可选槽位"的游标（原版怪癖，示例：`test -circ a.dig -verbose maybe` 会把 `-circ` 覆盖为 `maybe` 而 `-verbose` 仍为 true）。
   - 扫描结束后若任何非可选参数未被设置 → 退出码 `105`（`cli_nonOptionalArgumentMissing_N`）。
4. 值类型（由默认值类型决定）：`String` 原样；`Boolean` 接受 `yes/1/true`、`no/0/false`（大小写不敏感），否则 `106`（`cli_notABool_N`）——注意布尔**开关**不走该解析，故现有 4 个子命令中 `106` 实际不可达；`Integer` 解析失败 → `CLIException(msg, cause)` 包装后退出码 `200`；其它类型 → `203`（`cli_invalidType_N`）。
5. 顶层捕获 `CLIException`：向 **stdout** 打印 `getMessage()`，再递归打印 cause（cause 若是 `CLIException` 继续递归，否则打印 `cause.getMessage()`）；若 `showHelp()` 为真（默认），再打印一个空行与根帮助；最后 `exit(exitCode)`。**所有 CLI 消息（含错误）走 stdout，stderr 不承载协议内容**（JVM 自身警告除外）。
6. 帮助排版（`Muxer.printDescription` / `BasicCommand.printDescription`）：
   - 根：`java -cp Digital.jar CLI`（digital-rs 改为 `digital-rs CLI`）后逐子命令缩进 2 空格。
   - 子命令首行：`<name> <参数占位…>:`，参数占位格式：非布尔 `-name [String]`、布尔 `-flag`，可选参数外加 `[…]`；随后是 `cli_help_<cmd>` 描述（自动折行，列宽约 70）与 `cli_options`（"选项/Options:"）。
   - 每个参数一行 `-name [String(def: <默认值>)]`（布尔 `-flag(def: false)`），下一行缩进写 `cli_help_<cmd>_<argname>`（`ArgumentKey` 用 `Key.getDescription()`）。
   - **注意**：`(def: …)` 显示的是当前值——若参数此前被 `-name` 赋值，报错帮助里也会显示被改过的默认值（原版行为，实跑已确认）。

## 2. 子命令 `test`

```
digital-rs CLI test -circ <file.dig> [-tests <file.dig>] [-allowMissingInputs] [-verbose]
```

| 参数 | 类型 | 必选 | 说明 |
|---|---|---|---|
| `-circ` | String | 是（位置参数 0） | 待测电路 `.dig`；加载 `ElementLibrary` 时根目录为 `.dig` 所在目录（相对 ROM 文件、子电路按此解析） |
| `-tests` | String | 否 | 第二个 `.dig`，**只用其中的 Testcase 元素**作为测试向量（电路仍为 `-circ`） |
| `-allowMissingInputs` | 开关，默认 false | 否 | 允许电路缺少测试向量中定义的输入（适用于有多个可能解的电路） |
| `-verbose` | 开关，默认 false | 否 | 测试失败时附带输出值表（`TestResult.getValueTable()`） |

**执行流程**（`CommandLineTester.execute`）：

1. 加载电路（IEEE 符号，`CircuitLoader(file)`）。
2. 取测试用例：`-tests` 指定文件中的 `Testcase` 列表，否则 `-circ` 自身的 `Testcase` 列表（按电路内顺序）。
3. 列表为空 → 打印 `no test cases given`（未翻译的字面量），`errorCount++`。
4. 对每个 Testcase：
   - 标签为空 → `label = "unnamed"`。
   - 新建 `ErrorDetector`，`TestExecutor(t, circuit, library).setAllowMissingInputs(...).addObserver(errorDetector).execute()`。
   - 全部通过 → 打印 `<label>: passed`，`testsPassed++`。
   - 有失败 → 打印 `<label>: failed (<failedPercent>%)`，其中百分比为整数百分数（例：`33%`）；若 `tr.isErrorOccurred()`（执行中模型报错，如烧录检查失败）→ 打印 `<label>: failed due to an error`。`-verbose` 时随后打印值表（见示例）。`errorCount++`。
   - `errorDetector.check()`：若模型过程中记录了节点/引脚错误（如上拉+下拉同网、多输出短路）→ 抛出异常进入 catch → 打印 `<label>: <异常消息>`，`errorCount++`。
   - 捕获任何 `Exception` → 打印 `<label>: <e.getMessage()>`，`errorCount++`。
5. `errorCount > 0` → 抛出 `CLIException(cli_thereAreTestFailures, errorCount).hideHelp()`。
6. 退出码 = `errorCount`（每个失败/出错的测试用例计 1，含"无测试用例"）；全通过为 `0`。
7. `IOException`（文件不存在、读取失败等）→ `CLIException(cli_errorExecutingTests, e)`（退出码 `200`，显示帮助）。

**输出示例（已用 v0.31 实跑；英文文案取自 `lang_en.xml`）**：

```text
$ digital-rs CLI test -circ sequential/async/muller-c.dig
unnamed: passed
# exit 0
```

```text
$ digital-rs CLI test -circ fet/burn_Error.dig -verbose
Failing: failed (33%)
G Y
1 E: 0 / F: 1
0 1
Z 1

Tests have failed.
# exit 1（hideHelp：不再输出帮助）
```

```text
$ digital-rs CLI test -circ switch/burn2Error.dig -verbose
Failing: failed due to an error
A Y
1 1

Failing: Cannot connect pull-up and pull-down resistor to the same net.
Tests have failed.
# exit 2（第一个用例模型报错 + 第二个用例 ErrorDetector 报错）
```

```text
$ digital-rs CLI test -circ transp/crossTestError.dig
unnamed: Pin 'A' is duplicate in component '…\transp\crossE.dig'
Tests have failed.
# exit 1（模型构建期的 PinException 消息按 "<label>: <message>" 打印）
```

```text
$ digital-rs CLI test -circ maybe.dig
An error has occurred during the execution of the tests.
maybe.dig (The system cannot find the file specified)

<根帮助…>
# exit 200
```

**值表格式**（`out.println(tr.getValueTable())` → `data/ValueTable.toString()`，`-verbose` 且失败时）：首行是信号名列（`StringList` 空格分隔）；随后**每个测试行**一行，各列值为 `Value.toString()`：普通值输出数字/`X`/`Z`，**不匹配的输出列**输出 `E: <期望> / F: <实际>`（`MatchedValue.toString` 先传 `expected`、再传实际值；v0.31 jar 实跑验证：`Y` 期望 0、实际 1 时为 `E: 0 / F: 1`；2026-12-22 已更正此前“实际/期望”的误读）。`TestResult` 只把不匹配行的失败输出替换为该形式，其余值照样打印。实现时与 `ValueTable.toString()` 逐字符对拍（见 `test-corpus.md`）。

**测试向量语言**（`msg_testVectorHelp` 及 `testing/parser/*`）：详见 [`test-corpus.md`](test-corpus.md)。

## 3. 子命令 `svg`

```
digital-rs CLI svg -dig <file.dig> [-svg <out.svg>] [-ieee]
                   [-LaTeX] [-pinsInMathMode] [-hideTest] [-noShapeFilling]
                   [-smallIO] [-noPinMarker] [-thinnerLines] [-highContrast] [-monochrome]
```

| 参数 | 类型 | 默认 | 说明（英文帮助来自 `lang_en.xml`） |
|---|---|---|---|
| `-dig` | String | —（必选） | 电路文件名 |
| `-svg` | String | `<dig>.svg` | 输出 SVG 文件名（省略时直接拼在输入文件名后，如 `FullAdder.dig.svg`） |
| `-ieee` | 开关 | false | 使用 IEEE 符号（否则用德式/DIN 符号） |
| `-LaTeX` | 开关 | false | 文本以 LaTeX 记法插入（Key `SVG_LaTeX`：Text in LaTeX notation；后续处理需 Inkscape） |
| `-pinsInMathMode` | 开关 | false | 引脚标签即使不含下标也使用数学模式（`SVG_pinsInMathMode`） |
| `-hideTest` | 开关 | false | 不导出测试用例元件（`SVG_hideTest`） |
| `-noShapeFilling` | 开关 | false | 多边形不填充（`SVG_noShapeFilling`） |
| `-smallIO` | 开关 | false | 输入/输出画成小圆圈（`SVG_smallIO`） |
| `-noPinMarker` | 开关 | false | 省略符号上的蓝/红引脚标注（`SVG_noPinMarker`） |
| `-thinnerLines` | 开关 | false | 线条略细（`SVG_thinnerLines`） |
| `-highContrast` | 开关 | false | 高对比度：导线与引脚文字显示为黑色（`SVG_highContrast`） |
| `-monochrome` | 开关 | false | 单色：只用灰色（`SVG_monochrome`） |

- 后 9 个选项由 `SVGSettings.createKeyList()` 的 `SVG_*` 键自动生成（`ArgumentKey(k, attr, 4)` 去掉前缀 `SVG_`）；**GUI 的"SVG 导出设置"对话框编辑同一组键**（持久化于 `.svgStyle.cfg`，新版改存于应用配置），所以 CLI 与 GUI 导出同一实现。
- 执行：`CircuitLoader(dig, ieee).getCircuit()` → `Export(circuit, o -> new GraphicSVG(o, attr)).export(file)`；异常统一 `CLIException(cli_errorCreatingSVG, e)`（退出码 `200`）。
- 输出（实跑 `combinatorial/FullAdder.dig -ieee`，7484 字节）：

```xml
<?xml version="1.0" encoding="UTF-8" standalone="no"?>
<!-- Created with Digital by H.Neemann -->
<!-- created: Mon Dec 21 19:36:50 CST 2026 -->

<svg
   xmlns:svg="http://www.w3.org/2000/svg"
   xmlns="http://www.w3.org/2000/svg"
   width="90.15mm"
   height="49.8mm"
   viewBox="429 200 601 332">
<g stroke-linecap="square">
<path d="M 600,280 L 580,280 L 560,320 L 560,360" stroke="#0000ff" stroke-width="4.0" fill="none"/>
…
```

  - 根元素宽高单位 mm（由 viewBox 像素尺寸换算），`viewBox` 为图元包围盒（原点即电路坐标）。
  - 成功时 **stdout 为空**，退出码 `0`。
  - 空电路（无任何可绘制图元，`GraphicMinMax.isValid()==false`）→ `Export` 抛 `IOException(err_circuitContainsNoComponents)`，被 `SVGExport` 包装为 `CLIException(cli_errorCreatingSVG, e)`：先打印 `cli_errorCreatingSVG`，再打印 cause 消息（"The circuit contains no components"），退出 `200`，打印帮助。写文件失败时 cause 为 `err_errorWritingFile_N`。
  - **数字-rs 偏差说明**：新设计下 SVG 颜色随导出样式/主题 token 变化，`-highContrast`/`-monochrome` 保留；不要求与原版 SVG 逐字节一致，但**图元位置/尺寸/文本/引脚、viewBox、选项语义**必须一致（用于文档与学术发表的 LaTeX 模式尤其要对拍）。

## 4. 子命令 `stats`

```
digital-rs CLI stats -dig <file.dig> [-csv <out.csv>]
```

| 参数 | 类型 | 默认 | 说明 |
|---|---|---|---|
| `-dig` | String | —（必选） | 电路文件名 |
| `-csv` | String | 省略时写 stdout | CSV 输出文件名 |

- 执行：`CircuitLoader(dig).createModel()` 构建完整模型（因此包含子电路展开后的全部节点）→ `new Statistics(model)` → `CSVWriter(stats.getTableModel())`。
- 表头 5 列（`Statistics.MyTableModel`，本地化）：`Component / Inputs / Bits / Addr. Bits / Number`（中文：`组件 / 输入 / 位 / 地址位 / 数量`）。按元件类型+参数分组计数并排序（与 `Statistics.Index.compareTo` 一致）；`Addr. Bits` 仅存储类元件（ROM/RAM 等）有值，其它为空。
- 实跑 `combinatorial/FullAdder.dig`：

```csv
Component,Inputs,Bits,Addr. Bits,Number
And,2,1,,2
Or,2,1,,1
XOr,2,1,,2
```

- 成功时：写文件则 stdout 为空；写 stdout 则同 CSV 文本。退出码 `0`。异常 → `CLIException(cli_errorCreatingStats, e)`（`200`）。
- CSV 细节（`CSVWriter`）：行尾用平台换行（Windows CRLF，Java `BufferedWriter.newLine()`；digital-rs 统一输出 `\n` 并在对拍时归一化换行）；单元格含 `,`、`;`、`\t`、`\n` 时加双引号；`null` 输出为空；**不做双引号转义**（值来自元件名，不含引号）。注意：`-csv` 指定文件时原版以平台默认字符集写文件（Windows 下为系统编码），digital-rs 统一 UTF-8（无 BOM），并在 `cli.md` 对拍时按 UTF-8 比较。

## 5. 子命令 `run`

```
digital-rs CLI run -dig <file.dig>
```

| 参数 | 类型 | 说明 |
|---|---|---|
| `-dig` | String | 电路文件名（必选；位置参数 0） |

- v0.31 新增的无界面运行：`CircuitLoader(dig, ieee=false)` → `ModelCreator(circuit, library).createModel(true)`（`true` 启用实时时钟支持）→ 遍历 `model.getClocks()`：
  - 无时钟 → `CLIException(cli_run_noClock)`（"No running clock found in circuit!"，退出码 `200`）；
  - 对每个 `frequency > 0` 的时钟创建 `RealTimeClock(model, c, timerExecutor, null)`（`ScheduledThreadPoolExecutor(1)`）；若其中 `threadRunner` 型时钟（高频时钟线程驱动）多于 1 个 → `CLIException(err_moreThanOneFastClock)`（退出码 `200`）；
  - 没有任何 `frequency > 0` 的时钟 → 同样 `CLIException(cli_run_noClock)`。
- 若电路属性 `PRELOAD_PROGRAM` 为真：`FileLocator(PROGRAM_TO_PRELOAD).setBaseFile(dig文件).locate()` 找到 hex/bin 文件，`ProgramMemoryLoader(romHex, BIG_ENDIAN_SETTING).preInit(model)` 预加载程序存储器。
- 监听 `ModelEventType.POSTCLOSED` 以 `timerExecutor.shutdownNow()`；随后 `model.init()` 启动实时运行。
- 进程一直运行到被外部终止（Ctrl+C / 关闭）；运行期间没有标准输出协议。异常（含加载/模型错误）→ `CLIException(cli_errorRunningCircuit, e)`（`200`）。
- 现实用途：在服务器/CI 上无界面运行带实时时钟的电路（如接 `Telnet`/`Terminal` 等外设作后台逻辑）。

## 6. 退出码汇总

| 退出码 | 触发点 | 消息键（en） | 是否打印帮助 |
|---:|---|---|---|
| `0` | 成功（`test` 全通过 / `svg`、`stats` 成功） | — | — |
| `1..N` | `test` 有失败/出错用例：退出码 = `errorCount`（每个失败用例 1，含"no test cases given"） | `cli_thereAreTestFailures`（Tests have failed.） | 否（`hideHelp()`） |
| `100` | 顶层无参数；`-name` 后缺值 | `cli_notEnoughArgumentsGiven` | 是 |
| `101` | 未知子命令（含 `-h`） | `cli_command_N_hasNoSubCommand_N` | 是 |
| `104` | 子命令内未知选项名 | `cli_noArgument_N_available` | 是 |
| `105` | 非可选参数缺失；位置参数过多 | `cli_nonOptionalArgumentMissing_N` / `cli_toMuchArguments` | 是 |
| `106` | 布尔值不在 `{yes,no,1,0,true,false}`（仅 `Argument.fromString`；当前子命令开关参数不触发） | `cli_notABool_N` | 是 |
| `200` | 运行时异常（IO、模型、CLI 包装异常，`CLIException(msg, cause)`） | 见下 | 是 |
| `203` | 参数默认值类型不受支持 | `cli_invalidType_N` | 是 |

`200` 类消息键：`cli_errorExecutingTests`（An error has occurred during the execution of the tests.）、`cli_errorCreatingSVG`（Error while creating the SVG file!）、`cli_errorCreatingStats`（Error while creating the stats file!）、`cli_errorRunningCircuit`（Error running the circuit!）、`cli_run_noClock`（No running clock found in circuit!）、`err_moreThanOneFastClock`；以及数字解析失败（`Argument.fromString` 的 `NumberFormatException` 直接作为 cause，不打印 `cli_notANumber_N` 文本，只打印异常消息）。

> 注意：`main` 里 `catch (CLIException e)` 之外没有兜底 `catch`；其它 `RuntimeException` 会以 JVM 未捕获异常形式打印栈并以非零（通常 1）退出。digital-rs 应对未预期错误返回 `200` 并把详情写 stderr/日志（改进项，对拍时不会出现在合法输入上）。

## 7. 对拍与测试计划

1. **黄金快照**：在 `crates/cli/tests/` 为 4 个子命令 + 上表全部退出码建立 CLI 集成测试（`assert_cmd` 风格），对 stdout/退出码/输出文件做稳定化（路径分隔符、换行、本地化表头）后比较。
2. **与 v0.31 逐例对拍**：`scripts/` 增加 `compare_cli.py`，按 `(argv, exit, stdout)` 三元组比对 Digital jar 与 `digital-rs CLI`；`test` 子命令使用 master `src/test/resources/dig/test` 的 4 个 `*Error` 用例作为失败路径夹具（见 `test-corpus.md`）。
3. **`test` 覆盖率**：`test_baseline.json` 的 98 个带测试文件 / 414 个用例 + `test_baseline_dig_test.json` 的 180 个带测试文件 / 201 个用例全部用 `digital-rs CLI test` 重跑，结论与失败行号一致。
4. **`svg`**：对 189 个示例导出 SVG，校验 XML 良构、`viewBox` 与图元数量/包围盒；对 4 个开关组合做与 jar 输出的结构差异摘要。
5. **`stats`**：对 189 个示例比对 CSV 行集合（列顺序、计数）。
6. **`run`**：用临时电路（单时钟 + 计数器 + Testcase/Probe）验证启动、预加载、`noClock`/多快速时钟错误；进程生命周期用超时终止。
7. **本地化**：`zh`、`en` 两套帮助文本快照；确认 `--lang`/`DIGITAL_LANG` 生效且不影响退出码。

## 8. 实现进度（2026-12-22）

- `digital-rs CLI test -circ <file> [-tests <file>] [-allowMissingInputs] [-verbose]` 已实现（`crates/digital-cli`）；参数引擎复刻 `Muxer/BasicCommand` 的开关 toggle、位置参数覆盖、帮助 `(def: <current value>)`、退出码 100/101/104/105/200/N。
- 验证：v0.31 `examples` 98 个带测试文件中 **38 个 `passed`（exit 0）**（切片 2 增加 `.dig` 子电路扁平化），其余 60 个为未实现元件/Generic/未随包 lib（详见 `docs/parity/tools/m1_cli_progress.json` 与 `scripts/check_cli_examples.py`，可加 `--lib <bundle-lib>` 指定参考 `lib/`）；`HalfAdder` 错误期望对拍与 jar 输出逐行一致（含 `E: 0 / F: 1` 与退出码 1）。
- 元素库根：当前电路父目录为主库，另合并环境变量 `DIGITAL_RS_LIB`（路径列表）与可执行文件旁 `lib/`（对应原版 jar 旁内置 `lib/`）。
- `svg`/`stats`/`run` 已实现（2026-12-23，`a1da6f5`），详见 §13。
- 语言：CLI 文案当前固定英文（按 `lang_en.xml`），`--lang`/`DIGITAL_LANG` 与 7 语言表待接。

## 9. 切片 3 进度（2026-12-22）

- `CLI test` 在 v0.31 `examples` 上 **86/98**（设置 `DIGITAL_RS_LIB` 指向参考 `lib` 目录或 exe 旁放 `lib/`；不带 lib 时 82/98，差的 4 个是 `74xx/74xx_xor/CrazySmallCPU/decimalCounter/hexCounter`）。
- 剩余 12 个未过文件：Generic 电路 9 个（含 `processor/ProcessorHDLTest`）+ `HDLExample`/`ProcessorTest`（缺 `Mul` 及后续处理器元件）+ `CrazySmallCPU`（`a9af06a` 起已补 `RAMSinglePortSel`/`Terminal`，推进到模型运行后 `unnamed: failed (1%)`，仅 4 行输出不符，oracle PC 为 `1→2→3→…` 而 Rust PC 振荡，定位中）。前 11 个为未实现元件/特性；`CrazySmallCPU` 是首个结果不一致项。
- `romContent` 修复（2026-12-23）：`CLI test` 在 v0.31 `examples` 上 **87/98**（带参考 lib；无 lib 83/98）；`74xx/CrazySmallCPU.dig` 输出 `unnamed: passed`（exit 0），与 oracle 一致。剩余 11 个未过文件：Generic 电路 9 个（含 `processor/ProcessorHDLTest`）+ `HDLExample`/`ProcessorTest`（缺 `Mul` 等处理器元件），均为未实现能力。

## 10. 切片 4a 进度（2026-12-23）

- 实现 `Mul`/`Neg`/`Reset`/`RAMSinglePort`/`GraphicCard`、`valueIsProbe` 探针与测试向量 `init`/`memory`/`program` 执行（`49a4e12`）：`CLI test` 在 v0.31 `examples` 上 **88/98**（带参考 lib）；`processor/HDLExample.dig` 由失败转通过。
- 剩余 10 个未过文件全部为 Generic 电路解析未实现（`processor/ProcessorTest.dig`、`processor/ProcessorHDLTest.dig` 与 8 个 `generic/*` 带测试文件）。

## 11. 切片 4b 进度（2026-12-23）：Generic + HGS，98/98 全过

- 新增 `crates/digital-hgs`（58 测试）与 `crates/digital-components/src/generic.rs`（ResolveGenerics 移植；`e0743d7`）：`processor/ProcessorTest.dig`、`processor/ProcessorHDLTest.dig` 与 9 个 `generic/*` 全部通过。
- `CLI test` 在 v0.31 `examples` 上 **98/98 全部 `passed`**（带参考 `lib` `DIGITAL_RS_LIB=D://digital-ref//Digital-v0.31//Digital//lib`；不带 `--lib` 94/98，差 4 个依赖参考 lib 的 74xx/EPROM 示例）；逐用例标签与 `test_baseline.json` 一致（快照 `docs/parity/tools/m1_cli_progress.json`）。
- 下一步：第二套基线 master `dig/test`（216 文件 / 201 用例 + 4 个 `*Error` 预期失败）与 `svg`/`stats`/`run` 子命令。

## 12. 切片 5 进度（2026-12-23，`6fe1b2d`）：第二套基线 `dig/test` 对齐

- master `src/test/resources/dig/test`（216 文件）：180 个带测试文件的**退出码与 `test_baseline_dig_test.json` 100% 一致**（176 个通过 exit 0；4 个预期失败文件 exit 1/2/2/1 与 Java 完全相同）；36 个无测试文件全部输出 `no test cases given`、exit 1。
- 为此补齐了 14 个缺失元件、`switchActsAsInput`、`In` high-Z 双向 `_out`、HGS `loadHex`/`loadFile`、ROM `FileLocator` 同名回退，以及 `Model::clear_init_error_notification`（复刻 Java `TestExecutor` 在 `init()` 后才挂 `ERROR_OCCURRED` 监听的时序，见 §5 退出码规则与 `TestResult.isErrorOccurred`）。
- v0.31 `examples` 回归 **98/98**。快照：`docs/parity/tools/m1_dig_test_progress.json`（看 `exit_code_matches`，不要只看 `passed`）。
- 下一步：CLI `svg`/`stats`/`run` 子命令真实实现与对拍。

## 13. CLI 子命令 `svg`/`stats`/`run` 实现与对拍（2026-12-23，`a1da6f5`）

- 代码：`crates/digital-cli/src/svg.rs`（SVG 导出管线：文本解析与 SVG/LaTeX 格式化、AWT 字体度量表 `svg_metrics.rs`、minmax、线合并、DIN/IEEE 门、IO/Const/Ground/VDD/Pull/Testcase/Text/Probe/Splitter/BusSplitter/Switch/Decoder/Mux/子电路 Generic 与 CUSTOM 形状）、`lib.rs` 的 `run_svg_command`/`run_stats_command`/`run_run_command`；`digital-core::StatsEntry`、`digital-components` 的 `element_stats`/`pull`/开关网统计与 `preload_program_memory`。
- 对拍脚本：`scripts/check_cli_commands.py`（Java v0.31 vs Rust；快照 `docs/parity/tools/m1_cli_commands_progress.json`）。SVG 比较归一化：去掉 `<!-- created:` 行，并把 `<g stroke-linecap="square">` 后至首个 `<g>` 的合并线路径排序（Java `HashMap<Style,…>` identity 顺序不稳定）；其余行逐行比较。
- `svg`：
  - v0.31 `combinatorial/*.dig` 34 个默认模式 **33/34** 精确一致；唯一差异 `MultiplyTest.dig` 因未实现 `Seven-Seg-Hex` 图元（`viewBox` 与图元不同）。
  - 11 个开关（`-ieee`、`-LaTeX`、`-pinsInMathMode`、`-hideTest`、`-noShapeFilling`、`-smallIO`、`-noPinMarker`、`-thinnerLines`、`-highContrast`、`-monochrome`）× 3 个电路（`FullAdder`/`Adder8bit`/`CompRC`）**30/30** 一致（`-LaTeX` 与 `-pinsInMathMode` 已按 v0.31 `LaTeXFormatter`/`TextFormatLaTeX` 实现）。
  - 默认输出文件名 `<dig>.svg` 一致；写文件失败 exit 200 且错误文案归一化一致（Java 失败时会删除目标目录，脚本为两侧分别建目录）。
  - 全语料 `*/*.dig` 探测 123 个中 52 个精确一致；其余主要为未实现图元：`Seven-Seg`/`Seven-Seg-Hex`、`LightBulb`、74xx 的 `DIL`/`LAYOUT` 芯片形状、`Counter`/`CounterPreset` 等（列为 M2/M3 形状补齐项，非 CLI 参数/退出码问题）。
- `stats`：
  - v0.31 `examples` 189 个 `.dig`：**169 精确一致**、19 个因未实现元件 Rust 返回 200（Java 成功）、1 个两边均非 0 且退出码一致、**0 个输出差异**；表头按中/英文归一化，行排序与计数逐行一致。
  - `-csv` 在 `FullAdder`/`CompRC` 上文件内容 **2/2** 一致（换行/表头归一化）。
  - 语义要点：`pullUp`/`pullDown` 仅当网存在真实 Java Node 驱动时计数；开关网仅含 NFET/PFET/FGNFET/FGPFET/TransGate/Relay/RelayDT 等节点时计数；`element_stats` 映射到 Java 节点类名与 Countable 元数据。
- `run`：
  - 夹具 6/6 一致：无时钟、时钟未 `runRealTime`、两个高频时钟（freq > 500 kHz）→ exit 200 且错误首两行（中/英归一化）一致；缺失文件 → exit 200；单高频时钟与实时时钟进程均持续运行且 stdout 为空。
  - `preloadProgram` 通过 `preload_program_memory` 在 `init()` 前解析电路根属性 `preloadProgramFile`/`bigEndianSetting` 写入 `isProgramMemory` 标记的 ROM；尚未建立独立对拍夹具（0 个程序存储器报 `No program memory found! The program memory needs to be flagged as such.`，多个暂报错）。
- 复跑命令：
  ```text
  python scripts/check_cli_commands.py --exe E:/digital-rs-target/debug/digital-rs.exe --jar D:/digital-ref/Digital-v0.31/Digital/Digital.jar --examples D:/digital-ref/Digital-v0.31/Digital/examples --lib D:/digital-ref/Digital-v0.31/Digital/lib --out docs/parity/tools/m1_cli_commands_progress.json
  ```
