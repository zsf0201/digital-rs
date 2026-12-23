# 测试语料与测试向量语言（Test Corpus & Test Vectors）

> 依据：master `d4f2825` 的 `testing/parser/*`、`testing/*`、`draw/elements/Circuit.java`、`core/Bits.java`、`data/Value.java`、`integration/TestExamples.java`、`src/main/resources/lang/lang_en.xml`；基线由 v0.31 `Digital.jar` 实跑采集（2026-12-20，JDK 27，见 `tools/test_baseline*.json`）。
> 相关文档：[`cli.md`](cli.md)（`test` 子命令输出与退出码）、[`feature-audit.md`](feature-audit.md) §6（TEST-01…08）、[`components.csv`](components.csv)。
> 目标：`digital-rs` 的测试向量解析器、执行器、CLI `test`、GUI 测试视图在**通过/失败结论、失败行号、期望/实际值、退出码**上与原版逐例一致。

## 1. 语料资产总览

| 语料 | 路径 | `.dig` | 启用 Testcase 的文件 | 启用 Testcase 数 | 用途 |
|---|---|---:|---:|---:|---|
| v0.31 发行示例 | `D:\digital-ref\Digital-v0.31\Digital\examples` | 189 | 98 | 414 | 行为基线（已全量实跑，414/414 通过） |
| master 随附示例（非 lib） | `src/main/dig`（不含 `lib/`） | 198 | 102 | 419（总 420，1 个禁用） | `TestExamples.testDistExamples` 断言语义；M2 测试目标 |
| master 库电路 | `src/main/dig/lib` | 132 | 53 | 103 | 库电路测试；`lockedMode` 必须为 true |
| master 测试资源 | `src/test/resources/dig/test` | 216 | 180 | 201 | 边界/负向/特性用例；含 14 个 `*Error.dig` 夹具 |
| 其他测试资源 | `src/test/resources/dig`（除 `test/`）等 | 171+ | — | — | 供其它 JUnit 测试（GAL、工具链、VHDL 等），不计入本文统计 |

- 库电路 132 个与 v0.31 **逐字节一致**；master 非 lib 示例比 v0.31 多 10 个（`graphicRam/mandelbrot/*` 5 个、`test/*` 5 个）、少 1 个（`hdl/BASYS3_IOs.dig`）。
- `src/main/dig` 的 523 个 Testcase 中仅 `processor/ProcessorHDLTest.dig` 的 `JMP short back` 为 `Enabled=false`；启用且非空 = **522**，与 JUnit 断言一致。
- `dig/test` 的 201 个 Testcase 全部启用；JUnit 断言 199，差值 2 的解释见 §3。

### 1.1 v0.31 `examples` 目录分布（文件数 / 带测试文件 / 用例数）

| 目录 | 文件 | 带测试 | 用例 | 目录 | 文件 | 带测试 | 用例 |
|---|---:|---:|---:|---|---:|---:|---:|
| `74xx` | 9 | 4 | 4 | `nmos` | 7 | 7 | 9 |
| `cmos` | 19 | 17 | 24 | `pld` | 6 | 6 | 10 |
| `combinatorial` | 34 | 31 | 31 | `processor` | 46 | 4 | 292 |
| `generic` | 22 | 8 | 23 | `sequential` | 31 | 20 | 20 |
| `graphicRam` | 3 | 0 | 0 | `hdl` | 3 | 1 | 1 |
| `hazard` | 4 | 0 | 0 | `misc` | 5 | 0 | 0 |
| 合计 | **189** | **98** | **414** | | | | |

- `processor` 的 292 个用例中，`ProcessorTest.dig` 146 个、`ProcessorHDLTest.dig` 143 个（另有 1 个禁用用例），其余 2 个带测试文件合计 3 个；其余 94 个带测试文件合计 122 个用例。
- `ProcessorHDLTest.dig` 共含 144 个 Testcase（启用 143 个，禁用 `JMP short back`）；v0.31 `examples` 与 master `src/main/dig` 均如此。

### 1.2 master `src/test/resources/dig/test` 目录分布

| 目录 | 文件 | 带测试 | 用例 | 目录 | 文件 | 带测试 | 用例 |
|---|---:|---:|---:|---|---:|---:|---:|
| `.`（根） | 14 | 13 | 16 | `shapes` | 2 | 2 | 2 |
| `74xx` | 1 | 1 | 1 | `splitter` | 10 | 7 | 9 |
| `RAM` | 1 | 1 | 1 | `switch` | 37 | 36 | 47 |
| `arith` | 5 | 5 | 5 | `transp` | 16 | 13 | 13 |
| `async` | 2 | 2 | 2 | `vhdl` | 70 | 57 | 60 |
| `counter` | 2 | 2 | 2 | `weak` | 2 | 1 | 1 |
| `directConnection` | 3 | 3 | 3 | `docu` | 3 | 2 | 2 |
| `fet` | 13 | 13 | 14 | `generics` | 7 | 4 | 4 |
| `inputInvert` | 3 | 3 | 4 | `net` | 5 | 3 | 3 |
| `newRomManger` / `oldRomManager` | 2 / 2 | 1 / 1 | 1 / 1 | `pinControl` | 2 | 2 | 2 |
| `pld` | 8 | 7 | 7 | `power` | 3 | 0 | 0 |
| `romContent` | 3 | 1 | 1 | 合计 | **216** | **180** | **201** |

### 1.3 向量语言特性使用频次（带测试文件数）

| 特性 | v0.31 examples | dig/test | 特性 | v0.31 examples | dig/test |
|---|---:|---:|---|---:|---:|
| 时钟列 `C` / `val:C` | 31 | 35 | `val:X`（通配） | 7 | 5 |
| 表达式 `(expr)` | 30 | 42 | `val:Z`（高阻） | 4 | 30 |
| `loop … end loop` | 22 | 29 | `num:hex`（`0x…`） | 6 | 17 |
| `repeat(n)` | 15 | 21 | `num:bin`（`0b…`） | 0 | 4 |
| `bits(n, expr)` | 20 | 9 | `init` | 2 | 1 |
| `let` | 1 | 5 | `memory` | 2 | 0 |
| `program(...)` | 2 | 1 | `fn:random` | 1 | 2 |
| `resetRandom` | 0 | 1 | `while` | 0 | 1 |
| `declare` | 0 | 1 | `fn:signExt` | 0 | 1 |
| `ite` | 0 | 0 | | | |

> 频次由 `tools/test_scan_corpus.py` 静态提取（按文件去重），只作移植优先级参考；`ite`、`signExt`、`while`、`declare`、`resetRandom` 等长尾特性虽在语料中极少，仍属 TEST-01 必须实现的语法。

## 2. 基线运行结果

采集方式（`tools/test_run_baseline.py`）：

```text
cwd = <语料根目录>
java -cp D:\digital-ref\Digital-v0.31\Digital\Digital.jar CLI test -circ <相对 .dig 路径>
```

4 路并发、单文件超时 300 s、v0.31 jar、JDK 27、默认中文 locale（故失败消息为中文；英文原文见 §4.7）。JSON 记录每文件的 `status / exit_code / tests_passed / tests_failed / labels_passed / failed_tests / duration_ms / features / notes`。

| 语料 | 文件 | 带测试 | 用例 | 文件级结果 | 用例级结果 | 墙钟耗时 |
|---|---:|---:|---:|---|---|---:|
| v0.31 `examples` | 189 | 98 | 414 | 98 passed、0 failed | 414 通过、0 失败 | 79.6 s |
| master `dig/test` | 216 | 180 | 201 | 176 passed、4 failed（预期） | 197 通过、3 行失败 + 1 例建模型期报错 | 110.1 s |

- 单文件耗时含 JVM 启动（约 2.3–3 s）；最慢：v0.31 `processor/VGA/sync.dig` 9296 ms、`processor/ProcessorTest.dig` 4889 ms（146 例）、`sequential/Counter-D.dig` 4641 ms、`processor/ProcessorHDLTest.dig` 4562 ms（143 例）、`combinatorial/Multiply16Bit.dig` 4156 ms；`dig/test` 最慢为 `TwoTestCases.dig` 3421 ms、`fet/nand.dig` 3343 ms。
- 空标签用例在 CLI 中标签为 `unnamed`：v0.31 有 75/414 个，`dig/test` 有 163/197 个通过行。
- v0.31 `74xx/CrazySmallCPU.dig` 在模型加载阶段向 stdout 多输出 18 行旧 ROM 管理器日志，随后打印 `unnamed: passed`；CLI 对拍时需按原版保留（或按行过滤白名单）。
- v0.31 `processor/ProcessorHDLTest.dig` 的禁用用例 `JMP short back` 不执行，CLI 与 JUnit 均只见 143 个。
- 基线运行未覆盖 master `src/main/dig`（含 5 个新增 `test/*.dig` 与 5 个 `graphicRam/mandelbrot/*`）；master 的 `test/CounterWithTest.dig` 含标签为 `Failing` 的预期失败用例（见 §3）。`test_baseline_dig_test.json` 是用 v0.31 jar 跑 master 测试资源，依据见 `feature-audit.md` §16。

### 2.1 4 个预期失败（`dig/test` 基线，均为 `exit != 0`）

| 文件 | 标签 | 退出码 | CLI 输出（中文 locale） | 根因与对应 JUnit 机制 |
|---|---|---:|---|---|
| `fet/burn_Error.dig` | `Failing` | 1 | `Failing: failed (33%)` | 3 行向量中 1 行不匹配；英文值表 `G Y` / `1 E: 0 / F: 1` / `0 1` / `Z 1`。标签含 `Failing`，JUnit 期望不通过 |
| `switch/burn2Error.dig` | `Failing` | 2 | `Failing: failed due to an error`；`Failing: 不能将上拉和下拉电阻连接到同一网络` | 第 1 个失败来自模型 `ERROR_OCCURRED`（`failed due to an error`）；随后 `ErrorDetector.check()` 以 `err_pullUpAndDown` 再计 1 次。共 2 个失败 → 退出码 2 |
| `switch/burnError.dig` | `Failing` | 2 | `Failing: failed due to an error`；`Failing: 在一条导线上存在多于一个输出信号导致短路。` | 同上；网络错误为 `err_burnError`（多输出短路） |
| `transp/crossTestError.dig` | （空） | 1 | `unnamed: 管脚 'A' 在组件 '…\transp\crossE.dig' 中重复` | 子电路 `crossE.dig` 引脚重复，模型构建期抛 `PinException`（`err_duplicatePinLabel`）；0 行执行 |

英文原文（`lang_en.xml`）：`err_pullUpAndDown` = "It is not allowed to connect a pull-up and pull-down resistor to the same net."；`err_burnError` = "More than one output is active on a wire, causing a short circuit."；`err_duplicatePinLabel` = "Pin ''{0}'' in component ''{1}'' exists twice."。

> 退出码 = 失败/出错计数（每用例 1，`ErrorDetector` 追加的错误同样计 1），详见 `cli.md` §2、§6。`crossTestError.dig` 在 `tests_passed=0, tests_failed=0` 的情况下退出码为 1——实现时不能把"无失败行"当作通过。

## 3. JUnit `TestExamples` 语义（必须复刻的验收逻辑）

源码：`src/test/java/de/neemann/digital/integration/TestExamples.java`、`ToBreakRunner.java`、`FileScanner.java`。

| 断言 | `testDistExamples`（`src/main/dig`） | `testTestExamples`（`dig/test`） |
|---|---|---|
| 扫描到的 `.dig` 数 | 330（含 `lib/` 132） | 216 |
| 计入的 Testcase 数 | 522（= 启用且非空 522） | 199（静态扫描 201，差 2 见下） |

每个 `.dig` 的检查流程：

1. `shouldFail = 文件名以 "Error.dig" 结尾`（共 14 个 `*Error.dig` 夹具）。
2. `new ToBreakRunner(dig)`：加载电路 → `ModelCreator.createModel(false)` → `model.init(true)`（`getAsyncInfos()!=null` 时先 `setAsyncMode()`）→ `ErrorDetector.check()`。构造期抛任何异常：`shouldFail` 则忽略并返回，否则测试失败。
3. 若路径含 `/lib/` → 断言 `lockedMode == true`，否则 `lockedMode == false`（"wrong locked mode"）。
4. 遍历 `circuit.getTestCases()`（启用 Testcase 的**电路元素顺序**）：`testCasesInFiles++`；新建 `ErrorDetector`，`new TestExecutor(tc, circuit, library).addObserver(ed).execute()`；若标签含 `"Failing"` → 断言 `!allPassed()`，否则断言 `allPassed()`；再 `ed.check()`（节点/网络错误使测试失败）。
5. 测试循环内的异常：`shouldFail` 则忽略并返回，否则失败。
6. 循环结束后若 `shouldFail` → 强制失败（`"File should fail but doesn't!"`）——**每个 `*Error.dig` 必须在建模型、初始化或测试阶段真的失败**。
7. 若电路属性 `IS_GENERIC`：恰有 1 个启用 `GenericInitCode` 元素；`ResolveGenerics.resolveCircuit(...).cleanupConcreteCircuit()` 后，具体电路中不得残留缓存属性 `GEN_ARGS_KEY`，也不得有 `GenericInitCode`；生成的模型可 `init()`。
8. `TestExecutor` 对带泛型代码的 Testcase（`hasGenericCode()`）会先用该 Testcase 的元件属性 `ResolveGenerics.resolveCircuit(...)` 再建模型；不含泛型代码的用原电路。

**199 与 201 的对账**：`dig/test` 中两个 `*Error.dig` 在 `ToBreakRunner` 构造期就抛异常并提前返回，它们的 Testcase 不会计入 `testCasesInFiles`：`transp/crossTestError.dig`（建模型期 `PinException`）与 `fet/burn_Error.dig`（`model.init(true)` 后的 `ErrorDetector.check()` 抛 burn 相关错误）。201 − 2 = 199，与断言一致。`switch/burnError.dig`、`switch/burn2Error.dig` 构造期不抛异常，进入循环并各计 1 个用例，由 `Failing` 标签 + `ErrorDetector` 判定为预期失败。

> 对 `digital-rs` 的启示：除了"通过/失败"本身，还要复刻 **`ErrorDetector` 的节点/引脚/网络检查**、**模型初始化期错误的归类**（构造期 vs 执行期）、**`Failing` 标签约定**、**`*Error.dig` 预期失败夹具**、**泛型解析与清理**、**库电路 `lockedMode` 不变量**。这些对应 TEST-01/02/08 与 FILE-05。

## 4. 测试向量语言规范（`Testdata` / `TestCaseDescription`）

原版内置帮助为 `msg_testVectorHelp`（`lang_en.xml`，测试数据编辑器里的 "Test vectors" 帮助页），本节按源码 `testing/parser/*`、`testing/TestExecutor.java`、`MatchedValue.java`、`TestResult.java`、`data/Value.java`、`core/Bits.java` 逐项校准，**以源码行为为准**（含若干帮助文本未写的细节与怪癖）。

### 4.1 存放与绑定模型

- `.dig` 中的测试用例是一个 `<visualElement>`：`<elementName>Testcase</elementName>`；属性 `Label`（可空）、`Testdata`（XStream 别名 `testData` → `<dataString>…</dataString>`，纯文本测试向量）、`Enabled`（默认 true）、可选 `Generic code`（`Keys.GENERIC`，泛型参数化代码）。`Circuit.getTestCases()` 只返回**顶层电路**中 `Enabled=true` 的 Testcase，顺序为 `getElements(...)` 顺序（电路内顺序）。`svg -hideTest` 与 `Export` 的 `hideTests` 会隐藏该元件（见 `cli.md` §3）。
- `TestCaseDescription` 首次使用时解析并缓存 `names / lines / virtualSignals / modelInitializer / random`。`seed` 非 transient（缺省 0）：首次 `check()` 若 `seed == 0` 取 `System.currentTimeMillis()`，随后 `random.setSeed(seed)`。因此**含 `random()` 的用例默认跨运行不确定**；`resetRandom;` 把随机数发生器重置回同一 seed，使同一用例内前后两段序列可复现（`rndReset.dig` 即依赖此行为）。
- **首行 = 表头**（第一个非空行；空行与注释行可出现在此之前）。表头按空白（空格/制表符）切成名字，名字是**任意不含空白的字符串**（不走正文标识符规则），因此 `Q_3`、`1A`、`C_i-1`、`D_out`、`/3` 都合法。表头中的 `#` 注释会被剥离；名字重复 → `err_nameUsedTwice_N`。
- **名字绑定**（`TestExecutor` 构造）：
  1. `/pin` 解析：以 `/` 开头的表头名，取其余部分 `trim()` 后按**引脚号**匹配：先遍历模型信号 `s.getPinNumber()`（多个匹配时后者生效），再遍历时钟 `c.getClockPin()`；找到则替换为对应信号名/时钟标签，找不到保留原样（后续报 `err_testSignal_N_notFound`）。例：`/3` 绑定到引脚号为 `3` 的信号。
  2. **输入**：`model.getInputs()` 中名字出现在表头的信号（按模型输入顺序加入 `inputs`）；`model.getClocks()` 中标签出现在表头的时钟（`C` 列 → 时钟输入，按模型时钟顺序追加）。
  3. **输出**：`model.getTestOutputs()` 中名字出现在表头的信号；对每个输入信号，若存在 `getBidirectionalReader()` 且表头含 `<输入名>_out`，则该 `_out` 为输出（用于高阻回读，例见 §4.8）；`declare` 声明的虚拟信号若名字出现在表头，则作为 64 位输出。**列顺序恒为表头顺序**（`inputs`/`outputs` 只是按各自顺序引用列下标）。
  4. 任一表头名未被上述任一角色使用 → `err_testSignal_N_notFound`；CLI `-allowMissingInputs`（或 `setAllowMissingInputs(true)`）时改为加入一个"无后端信号"的输入（每行仍必须为它给出值，但不会写入模型）。
  5. 同一名字只能绑定一次（如输入同时又是测试输出或 `_out` 重名）→ `err_nameUsedTwice_N`。
  6. 没有任何输入 → `err_noTestInputSignalsDefined`；没有任何输出 → `err_noTestOutputSignalsDefined`。
- **行内可读变量**：表达式求值时，变量先查 `Context`（`let` / 循环变量）；查不到且为顶层上下文时，可在 `model.getTestOutputs()` 中按名字取**当前实际输出值**（不是向量里的期望值列）。**输入信号不可在表达式中读取**（源码注释：某些求值时机输入尚未写入）。这允许用 `while(!(Q_3 & Q_2 & Q_1 & Q_0))` 之类的条件依赖电路当前状态。
- **初始化语句**（`init` / `memory` / `program`）：解析时收集进 `ModelInitializer`，在 TestExecutor 构造末尾、`model.init()` 之前**按出现顺序一次性应用**；它们可以出现在正文任意位置（帮助文本：位置无关，但不能在表头之前）。CLI `-tests` 外置测试文件时，只取该文件的 Testcase 列表，被测电路仍为 `-circ` 文件。

### 4.2 词法（`Tokenizer`）

| 元素 | 规则 |
|---|---|
| 注释 | `#` 到行尾（在字符读取层剥离，可出现在任意位置；注释后的换行仍产生 EOL） |
| 空白 | 仅空格与制表符；`\n`、`\r` 为 EOL 分隔符；空行忽略 |
| 标识符 | `[A-Za-z_][A-Za-z0-9_]*`；**关键字区分大小写且必须全小写**：`end` `loop` `repeat` `bits` `let` `resetRandom` `while` `declare` `program` `init` `memory`；其他大小写形式（如 `Loop`、`END`）是普通标识符 |
| 数字 | 以数字开头，继续吸收数字、`a-f/A-F`、`x/X`、`:`、`.`；因此 `0x1F`、`0b1010` 是 NUMBER，`12ab` 也是一个 NUMBER（随后解码失败）；**不能以字母开头** |
| 运算符/标点 | `( ) ; , = & \| ^ + - * / % << >> < <= > >= == != ~ !` |
| 行号 | 从 1 起，`\n` 递增；错误信息中的行号为**当前 token 读取位置**（通常是出错行） |

数字字面量由 `Bits.decode(str, parseFloats=true)` 解码（行值、表达式数字、`init`/`memory`/`program` 均走它）：

- `0x…` / `0X…` 十六进制；`0b…` / `0B…` 二进制；以 `0` 开头且后随八进制数字 → **八进制**（`010` = 8；`08` 非法）；其余十进制。
- 负数只支持前导 `-` 的十进制（`-0x10` 非法；`-0` 返回 0）；`-` 作为独立运算符时由解析器处理（见 §4.5 一元 `-`）。
- `parseFloats=true` 时：含 `.` 的 token 按 Java `Float.parseFloat` 转成 float 位模式（`Double.parseDouble` 若以 `d/D` 结尾）——如 `1.5` → `0x3FC00000`；含 `:` 的 token 为定点数 `x:frac` → `round(x * 2^frac)`——如 `1.5:8` → 384。`Bits.decode` 还支持 `'c'` 字符字面量，但 tokenizer 不识别 `'`（会成为 UNKNOWN token），测试向量中实际不可用。这些浮点/定点形式在三个语料中均未出现，属于**移植时需照搬的边界行为**（可放单元测试）。

### 4.3 文法

```text
file        := header EOL? statement*
header      := NAME (WS+ NAME)*            # 第一个非空行；NAME 为任意非空白串
statement   := row
             | initStmt | memoryStmt | programStmt | declareStmt
             | letStmt | resetRandomStmt
             | repeatStmt | loopStmt | whileStmt
row         := valueAtom+                  # 直到 EOL/EOF；必须生成恰好 |header| 个值
valueAtom   := NUMBER
             | 'bits' '(' expr ',' expr ')'      # bits(位数, 值)：高位在前，逐位生成 位数 个 0/1
             | '(' expr ')'                      # 生成 1 个 64 位值
             | IDENT                             # X / Z / C（大小写不敏感：Value 内部 toUpperCase），其它为错误
initStmt    := 'init' IDENT '=' ['-'] NUMBER ';'
memoryStmt  := 'memory' IDENT '(' NUMBER ')' '=' NUMBER ';'
programStmt := 'program' '(' NUMBER (',' NUMBER)* ')'
declareStmt := 'declare' IDENT '=' expr ';'
letStmt     := 'let' IDENT '=' expr ';'
resetStmt   := 'resetRandom' ';'
repeatStmt  := 'repeat' '(' expr ')' row              # 只重复"一行"，不是语句块
loopStmt    := 'loop' '(' IDENT ',' expr ')' statement* 'end' 'loop'
whileStmt   := 'while' '(' expr ')' statement* 'end' 'while'
expr        := 按 §4.5 优先级
```

要点与源码细节：

- **语句起始分派**（`parseRows`）：一行首 token 为 `bits`/`(`/IDENT/`NUMBER` → 单行向量；其余关键字进入对应语句。`repeat(n)` 后只解析**一行**（`parseSingleRow()`），不能跟 `end`；`loop`/`while` 体内可包含任意语句（含嵌套循环和 `let`），以 `end loop` / `end while` 闭合；`end` 后必须匹配对应关键字。
- **循环次数**：`repeat`/`loop` 的次数由表达式求值（空上下文，因此不能引用循环变量或电路输出）后取 `long`，> `2^24`（16,777,216）→ `err_toManyIterations`，否则截为 `int`。`repeat(n)` 的迭代变量固定叫 `n`；`loop(var, n)` 用给定变量名；两者每次迭代把变量设为 `0..count-1`（子上下文）。`let` 写入当前（最内层）上下文；嵌套循环里的 `let` 不泄漏到外层（每层 `repeat`/`loop` 新建子 `Context`）；`while` **不新建**子上下文，`let` 直接写当前上下文供条件与下次迭代使用。`while` 无迭代上限保护（死循环是用户责任，移植时保持语义一致，必要时可加"可中止"仅限 UI 层）。
- **行发射是急切且流式的**：`lines.emitLines(listener, context)` 在 `execute()` 时现算现发（不预先物化成表），所以 `while` 可依据电路输出值决定何时停止，且错误（行宽不符、变量不存在等）在执行过程中才暴露。
- **行描述**：`L<起始行号>`；若上下文非空追加 `;<name>=<value>`（按父→子上下文顺序，每层内为 Java `HashMap` 迭代顺序——**注意：多变量时顺序不稳定**，对拍失败行号/描述时以原版输出为准或避免依赖顺序）；输入含 `X` 通配时再追加 `;X=<n>`（见 §4.6）。
- **行宽校验**：每个 `valueAtom` 实际生成的值个数之和 ≠ 表头列数 → `err_testDataExpected_N0_found_N1_numbersInLine_N2`（期望列数、实际个数、行号）。
- **数字字面量 token 的上下文差异**：行首/行中 NUMBER 总是 `convToLong`（`parseFloats=true`）；IDENT 形式的值（`x`、`z`、`c`、`X`、`Z`、`C` 或诸如 `A5` 的串）走 `new Value(ident.toUpperCase())`，仅 `X`→DONTCARE(0)、`Z`→HIGHZ(0)、`C`→CLOCK(1)，其余 `Bits.decode(val)`（`parseFloats=false`，十进制/`0x` 等——但以字母开头的串无法形成合法数字，实际都会报 `err_notANumber_N0_inLine_N1`）。因此二进制/十六进制字面量必须写成 `0x…`/`0b…` 的数字形式。
- 表头后没有正文、或正文为空：解析成功，但零行执行时 `allPassed()` 为 false（`passedCount==0`），CLI 打印 `failed (100%)`。

### 4.4 语句语义

| 语句 | 语义 | 错误 |
|---|---|---|
| `init name = value;` | 模型初始化前用 `model.getSignalSetter(name).set(value, 0)` 覆盖**带标签的信号**（如寄存器/输入标签）。`value` 可为负十进制。 | 找不到 setter → `err_testSignal_N_notFound` |
| `memory name(addr) = value;` | 在模型节点中找 `RAMInterface` 且 `label == name` 的唯一实例，把 `memory.setData(addr, value)`。 | 0 个 → `err_noMemoryFound`；多个 → `err_multipleMemoriesFound` |
| `program(n0, n1, …);` | 找 `ProgramMemory && isProgramMemory()` 的唯一节点，`setProgramMemory(DataField)`：从地址 0 起依次写入，其余地址为 0（整块替换）。 | 0 个 → `err_noRomFound`；多个 → `err_multipleRomsFound` |
| `declare name = expr;` | 声明虚拟信号，若 `name` 在表头中则作为输出列，**64 位**，比较时每次求值 `expr`（上下文为行发射上下文/顶层）；同名重复声明 → `err_virtualSignal_N_DeclaredTwiceInLine_N` | 表达式错误在求值或解析时报 |
| `let name = expr;` | 行发射期在当前上下文定义/覆盖变量，后续行与表达式可引用 | 表达式错误 |
| `resetRandom;` | 调用 `seedReset.resetSeed()` → `random.setSeed(seed)`，重置随机序列 | — |

**关于 `init` 的标签范围**：`Signal.Setter` 来自模型信号；`memory` 按内存元件 `Label` 匹配；`program` 只认被标记为程序存储器的 `ProgramMemory`（如 `ProgramROM`/`ROM` 勾选"程序存储器"）；详见 `feature-audit.md` SIM/COMP 中存储器条目。

### 4.5 表达式与函数

**优先级**（`OperatorPrecedence`，从低到高；同级左结合）：

| 级别 | 运算符 | 说明（Java `long` 64 位语义） |
|---:|---|---|
| 1（最低） | `\|` | 按位或 |
| 2 | `^` | 按位异或 |
| 3 | `&` | 按位与 |
| 4 | `==` `!=` | 相等/不等 → 1/0 |
| 5 | `>` `>=` `<` `<=` | 比较（有符号）→ 1/0 |
| 6 | `<<` `>>` | 左移/算术右移（移位量按 Java 规则取低 6 位） |
| 7 | `+` `-` | 加/减（回绕） |
| 8（最高） | `*` `/` `%` | 乘/除/取余（向零截断；除数为 0 抛 `ArithmeticException`，执行期被包装为 `err_whileExecutingTests_N0`） |
| 一元 | `-` `~` `!` | 取负 / 按位取反 / 逻辑非（`x == 0 ? 1 : 0`）；`-` 与 `~` 可叠加并作用于 primary（`--5`、`~-1` 合法，解析为右结合的一元链）；`!` 同理 `!!x` |
| primary | 数字、变量名、`函数名(expr, …)`、`( expr )` | 变量：上下文变量 → 测试输出当前值 → 否则 `err_variable_N0_notFound`；函数见下 |

- 一元运算符在 `parseIdent` 中递归作用于下一个 ident（即数字、变量、函数调用、括号表达式或另一个一元），所以 `-a*b` 解析为 `(-a)*b`（一元优先于乘），`!a==b` 解析为 `(!a)==b`。
- 函数名**区分大小写**且只认三个内置：`signExt`、`random`、`ite`。参数个数不符 → `err_wrongNumOfArgsIn_N0_InLine_N1_found_N2_expected_N3`；未知函数 → `err_function_N0_notFoundInLine_N1`。
  - `signExt(bits, value)`：`bits` 必须 `0 ≤ bits ≤ 63`，否则 `err_invalidValue_N0_inFunction_N1`（函数名 `signExt`）。`value` 取低 `bits` 位；若符号位（第 `bits-1` 位）为 1，则高位补 1（返回 `value & mask | ~mask` 的有符号 64 位值），否则零扩展。`bits=0` 时 `mask=0`、符号位为 `1<<-1`（Java 移位取模 63 → 即第 63 位）：源码逻辑为 `(value & signBit)!=0 ? (value&0)|~0 : value&0`，即 `v<0` 返回 `-1`、否则 `0`（2026-12-22 按源码校正；此前误写为恒返回 0）。
  - `random(max)`：`java.util.Random.nextLong()` 的**无符号余数** `Long.remainderUnsigned(v, max)`。默认 seed 见 §4.1；`resetRandom;` 复位。若要逐位复现原版随机序列，需实现 Java `Random` 的 48 位 LCG（`seed = (seed ^ 0x5DEECE66D) & ((1<<48)-1)`；`next(32)` 返回 `seed >>> 16`；`nextLong() = ((long)next(32) << 32) + next(32)`）。`max == 0` 抛 `ArithmeticException`（执行期包装错误）；`max < 0` 按无符号数参与余数。
  - `ite(cond, then, else)`：`cond != 0` 取 `then`，否则取 `else`；**惰性求值**（只求所选分支）。
- 表达式在两类时机求值：① 行发射期（`repeat`/`loop` 次数、`bits()`、`(expr)` 值、`let`、`while` 条件、`declare` 输出）；② 解析期仅对循环次数做常量求值（空上下文）。

### 4.6 单行执行语义（`advanceModel` → 比较）

对一个生成的 `TestRow`（列值 `values`，行描述 `description`）：

1. **写非时钟输入**：按 `inputs` 顺序，列值类型不是 `CLOCK` 时写入模型输入：`HIGHZ` → `setToHighZ()`，否则 `setValue(value)`。
2. **时钟列**：若本行任一输入列的值为 `CLOCK`（`C`）：
   - `model.doStep()`（先把非时钟输入传遍电路）；
   - 记录一行**时钟中间行**（`addClockRow`，不进结果表、不计入行列，仅用于 UI 调试）；
   - 把 `CLOCK` 列写入时钟（`C` 的值为 1 → 时钟拉高），并再次 `model.doStep()`；
   - 再记一行时钟中间行；
   - **恢复时钟**：对每个时钟输入执行 `setBool(!getBool())`（拉高后取反 → 低），写回 `res[col]`；
   - 无论是否有 C 列，最后都再执行一次 `model.doStep()`（无 C 时即唯一一次；有 C 时共 3 次 `doStep`）。
3. **比较输出**：对本行每个输出列，构造 `MatchedValue(expected = values[col], found = 实际输出)`：
   - `mask = (1L << found.getBits()) - 1`；**怪癖**：当输出位宽为 64 时，Java 的移位按模 64 计算，`1L << 64 = 1` → `mask = 0`；而 `isEqualTo` 在 `mask == 0` 时按**完整 64 位精确相等**比较。位宽 `< 64` 时按 `mask` 截取后比较：`(found & mask) == (expected & mask)`，即**期望值超出输出位宽的高位被忽略**。移植时不要"修正"这两条。
   - 匹配规则（`Value.isEqualTo`）：任一方为 `DONTCARE`（`X`）→ 通过（期望 `X` 恒通过；实际值不会产生 DONTCARE）；类型不同 → 失败（期望普通数/`Z` 而实际为高阻，或期望 `Z` 而实际不是高阻）；双方 `HIGHZ` → 通过；否则按上面数值比较。实际值来自 `ObservableValue`（`isHighZ()` 为真则类型 `HIGHZ`）。
   - 不匹配时值的显示为 `E: <实际> / F: <期望>`（`msg_testExp_N0_found_N1` = `"E: {0} / F: {1}"`）；`Value.toString()`：`HIGHZ`→`Z`、`DONTCARE`→`X`、`CLOCK`→`C`、普通值→`IntFormat.toShortHex(value)`。
4. **输入 `X` 通配展开**（`LineListenerResolveDontCare`，在进入 `advanceModel` 之前）：对本行**输入列**中值为 `DONTCARE`（`X`）的列，按 `inputs` 顺序收集 `dcIndex`，共 `2^k` 种组合逐一执行；第 `n` 种组合中第 `j` 个通配列取 `(n >> j) & 1`；每行描述追加 `;X=<n>`。若某组合失败，`ValueTable` 中该行携带期望/实际并在描述中区分 `;X=n`。输出列写 `X` 不展开（恒通过）。
5. **失败/通过计数**（`TestResult`）：每行全部输出列通过则 `passedCount++`，否则 `failedCount++`；`allPassed() = !errorOccurred && failedCount == 0 && passedCount > 0`。
   - 失败百分比：`passedCount == 0` → `100`；否则 `p = (100 * failedCount) / (failedCount + passedCount)`（整除向下取整），若 `p == 0 && failedCount > 0` 则取 `1`。
   - 值表只保留有限行：通过行最多 `1024` 行（`MAX_RESULTS = 1<<10`），出错行最多 `2048` 行；超出部分置 `toManyResults`，**不影响通过/失败结论**（`TestResult` 注释：只影响显示）。CLI `-verbose` 打印的 `ValueTable` 也受此限制，对拍极长用例时注意。
   - 模型在执行中发出 `ERROR_OCCURRED` 事件 → `errorOccurred = true`，CLI 打印 `<label>: failed due to an error`（`allPassed()` 恒 false）。错误发生后仍会继续执行剩余行（除非抛异常）。
   - 行发射/执行期间抛出的 `RuntimeException`（如除零、变量缺失的 `ParserException` 被包成运行时异常）→ `errorOccurred = true`，包装为 `TestingDataException(err_whileExecutingTests_N0, label)`：CLI 进入 catch 分支打印 `<label>: <消息>`。
6. **调试定位**：GUI 结果表点击某行可把电路恢复到该测试行状态（`executeTo(row)`：重新执行到第 `row` 行，`advanceModel` 并支持时钟中间步），原版 v0.26 行为，见 TEST-03。

### 4.7 错误消息表（`lang_en.xml` 原文；zh 以 `lang_zh.xml` 为准）

| 消息键 | 英文原文 | 触发点 |
|---|---|---|
| `err_nameUsedTwice_N` | `Signal {0} is used twice!` | 表头重名；或同一名字绑定为多个角色 |
| `err_unexpectedToken_N0_inLine_N1` | `Unexpected token ({0}) in line {1}.` | 语法错误（token 名或标识符文本） |
| `err_notANumber_N0_inLine_N1` | `Value {0} in line {1} is not a number!` | 行值 IDENT 非 `X`/`Z`/`C` 且无法解码；数字解码失败 |
| `err_virtualSignal_N_DeclaredTwiceInLine_N` | `Virtual signal {0} declared twice in line {1}!` | `declare` 重名 |
| `err_function_N0_notFoundInLine_N1` | `Function {0} not found in line {1}!` | 未知函数 |
| `err_wrongNumOfArgsIn_N0_InLine_N1_found_N2_expected_N3` | `Number of arguments in function {0} in line {1} not correct (found {2}, expected {3})!` | 函数参数个数不符 |
| `err_variable_N0_notFound` | `Variable {0} not found!` | 表达式变量未定义且非测试输出 |
| `err_toManyIterations` | `Too many iterations in a loop.` | `repeat`/`loop` 次数 > 2^24 |
| `err_testDataExpected_N0_found_N1_numbersInLine_N2` | `Expected {0} but found {1} values in line {2}!` | 行生成值个数 ≠ 表头列数（原文尾部带 4 个空格换行，对拍 CLI 输出时注意） |
| `err_testSignal_N_notFound` | `Test signal {0} not found in the circuit!` | 表头名未绑定（未开 `allowMissingInputs`）；`init` 找不到信号 |
| `err_noTestInputSignalsDefined` | `No input signals defined in test vector!` | 无输入列 |
| `err_noTestOutputSignalsDefined` | `No output signals defined in test vector!` | 无输出列 |
| `err_noRomFound` | `No program memory found! The program memory needs to be flagged as such.` | `program(...)` 时无程序存储器 |
| `err_multipleRomsFound` | `Multiple program memories found! Only one program memory is allowed.` | `program(...)` 时多个程序存储器 |
| `err_noMemoryFound` | `No memory "{0}" found in the model!` | `memory name(...)` 找不到该标签的 RAM |
| `err_multipleMemoriesFound` | `Multiple memories "{0}" found in the model!` | `memory name(...)` 匹配多个 RAM |
| `err_whileExecutingTests_N0` | `During the execution of the tests "{0}" an error has occurred!` | 执行期运行时异常包装（消息按 Java 异常链打印） |
| `err_errorParsingTestdata` | `Error parsing the test data.` | 解析失败包装（GUI/执行入口） |
| `err_invalidValue_N0_inFunction_N1` | `Invalid value {0} in function {1}!` | `signExt` 的 `bits` 不在 0..63 |
| `msg_testExp_N0_found_N1` | `E: {0} / F: {1}` | 值表失败单元格：实际/期望 |

> 注意：`err_testSignal_N_notFound` 等消息中的 `N` 是**占位符**；实际 `Lang.get` 用位置参数 `{0}` 填充。

### 4.8 语料真实示例（节选）

**基础：组合/时序**

```text
C Q1 Q0
0 0  0
C 0  1
C 1  0
C 1  1
C 0  0
```

**`repeat` + `bits`（穷举加法器，帮助文本）**

```text
           C_i-1  A_3 A_2 A_1 A_0  B_3 B_2 B_1 B_0  C_i S_3 S_2 S_1 S_0
repeat(256)  0    bits(4,n>>4)     bits(4,n)        bits(5,(n>>4)+(n&15))
repeat(256)  1    bits(4,n>>4)     bits(4,n)        bits(5,(n>>4)+(n&15)+1)
```

**嵌套 `loop` + `let` + `random` + `resetRandom`（`dig/test/rndReset.dig`）**

```text
we adr in out

loop(a,256)
let d = random(256);
1 (a) (d) (d)
end loop

resetRandom;

loop(a,256)
let d = random(256);
0 (a) (0) (d)
end loop
```

**`while` 读取初始状态 + `let` 保存（`dig/test/TestCaseInitialState.dig`）**

```text
C Q_4 Q_3 Q_2 Q_1 Q_0

# get the current model state and store it in n0
let n0=(Q_4<<4)|(Q_3<<3)|(Q_2<<2)|(Q_1<<1)|Q_0;

# start the test execution
repeat(32) C bits(5,n+n0+1)
```

**`declare` 虚拟信号（`dig/test/virtualTestSignal.dig`）**

```text
A P S1 S2 Y

declare S1=(Y>>1)&1;
declare S2=(~(Y>>1))&1;

loop (n,20)
1 0 0 1 x
0 1 1 0 x
end loop
```

**`program` + 标签（`dig/test/programTestData.dig`，同文件两个 Testcase）**

```text
C Out

program(1,2,3,4)

0  1
C  2
C  3
C  4
C  0
```

**`X` 通配与 `Z` 高阻（`dig/test/fet/burn_Error.dig`、`splitter/BusSplitterHighZ2.dig`）**

```text
G Y          # X 输入会在输入列展开为 0/1 各一次
1 0
0 1
z 1
```

```text
A1 A0 B1 B0 Q1 Q0
z  z  0  0  0  0
0  0  z  z  0  0
```

**`_out` 双向回读（帮助文本）**

```text
OE CLK D D_out
0   0  0 0
0   C  1 1
1   0  z 1
0   C  0 0
1   0  z 0
```

## 5. 对等验收与对拍方案

**总目标**：`digital-rs CLI test` 在三个语料上与 v0.31 jar 的逐用例结论一致；`cargo test` 内的黄金用例不依赖 oracle。

| 层级 | 内容 | 通过标准 |
|---|---|---|
| L1 解析器单元测试 | `digital-core`（或 `digital-testing` 子模块）纯函数测试：词法、全部语句、表达式优先级/一元链、三个函数、行宽/行号错误、数字格式（含 `0x/0b/0/浮点/定点` 边界）、`repeat≤2^24`、UTF-8/中文注释 | 与 §4 逐条对应，错误键与行号一致 |
| L2 执行器集成测试 | 用小型手写 `.dig` + 向量覆盖：`C` 三阶段、`X` 展开顺序与 `;X=n`、输出位宽掩码（含 64 位 `mask=0` 怪癖）、期望值高位截断、`_out`、`/pin`、`allowMissingInputs`、`declare` 64 位、模型 `ERROR_OCCURRED`、`ErrorDetector`（`err_pullUpAndDown`/`err_burnError`/`err_duplicatePinLabel`）、`init`/`memory`/`program`、零行用例 `failed (100%)` | 行为逐项与 §4.6/§3 一致 |
| L3 语料回放 | ① v0.31 `examples`：98 文件 / 414 用例全部通过、退出 0；② master `dig/test`：176 文件通过，4 个 `*Error` 夹具按 §2.1 失败且失败行/退出码一致，其余 176 文件退出 0；③ master `src/main/dig`：102 个非 lib 带测试文件 + 53 个 lib 带测试文件全部通过（含 `test/CounterWithTest.dig` 的 `Failing` 标签预期失败） | 通过/失败结论、失败用例标签、失败行描述（`L…`）与失败百分比一致；`Failing`/`*Error.dig` 语义同 `TestExamples` |
| L4 CLI 对拍脚本 | `scripts/compare_cli.py`：对每文件运行 jar 与 `digital-rs CLI test -circ`（及 `-verbose`、`-allowMissingInputs`、`-tests` 变体），对 `(exit, stdout)` 归一化后比较（按行归一化：行尾、locale 固定 `en` 或 `zh`、路径分隔符，白名单过滤 `CrazySmallCPU.dig` 的 18 行旧日志）；`DIGITAL_REF_JAR` 存在时才运行 | 全量一致；差异输出逐条可读（行级 diff） |
| L5 JUnit 语义等价测试 | Rust 集成测试复刻 `TestExamples` 流程（`*Error.dig` 必须失败、`Failing` 标签、lib `lockedMode`、泛型解析清理、每用例 `ErrorDetector`），纳入 CI | 330/522 与 216/199 计数（按 `digital-rs` 自身统计口径可对本表 §3 对账）全部通过 |

**实施顺序建议**（M1 末～M2 初，TEST-01/02 优先）：

1. 先落纯解析/发射层（`Parser`、`Tokenizer`、`Context`、`LineEmitter*`、表达式与函数），用 L1 覆盖；这一层不依赖仿真器。
2. 再落 `TestExecutor` 绑定/初始化/推进/比较与 `TestResult`/`MatchedValue`，接 `digital-core` 的 `Model`/`Signal`/`Clock`/`ObservableValue`；用 L2 覆盖。
3. CLI `test`（`-circ`、`-tests`、`-allowMissingInputs`、`-verbose`）按 `cli.md` 实现，先跑通 v0.31 `examples`（L3①），再跑 master `dig/test`（L3②）。
4. 之后接 GUI 测试视图（TEST-03）、`F8`/`F11`、测试编辑器、`executeTo` 状态恢复（M2）。
5. M4 前接入 L4 对拍（oracle jar 不提交仓库；CI 可选 job，见 `feature-audit.md` Q6）。

**基线与复现命令**（只读参考树，输出写到 `docs/parity/tools/`）：

```powershell
python docs\parity\tools\test_scan_corpus.py D:\digital-ref\Digital\src\main\dig      # 静态扫描：330 文件 / 523 用例（启用 522）
python docs\parity\tools\test_scan_corpus.py D:\digital-ref\Digital\src\test\resources\dig\test  # 216 / 201
python docs\parity\tools\test_run_baseline.py `
  --examples D:\digital-ref\Digital-v0.31\Digital\examples `
  --jar D:\digital-ref\Digital-v0.31\Digital\Digital.jar `
  --out-json docs\parity\tools\test_baseline.json --out-csv docs\parity\tools\test_baseline.csv --workers 4
# 第二套基线把 --examples 换成 D:\digital-ref\Digital\src\test\resources\dig\test，输出换成 test_baseline_dig_test.*
```

## 6. 风险、怪癖与待确认

1. **`ValueTable.toString()` 与 `IntFormat.toShortHex` 的逐字符格式**：`-verbose` 对拍时需与 `data/ValueTable.java`、`data/StringList.java`、`core/IntFormat.java` 对齐（含列宽/分隔/换行与 `E: … / F: …` 前后空格）；本文件只约定语义，格式实现时对照源码补黄金快照。
2. **随机数**：`rndReset.dig` 只要求同 seed 复位后序列一致；若未来黄金用例带固定期望输出，需要 Java `Random` 兼容实现（§4.5 已给出算法要点）。
3. **多 `let` 变量的行描述顺序**：`Context.toString()` 遍历 `HashMap`，顺序不稳定；CLI 输出不打印行描述，但 GUI 结果表/`-verbose` 值表首列可能含 `L…;d=..;a=..`。对拍时对描述串采用"集合比较"或按原版 JVM 实测顺序。若 `digital-rs` 用 `IndexMap` 固定为插入顺序，属可接受的呈现层差异（不影响结论），但需在矩阵备注。
4. **`ErrorDetector` 覆盖范围**：`err_pullUpAndDown`、`err_burnError`、`err_duplicatePinLabel` 等只是语料触发的三类；`ErrorDetector` 在 `core/ErrorDetector.java` 中收集的其它节点错误（如位宽不匹配、未连接引脚等）须在 M1/M2 的模型层一并实现，否则 `*Error.dig` 夹具会有漏网。
5. **测试向量浮点/定点/ASCII 字面量**：语料未使用，但 `Bits.decode` 可达（`.`, `:`）；建议 L1 至少覆盖或明确记为"已确认不支持/未实现"并保持报错一致。
6. **`while` 无保护**：忠实实现会允许死循环；CLI/UI 层可加超时或用户中止，但不得改变正常终止时的结果。
7. **master 独有示例**：`src/main/dig/test/*.dig`（含 `CounterWithTest.dig` 的 `Failing` 标签）与 `graphicRam/mandelbrot/*` 尚未用 jar 实跑基线；M2 开始后用 `digital-rs` 自测，并可用 v0.31 jar 补跑以确认（预计 `Failing` 用例应打印 `failed`）。
8. **`cli.md` 与本文的 v0.31 实测差异记录**：`cli.md` 中 `crossTestError.dig` 示例的重复引脚消息被路径省略号截断（`…\transp\crossE.dig`），完整路径见 `test_baseline_dig_test.json` 原始输出；英文 locale 下消息为 `Pin 'A' in component '…' exists twice.`。
9. **测试用例外置文件（`-tests`）**：只取测试文件的 Testcase，绑定到 `-circ` 电路；若测试文件名所在目录与电路目录不同，模型资源相对路径仍以 `-circ` 所在目录为根（`cli.md` §2）。
10. **当前未完成**：`digital-rs` 尚无测试向量解析器/执行器（M1 末～M2）；`scripts/compare_cli.py` 与 L5 Rust 集成测试待建；本文件 §5 的 L1–L5 是 M2 的验收清单。





## 7. 实现进度（2026-12-22）

- 向量语言解析器（`crates/digital-core/src/testing_parser.rs`）与执行器（`testing_executor.rs`）已落地：`repeat`/`loop`/`while`/`let`/`declare`/`resetRandom`/`bits()`/三函数、`X` 展开、`C` 三阶段、64 位掩码怪癖、`MatchedValue`（`E: 期望 / F: 实际`）、`ValueTable`（含 `omitInTable` 时钟行）均已实现。
- `memory`/`program` 初始化目前报 `err_noMemoryFound`/`err_noRomFound`（待 RAM/ROM 元件）；`_out` 回读依赖 `SignalRef.reader`（尚未接线）；`init` 已实现。
- 通过文件：v0.31 `examples` 38/98（切片 2，含 `.dig` 子电路扁平化；见 `docs/PROJECT.md` §9.2 与 `tools/m1_cli_progress.json`）；v0.31 `dig/test` 尚未整目录回放。

## 8. 切片 3 进度（2026-12-22）

- 向量执行器已验证 86/98 个 v0.31 `examples` 文件（带参考 `lib`；不带 82/98）；`memory`/`program` 仍报 `err_noMemoryFound`/`err_noRomFound`（待处理器 `program(...)` 与 Generic 路径补齐再验证）。
- `a9af06a` 补 `RAMSinglePortSel`、`Terminal`、Ground/VDD 位宽与双向 `D` 引脚、非门元件 `inverterConfig`、预初始化同步后，86/98 无回归；`CrazySmallCPU.dig` 由"缺元件"转为 4 行输出不符（`E: 0x36/0x37/0x36/0x35` 对 `F: 0`），手动 clock stepping 对比 oracle PC 序列 `1→2→3→…` 与 Rust 振荡。
- 开关网络（TransGate 非法控制、短路 burn）错误均在模型稳态（对应 Java STEP 事件）返回，与 `TestExecutor` 的异常计数语义一致；`diode` 上下拉缺失错误在模型构建阶段返回。
- `romContent` 修复（2026-12-23）：builder 展平后按最终标签（`*` 替换后）把根属性 `romContent` 中的旧 `storedRoms`（`<entry><string>Label</string><data>…</data>`）与新 `romList/roms`（`romData/dataField`、`romFile/romFile+bigEndian` 外链 Logisim `v2.0 raw` hex）写入 `ROM`/`EEPROM`/`EEPROMDualPort` 的 `Data`（对齐 Java `ModelCreator.createModel → romManager.applyTo`，仅 `ROMInterface` 实现者）；`74xx/CrazySmallCPU.dig` 通过，通过数 **87/98**（带参考 lib；无 lib 83/98）。
- `49a4e12`（2026-12-23）：`init <signal>=v` 已接通 `Model::set_signal_by_name`（`In` 端口 `Drive`、`valueIsProbe` 探针 `Node` setter）；`memory <label>(addr)=v` 接通 `RAMInterface` 查找（`ram_nodes`/`set_ram_word`）；`program(...)` 接通 `ProgramMemory` 查找（`program_memory_nodes`/`set_program_memory`，替换语义）；错误文案对齐 `err_testSignal_N_notFound`/`err_noMemoryFound`/`err_multipleMemoriesFound`/`err_noRomFound`/`err_multipleRomsFound`。验证到 `processor/HDLExample.dig` 通过（88/98），`ProcessorTest`/`ProcessorHDLTest` 仍卡在 Generic 子电路 `TestIO.dig`。
- Generic 解析接入（`e0743d7`，2026-12-23）：`Testcase.hasGenericCode()` 判定为 `generic` 属性原串非空（不 trim）；电路 `isGeneric` 时顶层 generic 用 Testcase args 解析，否则用恰好 1 个 `enabled=true` 的 `GenericInitCode`；子电路 `.dig` 若 `isGeneric=true`，先取父解析写入的 elem args，否则执行元件自身的 `generic` 代码；解析后整组导线按 `WireConsistencyChecker` 合并/切分（T 型端点连接）。验证：`processor/HDLExample.dig`、`processor/ProcessorTest.dig`（146 用例）、`processor/ProcessorHDLTest.dig`（144 用例）与 9 个 `generic/*` 全通过，v0.31 `examples` **98/98**（带参考 lib）；`cargo test --workspace` 111 全过。
- 切片 5（`6fe1b2d`，2026-12-23）补齐第二批元件与初始化/错误细节后，`dig/test` 全量 216 个 `.dig` 与 Java v0.31 jar 基线对齐：180 个带测试文件退出码 180/180 一致（176 pass + 4 预期失败），36 个无测试文件 exit 均为 1（`no test cases given`）。关键修正：`fet/burn_Error.dig` 属于「init 期模型关闭但测试监听器未挂」→ 行比对报 `failed (33%)`、exit 1，区别于 init 后短路报 `failed due to an error` + `ErrorDetector` 二次计错 exit 2；`newRomManger/main.dig` 的 `/home/sula/.../rom_A.hex` 靠 `FileLocator` 回退到电路目录 basename 加载成功。`cargo test --workspace` 126 全过。

## 9. CLI `svg`/`stats`/`run` 对拍（2026-12-23，`a1da6f5`）

- 新增 `scripts/check_cli_commands.py` 与快照 `docs/parity/tools/m1_cli_commands_progress.json`（Java v0.31 vs Rust）。
- `stats` 在 v0.31 `examples` 189 个 `.dig` 上 **169 精确一致**、19 个未支持元件（Rust 200 / Java 0）、1 个两边同错误、**0 差异**，`-csv` 2/2；`run` 6/6（时钟错误/超时）；`svg` combinatorial 33/34（仅 `MultiplyTest.dig` 因未实现 Seven-Seg-Hex）、11 开关 × 3 电路 30/30。详见 `cli.md` §13 与 `PROJECT.md` §9.2。
- 测试向量相关基线（v0.31 `examples` 98/98 与 master `dig/test` 退出码 180/180）无回归。
