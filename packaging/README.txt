Digital RS {{VERSION}}（Windows x64 测试版）
=====================================

Digital RS 是用 Rust + GPUI 原生重写的 Digital 逻辑电路设计与仿真器（GPL-3.0）。
当前为 M1 阶段的测试版本：无头仿真内核、.dig 读写、CLI 与原理图编辑器主链路已可用，
完整功能仍在按里程碑推进中。

快速开始
--------
1. 双击 digital-rs.exe 启动原理图编辑器。
2. 用 文件 → 打开（Ctrl+O）打开 examples 目录下的示例，例如：
   examples\combinatorial\FullAdder.dig
   examples\sequential\Counter.dig
3. 左侧面板是元件库（内置元件 + lib 目录中的库电路），可搜索并点击放置。
4. 画布：滚轮缩放，右键/中键拖动平移，F1 适应窗口；空格启动/停止仿真。
5. 标题栏右侧可切换主题（清透晨/夜、毛玻璃昼/夜、墨线、石墨、蓝图、荧光）。
6. Ctrl+K 打开命令面板，Ctrl+, 打开设置。

命令行（无界面）
----------------
digital-rs.exe CLI test -circ <文件.dig> [-verbose]
digital-rs.exe CLI svg  -dig <文件.dig> [-svg <输出.svg>] [-ieee]
digital-rs.exe CLI stats -dig <文件.dig> [-csv <输出.csv>]
digital-rs.exe CLI run  -dig <文件.dig>

示例电路与元件库
----------------
- examples\  随包示例电路（来自 Digital v0.31，GPL-3.0）
- lib\       随包元件库电路（74xx、存储器等，来自 Digital v0.31，GPL-3.0）
若安装包未附带 examples/lib，可从 Digital 项目获取后放到 digital-rs.exe 同目录。

配置与数据位置
--------------
- 配置：%APPDATA%\Digital-RS\config.json（纯 JSON，不写注册表）
- 损坏的配置会备份为 config.json.corrupt-<时间戳> 并使用默认值启动。
- 远程控制（默认关闭）：设置中开启后监听本机 TCP 41114 端口。

已知限制（测试版）
------------------
- 波形视图、测试视图、FSM、分析综合、HDL 导出、插件等仍在开发中。
- 部分元件尚未实现（如 Div、BarrelShifter、七段数码管、VGA、Keyboard 等）。
- 若打开示例时提示缺少子电路，请确认 lib 目录与 digital-rs.exe 位于同一目录。

许可
----
GPL-3.0-or-later。详见 LICENSE 与 NOTICE。
本项目基于 Helmut Neemann 的 Digital（GPL-3.0）。
