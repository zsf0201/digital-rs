# 从 Java 元件 jar 迁移到 WASM 插件（ABI 1）

> 适用版本：Digital-RS `digital-plugin-host` ABI 1（`plugin.toml` + `plugin.wasm`）。
> 对应偏差登记：[`DEVIATION-01`](../parity/parity-matrix.md#deviation-01java-元件-jar--wasm-插件-abi)（COMP-13 / EXT-06）。
> 官方示例插件源码：[`crates/digital-plugin-host/plugins/`](../../crates/digital-plugin-host/plugins)。

## 1. 为什么不能直接加载 Java jar

原版 Digital 通过 `JarComponentManager` 扫描 `jarPath` 下的 jar，用 `URLClassLoader` 加载实现 `CustomElement` / `Element` 的 Java 类。该机制与 JVM 同权限运行、无法卸载、也没有沙箱。Digital-RS 是原生 Rust 程序，**不再加载 Java jar**；自定义元件统一改为 WASM 插件：

- 插件是标准 `.wasm` 模块（`wasm32`，无隐式 WASI 导入），由 `wasmi` 在进程内沙箱执行；
- 插件目录包含 `plugin.toml`（清单）与 `plugin.wasm`（模块）；
- 宿主对每次调用施加 fuel 指令预算、墙钟超时与线性内存上限；
- 插件在设置 → 插件（`PluginRegistry`）中安装、启用/停用、卸载与热重载；
- 内置元件全部由 Rust 原生实现，不经过插件层。

现有 Java jar **不能直接加载**，需要按本文档改写为 ABI 1 插件。

## 2. 目录结构与最小示例

一个插件就是一个目录：

```text
my-plugin/
  plugin.toml   # 清单：名称、版本、作者、ABI 版本、能力声明
  plugin.wasm   # 编译后的 WASM 模块（ABI 1）
```

官方示例（`crates/digital-plugin-host/plugins/`）：

| 示例 | 目录 | 说明 |
|---|---|---|
| AND 门 | [`plugins/and_gate/`](../../crates/digital-plugin-host/plugins/and_gate) | 2 输入 1 输出组合逻辑 + VHDL/Verilog 模板 |
| 计数器 | [`plugins/counter/`](../../crates/digital-plugin-host/plugins/counter) | 8 位同步计数器（WASM 全局保存状态、上升沿计数、无 HDL 模板） |

构建官方示例（需要 `wat` 开发依赖，由 Cargo 自动提供）：

```text
cargo run -p digital-plugin-host --example build_plugins -- plugins-dist
```

输出 `plugins-dist/and-gate/{plugin.toml,plugin.wasm}` 与 `plugins-dist/counter/{plugin.toml,plugin.wasm}`，每个模块在写出前都会先在沙箱中加载校验。

## 3. `plugin.toml` 清单

```toml
[plugin]
name = "AND Gate"          # 必填；显示名，同时决定安装目录 id（slugify 后为 and-gate）
version = "1.0.0"          # 必填
author = "Digital-RS"      # 可选
description = "..."        # 可选
abi = 1                    # 必填；宿主只接受 ABI 1
capabilities = []          # 可选；声明需要的能力：filesystem / network / clock
```

- `abi` 与宿主不一致时加载失败并报 `plugin ABI mismatch: host expects ABI 1, plugin reports ABI N`。
- 能力声明目前是**声明式**的：ABI 1 不向插件暴露任何宿主导入（文件系统/网络/时钟），任何 `import` 都会在加载期被拒绝（`plugin import ... is not allowed by ABI 1`）。声明了能力但用户未授权时加载失败（`plugin requires capability ... which has not been granted`）。
- 清单解析错误会给出具体字段（`plugin.toml is missing required field ...` / `invalid plugin.toml field ...`）。

## 4. ABI 1 规范

### 4.1 必需导出

| 导出名 | 签名（WAT） | 作用 |
|---|---|---|
| `memory` | `(memory (export "memory") N)` | 线性内存；所有指针都是相对该内存的字节偏移 |
| `digital_abi_version` | `() -> i32` | 返回 `1` |
| `digital_alloc` | `(size: i32) -> i32` | 分配 `size` 字节，返回非零指针；宿主用它申请输入/输出/文本缓冲区 |
| `digital_pins` | `(ptr: i32, cap: i32) -> i32` | 把元件描述 JSON 写入 `ptr..ptr+cap`；返回写入字节数，缓冲区不足时返回 `-所需字节数` |
| `digital_eval` | `(in_ptr: i32, in_len: i32, out_ptr: i32, out_len: i32) -> i32` | 求值回调；返回 `0` 表示成功，非零为错误码 |

### 4.2 可选导出

| 导出名 | 签名（WAT） | 作用 |
|---|---|---|
| `digital_hdl_template` | `(kind: i32, ptr: i32, cap: i32) -> i32` | 返回 HDL 模板：`kind=0` 为 VHDL，`kind=1` 为 Verilog；返回写入字节数，`-1` 表示不支持该语言，`-2` 表示缓冲区不足 |

没有 `digital_hdl_template` 导出（或返回 `-1`）时，HDL 导出会报 `plugin does not provide an HDL template for this language`。

### 4.3 引脚描述 JSON（`digital_pins`）

```json
{
  "name": "AndGate",
  "description": "2-input AND gate (official example plugin)",
  "inputs":  [{"name": "a", "bits": 1}, {"name": "b", "bits": 1}],
  "outputs": [{"name": "y", "bits": 1}]
}
```

- `name` 非空且不超过 128 字符；总引脚数 1..=64；引脚名唯一且不超过 128 字符；位宽 1..=64。
- 输入/输出引脚顺序就是 `digital_eval` 中值的顺序。
- 引脚描述在每次实例化时都会重新读取，必须与加载时一致，否则报 `pin description changed between instantiations`。

### 4.4 求值调用约定（`digital_eval`）

- 宿主在 `in_ptr` 处写入 `in_len` 个小端 `u64`（每个输入引脚一个值，按引脚位宽掩码）；在 `out_ptr` 处清零 `out_len` 个小端 `u64`（每个输出引脚一个槽位）。
- 插件读取输入、计算后把每个输出值写入 `out_ptr + 8*i`，返回 `0`。
- 返回值非零 → 宿主报 `plugin evaluation failed with code N`。
- 插件实例在多次 `digital_eval` 之间保持线性内存与全局变量，可用于时序元件状态（见计数器示例）。
- 宿主每次调用重置 fuel 与墙钟截止时间；死循环/超时会被中止（`plugin execution timed out (fuel|epoch)`），内存超限报 `plugin exceeded memory limit ...`。在仿真模型中，插件错误不会终止整个模型：`PluginNode` 记录错误、输出置 0 并继续运行（SUP-10）。

### 4.5 HDL 模板（`digital_hdl_template`）

模板文本可包含 HGS 兼容的 `<? ... ?>` / `<?= ... ?>` 块，与内置元件的 HDL 模板同一套引擎。缓冲区上限为 64 KiB（宿主按 64 KiB 申请）；超出时返回 `-2` 或报 `HDL template of N bytes exceeds the 65536 byte buffer`。

## 5. Java 概念对照表

| Java（jar 元件） | WASM 插件 ABI 1 | 说明 |
|---|---|---|
| `CustomElement` / `Element` 类 | 一个 `.wasm` 模块（单插件单元件） | 一个插件只描述一个元件 |
| `ElementTypeDescription` 名称/描述 | `digital_pins` JSON 的 `name` / `description` | 元件名用于元件树与 `find_element` |
| `getInputDescription` / `getOutputDescriptions` | `digital_pins` JSON 的 `inputs` / `outputs` | 引脚名与位宽 |
| `ElementAttributes` 参数 | 暂不支持每实例参数（ABI 1） | 需要参数时生成多个插件或等待后续 ABI |
| `readInputs()` | `digital_eval` 读取 `in_ptr` | 输入值按小端 `u64` 传入 |
| `writeOutputs()` | `digital_eval` 写入 `out_ptr` | 输出值按小端 `u64` 写回 |
| 字段/静态状态 | WASM 全局变量或线性内存 | 实例之间隔离，每个 `PluginInstance` 独立 |
| `NodeException` / 异常 | 返回非零错误码或 trap | 宿主记录错误并置输出 0 |
| HDL 生成（`supportsHDL()`） | `digital_hdl_template(kind, ptr, cap)` | 返回 VHDL/Verilog 模板文本 |
| jar 扫描 / `jarPath` 设置 | `PluginRegistry` 安装目录 + 设置 → 插件 | 支持启用/停用/卸载/热重载 |
| JVM 全权限 | WASM 沙箱 + 能力声明 | 无隐式文件/网络/时钟访问 |

## 6. 示例 1：AND 门（含 HDL 模板）

Java 版本（概念）：

```java
public class AndGate extends Node implements Element {
    public static final ElementTypeDescription DESCRIPTION =
        new ElementTypeDescription(AndGate.class, "a", "b", "y");
    public AndGate(ElementAttributes attr) { super(true); }
    public void readInputs() { y.setValue(a.getValue() & b.getValue()); }
    public void writeOutputs() {}
}
```

WASM 版本（完整源码见 [`plugins/and_gate/plugin.wat`](../../crates/digital-plugin-host/plugins/and_gate/plugin.wat)）：

```wat
(module
  (memory (export "memory") 4)
  (global $heap (mut i32) (i32.const 32768))
  (data (i32.const 1024) "{\"name\":\"AndGate\",...}")
  (func (export "digital_abi_version") (result i32) (i32.const 1))
  (func (export "digital_alloc") (param $size i32) (result i32) ...)
  (func (export "digital_pins") (param $ptr i32) (param $cap i32) (result i32) ...)
  (func (export "digital_eval") (param $in i32) (param $in_len i32)
                                (param $out i32) (param $out_len i32) (result i32)
    (local $a i64) (local $b i64)
    (local.set $a (i64.load (local.get $in)))
    (local.set $b (i64.load (i32.add (local.get $in) (i32.const 8))))
    (i64.store (local.get $out)
      (i64.and (i64.and (local.get $a) (local.get $b)) (i64.const 1)))
    (i32.const 0))
  (func (export "digital_hdl_template") (param $kind i32) (param $ptr i32) (param $cap i32) (result i32)
    ;; kind=0 -> VHDL, kind=1 -> Verilog；缓冲区不足返回 -2，不支持返回 -1
    ...)
)
```

加载后：

- `digital_pins` 返回 `AndGate`，输入 `a`/`b`（1 位），输出 `y`（1 位）；
- `eval_once(&[1, 1]) == [1]`，其余组合为 `[0]`；
- `hdl_template(Vhdl)` 返回 `entity AndGate is ... y <= a and b; ...`；
- `hdl_template(Verilog)` 返回 `module AndGate (...) assign y = a & b; ...`。

## 7. 示例 2：计数器（状态 + 边沿检测）

完整源码见 [`plugins/counter/plugin.wat`](../../crates/digital-plugin-host/plugins/counter/plugin.wat)。要点：

- 引脚：输入 `clk`、`en`、`rst`（各 1 位），输出 `q`（8 位）；
- 用两个 WASM 全局变量保存状态：`$count`（当前计数值）与 `$last_clk`（上次时钟电平）；
- 在 `digital_eval` 中检测上升沿（`clk != 0 && last_clk == 0`）：
  - `rst != 0` → 清零；
  - 否则 `en != 0` → `count = (count + 1) & 0xFF`；
- 每次调用都更新 `last_clk` 并输出 `count`；
- 不导出 `digital_hdl_template`，因此 HDL 导出会报 `HdlUnsupported`（这是预期行为）。

在 `digital-core` 模型中，`PluginNode` 会在每个微步调用 `digital_eval`，因此计数器可以像内置触发器一样参与仿真（见 `tests/examples.rs::example_plugins_run_as_model_nodes`）。

## 8. 用 Rust 编写插件

ABI 1 只要求导出上述符号，不要求特定语言。用 Rust 时：

1. 目标设为 `wasm32-unknown-unknown`，**不要**链接 WASI（ABI 1 拒绝任何导入）；
2. 使用 `#[unsafe(no_mangle)] pub extern "C" fn ...` 导出函数（Rust 2024 需要 `unsafe(no_mangle)`）；
3. 自己管理一块静态缓冲区与 bump 分配器（`digital_alloc` 返回其地址），或使用 `static mut` 线性内存；
4. 引脚 JSON 与 HDL 模板可作为 `static` 字节数组放在内存中，`digital_pins`/`digital_hdl_template` 用 `copy_nonoverlapping` 拷出；
5. 构建：`cargo build --release --target wasm32-unknown-unknown`，把 `.wasm` 重命名为 `plugin.wasm` 并写 `plugin.toml`。

注意：`wasm32-unknown-unknown` 默认不引入 WASI 导入；若使用 `std` 且触发了 panic/格式化等可能引入导入的路径，加载期会报 `plugin import ... is not allowed by ABI 1`，此时应改用 `#![no_std]` 或避免相关代码。

## 9. 安装、测试与调试

宿主 API（`digital_plugin_host`）：

```rust
use digital_plugin_host::{PluginRegistry, RuntimeConfig, CapabilitySet};

let mut registry = PluginRegistry::open("plugins", RuntimeConfig::default());
let handle = registry.install_from_dir(
    std::path::Path::new("plugins-dist/and-gate"),
    CapabilitySet::new(),
)?;
assert_eq!(handle.eval_once(&[1, 1])?, vec![1]);
```

- 持久化目录结构：`<dir>/<id>/{plugin.toml,plugin.wasm,state.toml}`；`state.toml` 记录 `enabled` 与已授权能力。
- 热重载：`registry.reload(id)` 重新读取磁盘文件并原子替换模块；失败时保留旧版本。`replace_wasm(id, bytes)` 可直接替换模块。
- 在模型中使用：`PluginNode::new(&handle, input_signals, output_signals)`，再 `model.add_node(...)`。
- 常见错误与含义：

| 错误 | 含义 |
|---|---|
| `plugin ABI mismatch: host expects ABI 1, plugin reports ABI N` | `plugin.toml` 的 `abi` 或 `digital_abi_version` 不是 1 |
| `plugin is missing required export ...` | 缺少必需导出或 `memory` |
| `invalid pin description: ...` | `digital_pins` JSON 不合法或引脚超限 |
| `plugin execution timed out (fuel / epoch)` | 死循环或单次调用超时 |
| `plugin exceeded memory limit ...` | 线性内存超过上限（默认 64 MiB） |
| `plugin does not provide an HDL template for this language` | 未导出 `digital_hdl_template` 或返回 `-1` |
| `plugin import ... is not allowed by ABI 1` | 模块导入了宿主未提供的函数（如 WASI） |

## 10. 迁移检查清单

- [ ] 把 Java 元件的引脚定义写成 `digital_pins` JSON（名称、顺序、位宽与原来一致）。
- [ ] 把 `readInputs`/`writeOutputs` 的计算搬进 `digital_eval`，注意输入/输出都是小端 `u64`，输出按位宽掩码。
- [ ] 把实例字段/静态状态改为 WASM 全局变量或线性内存；确认多次 `digital_eval` 之间的状态语义与原元件一致。
- [ ] 若原元件支持 HDL 导出，实现 `digital_hdl_template` 并返回 VHDL/Verilog 模板（≤64 KiB）。
- [ ] 移除对 JVM API、文件系统、网络、时钟的依赖；ABI 1 不提供这些导入。
- [ ] 写 `plugin.toml`（`abi = 1`，按需声明 `capabilities`）。
- [ ] 用 `PluginRegistry::install_from_dir` 加载并跑真值表/时序测试；在 `PluginNode` 模型中验证仿真行为。
- [ ] 如需随包分发，用 `cargo run -p digital-plugin-host --example build_plugins` 生成 `plugin.wasm` 并放入插件目录。

## 11. 常见问题

**Q：能把现有 jar 直接放进插件目录吗？**
不能。ABI 1 只接受 `.wasm` 模块；jar 需要按本文档改写。

**Q：为什么插件不能读文件/联网/取系统时间？**
ABI 1 的沙箱不提供任何宿主导入，能力声明仅用于向用户披露与授权。需要这些能力的元件应拆分为宿主侧功能或等待后续 ABI 版本。

**Q：一个插件能包含多个元件吗？**
ABI 1 每个插件只描述一个元件（一个 `digital_pins`）。多个元件请拆成多个插件目录。

**Q：引脚位宽能超过 64 位吗？**
不能，ABI 1 单引脚位宽为 1..=64，值为 `u64`。

**Q：HDL 模板为什么有 64 KiB 限制？**
宿主为 `digital_hdl_template` 固定申请 64 KiB 缓冲区；更大的模板会被拒绝（返回 `-2` 或报错）。请精简模板或把大段内容放到 HGS 模板逻辑中生成。

**Q：插件崩溃/死循环会拖垮仿真吗？**
不会。宿主有 fuel、墙钟超时与内存上限；在 `PluginNode` 中错误会被记录到诊断日志、输出置 0，模型继续运行。
