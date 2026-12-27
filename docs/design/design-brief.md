# Digital-RS 设计简报 · Design Brief

> 版本 0.3（2026-12-25，全面转向 Apple / macOS 原生设计语言）· 适用基线 Digital master `eb04ae6` · 令牌单一来源 [`tokens.json`](tokens.json) · 方向稿 [`directions/index.html`](directions/index.html) · 原版缺陷研究与超越清单 [`surpass.md`](surpass.md)
>
> 本文档是主题、布局、组件、动效与交互的实现契约；GPUI 0.3 实现与 HTML 视觉稿共用同一套令牌，不允许在代码里另起颜色、间距或时长。

## 1. 概念：像 macOS 原生应用一样克制、精确

Digital 是一个**逻辑设计与仿真工作台**。用户在这里画原理图、看波形、调状态机、跑测试，一坐就是几小时。界面不扮演"数据大屏"，而是扮演一台**运行在 macOS 上的专业工具**——像 Keynote、Xcode、Logic 那样：安静、精确、每个控件都恰到好处。

- **系统色，不是品牌色**：现代四套主题直接采用 Apple 系统色（浅色 `#007AFF` / 深色 `#0A84FF`，背景 `#F5F5F7` / `#1C1C1E`，表面 `#FFFFFF` / `#242426`，文字 `#1D1D1F` / `#F5F5F7`）。经典四套保留原色板，但共用同一套 Apple 风格组件。
- **材质分层**：窗口底（`bg`）→ 侧栏/面板（`surface`，白色卡片 + 发丝线 + 极轻投影）→ 凸起控件（`raised`）→ 浮层（`overlay`，菜单/弹窗/命令面板，大圆角 + 柔和投影）。Frost 主题用 `windowTint` + `glass` 半透材质叠在系统亚克力上。
- **发丝线**：1px `line` 分隔面板与行；控件边框用 `line`（不再是高对比 `lineControl`），只有焦点环用 `accent`。
- **交通灯**：标题栏左侧红黄绿三圆点（`#FF5F57 / #FEBC2E / #28C840`），悬停显示 × − + 字形；菜单文字按钮紧随其后；文档标题居中 13px SEMIBOLD；右侧 ⌘ 命令面板、齿轮设置、主题 pop-up、语言 pop-up。
- **SF Symbols 风格图标**：`crates/digital-ui/src/icons.rs` 内置约 60 个 24×24、1.5px 描边、圆头线性 SVG（`magnifyingglass`、`gearshape`、`command`、`play.fill`、`square.and.arrow.down` 等），全部单色 `currentColor` 语义，由 `digital_ui::icon(name, size, color)` 渲染。
- **克制的动效**：弹簧悬停（`SPRING_SNAPPY` / `SPRING_SOFT`）、浮层 140–160ms 淡入上移、面板弹簧折叠、开关滑块弹簧位移；没有极光、没有渐变 Logo、没有呼吸灯。

明确不做（反 AI-slop 清单）：极光光晕、渐变文字/渐变 Logo、全玻璃拟态、成排胶囊标签、彩色 emoji 图标、Unicode 符号当图标、超过 2 级的投影、装饰性循环动画。

## 2. 八套主题（两族）

| 主题 | 气质 | 明暗 | `style` | `backdrop` | 强调色 | 典型场景 |
| --- | --- | --- | --- | --- | --- | --- |
| **清透·晨 Clear Light** `clear-light` | macOS 浅色：`#F5F5F7` 底 + 白色卡片 | 浅色 | `clear` | `opaque` | 系统蓝 `#007AFF` | 默认浅色 |
| **清透·夜 Clear Dark** `clear-dark` | macOS 深色：`#1C1C1E` 底 + `#242426` 卡片 | 深色 | `clear` | `opaque` | 亮蓝 `#0A84FF` | 默认深色 |
| **毛玻璃·昼 Frost Light** `frost-light` | 浅色 vibrancy：`windowTint` + `glass` 半透 | 浅色 | `frost` | `blurred` | 系统蓝 `#007AFF` | 想要桌面通透感 |
| **毛玻璃·夜 Frost Dark** `frost-dark` | 深色 vibrancy | 深色 | `frost` | `blurred` | 亮蓝 `#0A84FF` | 深色桌面 + 通透感 |
| **墨线 Inkline** `inkline` | 暖纸、浓墨、一方朱砂印 | 浅色 | `classic` | `opaque` | 朱砂 `#B83A24` | 打印/讲义、经典仪器感 |
| **石墨 Graphite** `graphite` | 中性炭黑、旧铜、无彩而温 | 深色 | `classic` | `opaque` | 旧铜 `#D68E58` | 与深色 IDE 并排 |
| **蓝图 Blueprint** `blueprint` | 晒图纸的浅青、蓝黑墨线 | 浅色 | `classic` | `opaque` | 晒图蓝 `#1565A8` | 教学投影、工程制图感 |
| **荧光 Phosphor** `phosphor` | 示波器荧光屏的深绿 | 深色 | `classic` | `opaque` | 荧绿 `#58E397` | 实验室暗环境 |

规则：

- 八套主题**等权**，每套都有完整的 `wireHi / wireLo / wireZ / wireX / bus / ok / warn / err / info` 信号色，以及 6 个材质令牌 `glass / glassStrong / glassBorder / glowA / glowB / windowTint`（现代族 `glowA/B` 透明，不再使用）。
- **现代族（Clear / Frost）为首次启动默认**：「跟随系统」解析为 清透·晨 / 清透·夜；经典族四套保留为「经典」分组。
- **清透 Clear**：窗口不透明 `bg`；面板 `surface` 白卡片 + `line` 发丝线 + `shadow_sm`；画布 `surface`；浮层 `overlay` + `shadow_lg`。
- **毛玻璃 Frost**：窗口 `WindowBackgroundAppearance::Blurred`；`ambient_backdrop` 叠 `windowTint`（0.82 alpha）；面板 `glass`（0.86 alpha）+ `glassBorder`；浮层 `glassStrong`（0.95 alpha）。
- **经典 Classic**：保持原版仪器风格——不透明面板、1px 细线分区、无阴影；`skin.rs` 的阴影函数返回空。
- 圆角：现代族 `xs4 / sm6 / md10 / lg14 / xl20`；经典族沿用 `xs4 / sm6 / md8 / lg12`。
- 主题在标题栏右侧 pop-up（色块 + 名称 + `chevron.up.chevron.down`）或 `Ctrl+K` 中即时切换，**260 ms 颜色过渡**，画布不重排；选择写入配置并在下次启动恢复。
- 画布底纹：点阵间距 20px（主格 100px 无点），蓝图网格 20px 细线 + 100px 主线；颜色用 `canvasGrid / canvasGridMajor`。
- 电源与信号语义：高电平永远用 `wireHi`，低电平 `wireLo`，高阻 `wireZ`，冲突/未知 `wireX`，总线 `bus`。颜色**从不单独承载信息**。

## 3. 令牌与工程落地

- **单一来源**：`docs/design/tokens.json` 保存主题色、字体、字号、字重、间距、圆角、动效、布局尺寸、z 序。
- **生成与校验**：`python scripts/gen_tokens.py` 生成 `docs/design/tokens.css` 并校验对比度（正文、次要文字 ≥ 4.5:1；强调色控件/大号文字 ≥ 3:1，符合 Apple HIG 控件标准；控件边框 ≥ 3:1）。`--check` 用于 CI 防止手改生成物。
- **命名**：JSON 用 camelCase（`lineStrong`），CSS 用 kebab-case（`--line-strong`）；Rust 侧字段用 snake_case（`line_strong`）。
- **GPUI 落地**：
  - `crates/digital-ui`：`tokens.rs`（`include_str!` 内嵌 `tokens.json`）、`theme.rs`（`Theme` GPUI `Global` + `ThemeTokens::lerp` 供 260ms 过渡）、`icons.rs`（SF Symbols 风格 SVG 表 + `icon()`）、`i18n.rs`（中英表）、`config.rs`（`%APPDATA%\Digital-RS\config.json` 原子写 + 损坏恢复）；`scripts/check_i18n.py` 门禁。
  - `crates/app/src/skin.rs`：唯一允许做透明度混合、阴影、弹簧与材质的模块——`ambient_backdrop`、`glass_panel`、`canvas_frame`、`glass_overlay`、`pill_group`、`shadow_sm/md/lg`、`hairline`、`focus_ring`、`traffic_red/yellow/green`、`SPRING_SNAPPY/SOFT`、`fade_slide_in/fade_in/spring_colors/spring_hover/spring_width/spring_left/pulse_dot/swatch`，以及 Liquid Glass 交互层 `selection_fill/selection_shadows/hover_fill/press_shadow/drag_shadow/glass_overlay_shadows/press_feedback`。
  - **Liquid Glass 交互令牌（2026-12-27）**：每套主题新增 `selection`（珍珠白/银白玻璃选中底）、`selectionStrong`（选中高光/手柄底）、`selectionBorder`（柔和银灰轮廓）、`selectionInk`（选中态文字）、`hoverGlass`（悬停玻璃提亮）、`focusRing`（柔和银色焦点环）、`pressedShade`（按压内阴影）、`dragShadow`（拖动/浮层阴影）；`focus` 令牌改为银色系（不再用蓝色焦点环）。
  - **背景层（2026-12-27 修正）**：`ambient_backdrop` 不再绘制蓝/橙/紫彩色环境光斑（会透过半透明面板形成黄色/蓝色色块），只保留窗口底色 + 一层极淡的中性顶部高光；`ambientA/B/C` 令牌保留但不再使用。
  - 颜色统一封装为 `Rgba`/`Hsla`；**禁止**在视图代码中出现裸十六进制颜色（`skin.rs` 的交通灯三色除外）。
  - 图标：`digital_ui::icon(name, size, color)` 渲染 24×24 线性 SVG，单色 `currentColor` 语义，1.5px 描边、圆头。

## 4. 版式与窗口骨架

基准窗口 **1440×900**（最小 1120×720），125%/150%/200% 缩放下按逻辑像素布局，面板宽度不随缩放变化。

| 区域 | 尺寸 | 说明 |
| --- | --- | --- |
| 标题栏 | 高 38 | 左：交通灯 + 菜单（文件/编辑/视图/仿真/工具/帮助）；中：文档标题 13px SEMIBOLD；右：⌘ 命令面板、齿轮设置、主题 pop-up、语言 pop-up |
| 文档标签栏 | 高 32 | 一个 `.dig` 一个标签；激活标签白底圆角 + `shadow_sm`；未保存显示 `accent` 圆点；`xmark` 图标关闭 |
| 工具栏 | 高 44 | 左：新建/打开/保存、撤销/重做、选择/连线/旋转；中：视图模式分段控件（原理图/波形/测试，保留图标 + 文字）；右：运行/停止/单步/复位 + 缩放 icon_button + 适应 + 测试/数据表/真值表/数据图/演示/元件树。除视图段外全部为 36×36 纯图标按钮（无文字标签），悬停 350ms 显示玻璃 tooltip（`TooltipLabel`，`raised` 底 + `hover` 边 + `shadow_sm`）；运行中运行按钮保持 Primary 高亮 + 脉冲绿点，tooltip 显示「运行中」 |
| 左侧面板 | 宽 240 | 元件库（原理图/波形/测试视图）或状态机列表；可折叠；搜索框 Apple 样式 |
| 右侧检查器 | 宽 280 | 随选择变化：元件属性、信号属性、状态机属性、测试套件选项；可折叠 |
| 中央画布 / 视图 | 自适应 | 原理图：点阵/网格 + 图纸标签（左上）+ 缩放角标（右下）；波形、测试、状态机为整幅中央视图 |
| 状态栏 | 高 24 | 纯文本 + "·" 分隔：左：状态点 + 就绪/仿真状态、元件/导线计数；右：主题、语言 |

- **视图模式**：`[原理图 | 波形 | 测试]` 是同一文档的三种完整中央视图（不是底部抽屉），切换时左侧面板与右侧检查器上下文同步变化。状态机文档用 `[状态机 | HDL 代码]`。
- **行与控件**：列表行高 28，输入/按钮高 28，面板头 32；小按钮 24 仅用于面板内次级操作。内边距 4/8/12/16 四档。
- **面板折叠**：宽度 < 1200 时优先自动收起左侧面板；两侧面板折叠后，对应开关留在状态栏右端与"视图"菜单。中央视图最小宽度 560。
- **命令面板**：`Ctrl+K`（macOS `⌘K`）在距顶 92px 处打开，宽 580，Spotlight 风格：48px 搜索行（`magnifyingglass` 图标 + 无边框输入 + Esc 键帽）、分组（元件 / 命令 / 最近文件）、选中行 `accent` 底 + `accentInk` 字、`↑↓` 选择、`Enter` 执行、`Esc` 关闭；打开时 160ms 淡入 + 10px 上移。
- **设置**：`Ctrl+,` 或齿轮图标打开 macOS System Settings 风格面板：主题卡片（8 张，迷你预览 + 名称 + 选中圆点）、跟随系统行、Apple 开关（38×22，白圆点 18px，开 `accent` / 关 `ink` 16%）、语言分段控件、关于说明。
- **快捷键 / 关于**：帮助菜单打开；快捷键列表标签左、键帽右；关于为居中面板（64px 圆角图标 + 名称 + 副标题 + 版本 + 说明 + 主按钮）。
- **Toast**：右下角，状态栏上方 12px，macOS 通知横幅风格：`glassStrong` 底 + `glassBorder` + `shadow_lg`，左侧 16px 状态图标（`checkmark.circle` / `exclamationmark.triangle` / `info.circle` / `xmark.octagon`），可带一个 `accent` 文字动作。

## 5. 字体与排版

| 角色 | 字体栈 | 用途 |
| --- | --- | --- |
| 界面 UI | Inter → Noto Sans SC → Microsoft YaHei UI → Segoe UI（Inter / Noto Sans SC 随包内置，SIL OFL 1.1） | 菜单、按钮、面板、正文 |
| 展示 Display | Inter → Noto Sans SC → Microsoft YaHei UI → Segoe UI | 字标、大读数、关于图标字；不用于正文 |
| 等宽 Mono | Cascadia Mono → Cascadia Code → Consolas → SF Mono → JetBrains Mono | 标识（U1、QA、74HC161）、数值（31.5 ns、100 MHz）、代码、快捷键帽、终端 |

- 字号阶梯：12 / 13 / 15 / 20 / 28 / 40 px；**正文最小 12px**，任何文字不得小于 12px（含图内标注、状态栏、快捷键帽）。字重只用 400 / 500 / 600。
- 行高：紧凑 1.2（大数字、标题）、舒适 1.35（面板标题）、正文 1.5；展示字号字距 -0.02em，正文 0。
- 数值（频率、周期、电压、坐标、计数）一律 `font-variant-numeric: tabular-nums`，实时仿真时宽度不抖动。
- 原理图内文字：元件名 13px/600，引脚名 12px/500，网络标签 12px，位号（U1）12px/600 用等宽；缩放 < 60% 时引脚名隐藏，< 40% 时只保留元件轮廓与位号。
- 中文优先：所有界面文案先写中文，再提供英文；不硬编码在视图里，见 §10。

## 6. 颜色使用规则

- **表面层级**：`bg`（窗口底）→ `surface`（面板、卡片）→ `raised`（输入框、按钮、行内凸起）→ `overlay`（菜单、命令面板、Toast、弹窗）。深色主题同样遵循由深到浅的四级。
- **线条**：`line` 用于面板分隔、行分隔、控件边框；`lineStrong` 用于分组边界与悬停边框；`lineControl` 保留给经典主题的高对比控件边框。
- **文字**：`ink` 正文与标题；`ink2` 次要信息（标签、表头、单位）；`ink3` 辅助说明、占位符、禁用文字以外的最弱层级。占位符用 `ink3`，禁用控件用 `ink3` + 40% 透明度且不响应指针。
- **强调色**：`accent` 只用于主按钮（运行/确定/关闭等主动作）、波形光标、连线预览与吸附环等瞬时工具提示；`accentInk` 是强调色上的文字色。**选中态不再使用蓝色底**：工具、视图段、元件库行、菜单项、设置页标签/主题卡片/字号胶囊、命令面板行、检查器状态开关统一使用 `selection` 珍珠玻璃底 + `selectionBorder` 银灰轮廓 + `selectionInk` 文字 + `selection_shadows` 轻浮阴影；悬停用 `hoverGlass` 轻微提亮；焦点用 `focusRing` 银色柔光；按压用 `pressedShade` 内阴影 + 轻微透明度。**不能**把强调色用在普通正文、普通图标或状态成功的语义上（成功用 `ok`）。
- **状态色**：`ok / warn / err / info` 只用于状态，不用于装饰；必须与图标或文字成对出现。测试列表里失败行同时有红色 × 图标与"失败"文案。
- **画布元件符号**：对照原版 `ShapeFactory` 补齐专用形状——Relay/RelayDT（线圈 + 触点）、NFET/PFET/FGNFET/FGPFET（栅极/沟道/箭头）、Diode/DiodeForward/DiodeBackward、Fuse、PullUp/PullDown、Probe（无框，仅标签 + 值）、PinControl、Multiplexer/Demultiplexer/Decoder（梯形）、Splitter/BusSplitter（竖条 + 端口名）、Driver/DriverInvSel（三角缓冲）、Break、Delay、SwitchDT、TransGate、BitSelector、Button/ButtonLED、LightBulb、RGBLED、PolarityAwareLED、Reset、Ground、VDD、NotConnected、ScopeTrigger、AsyncSeq、DipSwitch；通用元件（RS_FF/D_FF/JK_FF/Monoflop/Counter/Register/RAM/EEPROM/子电路等，原版同样为 `GenericShape`）改为原版版式：引脚名在框内（输入左对齐、输出右对齐、时钟三角、反相气泡）、短名在框下方（`RS`/`D`/`JK`/`Mono`/`Reg`/`RAM`/`Counter` 等）、Label 在框上方。
- **画布**：原理图线条 1.6px，总线 3.2px，连接点半径 2.7px；选中元件为柔和银灰外晕（`selectionBorder` 16% 填充 + 35% 描边，外扩 4px）+ 2px 银灰轮廓 + 四角 7×7 珍珠手柄（`selectionStrong` 底 + `selectionBorder` 边），不改变元件填充；选中导线为 6px 银灰光晕 + 2.2px 银灰芯线；悬停为 5px 半透明光晕 + 2px 芯线；框选为 14% 银灰填充 + 银灰描边；拖动元件下方绘制 `dragShadow` 柔和投影；拖放预览/吸管高亮使用银灰轮廓。LED/七段笔段点亮使用 `wireHi` 或 `wireX/wireZ` 对应颜色，不加辉光。

## 7. 组件状态（Apple 控件）

| 组件 | 默认 | 悬停 | 按下 | 焦点 | 选中 / 激活 | 禁用 | 错误 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 主按钮 | `accent` 底 + `accentInk` 字，高 28，圆角 6，MEDIUM，`shadow_sm` | 叠加 14% 提亮 | 内阴影 `pressedShade` + 透明度 0.90 | 银色 `focusRing` 环 + 柔光 | — | 40% 透明，无指针 | — |
| 次要按钮 | 玻璃底 + `glassBorder` 边 + `ink` 字，圆角 6，`shadow_sm` | `hoverGlass` 提亮 + 边缘高光 | 内阴影 + 透明度 0.90 | 同上 | 选中：`selection` 珍珠玻璃底 + `selectionBorder` 边 + `selectionInk` 字 + `selection_shadows` | 同上 | — |
| 幽灵/图标按钮 | 无底无边，`ink2` 图标/文字，圆角 6 | `hoverGlass` 底 | 内阴影 + 透明度 0.90 | 同上 | 选中：珍珠玻璃底 + 银灰轮廓 + `selectionInk` | 同上 | — |
| 文本框 | 玻璃底 + `glassBorder` 边，高 28，圆角 6，13px | 边框 `glassRim` | — | 边框 `focusRing` + 银色柔光（无蓝色外发光） | 选区 `accent` 22% alpha，光标 2px `accent` | `surface` 底 + `ink3` | 边框 `err`，下方 12px 错误文案 |
| 分段控件 | 玻璃轨道，圆角 22，内边距 2 | 段 `hoverGlass` | 内阴影 | 整组银色焦点环 | 选中段 `selection` 底 + `selectionBorder` 边 + `selection_shadows` + SEMIBOLD + 图标 | 40% | — |
| 开关 | 轨道 38×22，玻璃/`ink` 16% alpha，白圆点 18px + 轻投影 | 轨道提亮 | 轨道内阴影 | 银色焦点环 | 开：轨道 `accent`，圆点 `accentInk`，弹簧位移 | 40% | — |
| 复选框 | 14×14，玻璃底 + `glassBorder` 边 | 边框 `lineStrong` | — | 银色焦点环 | 勾选 `accent` 底 + `accentInk` 勾 | 40% | — |
| 列表行 | 高 28，`ink`，圆角 6 | `hoverGlass` 底 | 内阴影 | 行内银色焦点环 | `selection` 珍珠玻璃底 + `selectionBorder` 边 + `selectionInk` 字 + `selection_shadows` | `ink3` + 40% | — |
| 标签页 | 高 32，`ink2`，圆角 6 | `hoverGlass` 底 | 内阴影 | 银色焦点环 | `selection` 底 + `selectionInk` 字 + 顶部细指示线；未保存为 `accent` 圆点 | — | — |
| 菜单项 | 高 24，圆角 5，`ink`，快捷键右对齐 `ink3` | `selection` 珍珠玻璃底 + `selectionBorder` 边 + `selectionInk` 字（不再整行蓝底） | 内阴影 | — | — | `ink3` + 40% | — |
| 工具栏图标按钮 | 36×36 纯图标（16px），圆角 `radii.xl`，无文字 | `hoverGlass` 底 + 图标 `ink` | 内阴影 + 透明度 0.90 | 银色焦点环 | 当前工具/开关：`selection` 珍珠玻璃底 + `selectionBorder` 边 + `selectionInk` 图标 | 32% 透明，无指针 | — |

- 快捷键帽（kbd）：高 18，圆角 4，`ink` 6% 底 + `ink` 10% 边，等宽 11px，`ink2`；只出现在命令面板、提示与菜单右侧，不进入工具栏正文。
- 数据表（状态机输出表）：表头 12px `ink2`，行高 26，数字列等宽居中；`1` 用 `accent` + 600，`0` 用 `ink3`。
- 滚动条：8px 宽，滑块 `lineStrong`，悬停 `lineControl`，轨道透明；不自动隐藏，不在画布上出现。

## 8. 动效规范

所有时长与缓动取自 `tokens.json.motion`；GPUI 侧用 `with_animation` / `with_spring` 实现，状态保存在视图结构体中。

| 令牌 | 时长 | 缓动 | 用在哪 | 具体变化 |
| --- | --- | --- | --- | --- |
| `durInstant` | 80 ms | linear | 按钮/开关/复选按下、开关滑块 | 颜色叠加、透明度 0.82；反馈必须跟手 |
| `durFast` | 120 ms | `easeEnter` (0,0,0,1) | 菜单/下拉/提示/命令面板进入 | 不透明度 0→1 + 上移 4px；退出 90 ms `easeExit` |
| `durBase` | 180 ms | `easeStandard` (0.2,0,0,1) | 面板折叠/展开、检查器内容切换、Toast、标签激活条 | 宽度/平移或淡入淡出 |
| `durSlow` | 260 ms | `easeStandard` | 主题切换 | 所有颜色令牌线性插值；不缩放、不闪白 |
| `durDeliberate` | 360 ms | `easeStandard` | "适配窗口"相机、状态机自动布局、大纲展开 | 相机平移/缩放；用户一操作立即中止 |

### 8.1 皮肤动效（落地于 `crates/app/src/skin.rs`）

| 场景 | 实现 | 参数 |
| --- | --- | --- |
| 按钮 / 菜单项 / 列表行 / 主题卡片 / 标签 / 窗口按钮悬停 | `skin::spring_hover`（`with_spring` 同时插值底色、边框、文字三色） | `SPRING_SNAPPY = (520, 38, 1.0)` |
| 按下反馈 | `.active()` 透明度 0.82 + 底色加深 | 即时 |
| 菜单 / 主题下拉 / 命令面板 / 设置 / 快捷键 / 关于 进入 | `skin::fade_slide_in`（面板）+ `skin::fade_in`（遮罩） | 140–160 ms `ease_out_quint`，上移 6–10 px |
| 左右面板折叠 / 展开 | `skin::spring_width` | `SPRING_SOFT = (280, 28, 1.0)` |
| 设置开关滑块 | `skin::spring_left` | `SPRING_SNAPPY` |
| 运行状态指示 | `skin::pulse_dot` | 1400 ms 循环，透明度 0.35↔1.0 |
| Toast 进入 | `with_animation` 淡入 + 上移 | 220 ms `ease_out_quint`，10 px |
| 主题切换 | 既有 `ThemeFade` 260 ms 颜色插值 + 窗口 backdrop 切换 | 不变 |

约束：

- **只动 `transform` 与 `opacity` 等效的属性**；GPUI 中避免每帧触发布局重算（相机变换在绘制阶段做）。
- 波形游标、缩放拖拽、连线跟随指针为 1:1 实时（无缓动）；游标吸附到边沿时 80ms 小过渡。
- **减少动效**：读取平台设置（Windows `SPI_GETCLIENTAREAANIMATION`、macOS `NSWorkspaceAccessibilityDisplayShouldReduceMotion`、Linux `gtk-enable-animations`），开启后所有时长归零；应用内不提供单独开关（跟随系统）。
- 过场不做整页转场；应用启动直接显示上次会话，无 Splash 动画。

## 9. GPUI 视图结构

```
RootView (theme: Theme, app: AppState)
├─ TitleBar            traffic lights · menus · doc title · ⌘ · gear · theme pop-up · language pop-up
├─ TabBar              document tabs + add
├─ Toolbar             file/edit · tools · view seg · sim transport · zoom
├─ Workspace (flex row)
│  ├─ LeftPanel       (240, collapsible)  Library | FsmList
│  ├─ CenterView      (flex-1)            Schematic | Waveform | Tests | FsmGraph | HdlCode
│  ├─ RightPanel      (280, collapsible)  Inspector (context by selection/view)
│  └─ Canvas overlays sheet label · zoom chip
├─ StatusBar
└─ OverlayLayer (deferred)  menus · dropdowns · command palette · dialogs · toasts · tooltips
```

- 所有面板使用同构 `<section title meta>` 头部；每个面板内容区独立滚动，窗口整体不滚动。
- 视图模式与选择由 `AppState` 统一管理；工具栏、菜单、快捷键、命令面板都只调用同一组 `Action`，不复制逻辑（完整快捷键映射见 `docs/parity/shortcuts.md`）。
- 键盘焦点：Tab 顺序 = 标题栏 → 标签栏 → 工具栏 → 左面板 → 中央视图 → 右侧检查器 → 状态栏；每个可交互元素有明确焦点环；`Esc` 逐层关闭浮层；焦点进入模态时被捕获，关闭后归还触发元素。
- 输入法（IME）：所有文本输入走同一个 `TextInput` 组件（Apple 样式：`raised` 底 + `line` 边 + 焦点环；命令面板内 `set_frameless(true)` 无边框）：支持组合预览（组合串以 `accent` 下划线显示）、提交、取消；组合期间不触发任何单键快捷键。
- 指针：画布上工具切换用 `Space` 临时手型（与 Digital 一致）、`Esc` 取消当前连线/框选；右键上下文菜单与命令面板共用 Action 描述表。

## 10. 国际化、插件与新增界面

- **国际化**：中文为源语言，英文同步维护；字符串表在 `crates/digital-ui/src/i18n.rs`，`scripts/check_i18n.py` 扫描 `crates/app/src` 非测试代码中的裸 CJK 并校验键完整性。禁止在视图里硬编码中文或英文字符串。
- **设置对话框**（`Ctrl+,`）：主题卡片（现代 4 + 经典 4）、跟随系统、显示网格、减少动效、语言分段控件、关于说明。
- **WASM 插件管理器**（`工具 → 插件管理器`，替代原版 Java 组件 jar 拖放加载）：
  - 列表：插件名、版本、作者、ABI 版本徽标（如 `ABI 1`）、提供的元件/功能数量、启用开关；不兼容 ABI 的行显示 `warn` 标签与迁移提示。
  - 安装：选择 `.wasm` 文件（或包含清单的 `.zip`）；安装前展示权限/能力声明；安装到用户配置目录 `plugins/`，支持卸载与"在文件夹中显示"。
  - 安全模型：沙箱执行、无文件/网络系统调用，宿主只暴露 ABI 1 的元件接口；加载失败或陷阱导致仿真停止时，状态栏显示 `err` 并可回到上一个正常时刻。
  - 内置元件库不经过插件层；插件元件在左侧元件库"自定义 (WASM)"分类下带插件小图标。
- **帮助菜单**：快捷键一览（`Ctrl+/` 呼出浮层按当前上下文列出）、关于（版本、许可证 GPL-3.0、第三方声明、原始 Digital 致谢）。

## 11. 可访问性与质量门槛

- 文本对比度：正文/标题 ≥ 4.5:1，大号展示与强调色控件 ≥ 3:1，控件边界 ≥ 3:1（`gen_tokens.py` 已校验）。
- 不依赖颜色：运行/暂停/通过/失败/警告均同时有形状或文字；信号值在行尾有 `0/1/Z/X` 数字徽标。
- 全键盘可达；焦点环永不移除，只改变样式；禁用元素不可聚焦。
- 所有可点击目标 ≥ 24×24（图标按钮 28×28，文字按钮高 28）；列表行整行可点。
- 200% 系统缩放时布局不重叠；面板可折叠保证 1120×720 可用；不出现横向滚动条。
- 动效遵守系统"减少动态效果"；无自动播放装饰动画。
- 字体缺省回退链覆盖 Windows/macOS/Linux 常见中文字体；不打包商业字体：随包内置的开源字体为 Inter（Latin）与 Noto Sans SC（中文子集，GB2312 + UI 符号），均为 SIL OFL 1.1，许可文本见 `crates/app/assets/fonts/OFL-*.txt` 与 `NOTICE`；等宽字体仍用系统 Cascadia Mono / Consolas。

## 12. 视觉稿与真机截图

- 方向稿：`docs/design/directions/index.html`（A 纸墨 / B 中性灰+信号橙 / C 原生 macOS，用户选定 C 方向并进一步要求 Apple HIG 细节）。
- 真机截图（Apple 风格落地后）：`E:/digital-rs-theme-target/apple_{clear_light,clear_dark,frost_light,frost_dark,palette,settings,shortcuts,about,menu}.png`。
- 经典四套 HTML 视觉稿仍保留在 `docs/design/mockups/`（`scripts/render-mockups.ps1` 重新出图）。

## 13. 待确认与后续

1. 应用正式名称与包名（影响标题栏字标、安装器、仓库名）；当前以 `Digital-RS` 占位。
2. 是否需要在四套主题之外再加高对比度主题（M4 可选项），以及是否提供"紧凑密度"（行高 24）——当前不做，避免超出令牌体系。
3. 波形/测试/FSM 视图的视觉稿已覆盖主要状态；HDL 编辑器、插件管理器、导入向导的详细视觉稿在进入对应里程碑前补充（沿用本简报令牌与版式）。
4. 视觉稿中所有数据（`count4.dig`、`traffic_fsm.dig`、`count4_tb.dig`）仅为设计示例；M1 起用真实 `.dig` 文件与真实仿真结果替换。
5. 超越清单（[`surpass.md`](surpass.md)，2026-12-22）：原版实现缺陷的体验/性能/可靠性超越目标 SUP-01…18 与待确认项 D-01…D-04。其中与本简报直接相关的设计承诺——波形双光标/事件表/主题化图表（SUP-05）、离线帮助搜索与 `F1` 上下文帮助（SUP-12）、运行时语言切换与 zh 完整翻译（SUP-13）、标签页/会话恢复/命令面板/查找替换/手动更新检查（SUP-16）、全键盘可达与 IME 正确（SUP-17）、配置/恢复面板的可见错误提示（SUP-07/08）——在 M1/M2 落地时与本文档同等约束。
