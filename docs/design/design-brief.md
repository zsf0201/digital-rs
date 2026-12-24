# Digital-RS 设计简报 · Design Brief

> 版本 0.2（2026-12-24，新增现代「清透 / 毛玻璃」两族主题与交互动效规范）· 适用基线 Digital master `d4f2825` · 令牌单一来源 [`tokens.json`](tokens.json) · 视觉稿 [`mockups/shots/`](mockups/shots/) · 原版缺陷研究与超越清单 [`surpass.md`](surpass.md)
>
> 本文档是主题、布局、组件、动效与交互的实现契约；GPUI 0.3 实现与 HTML 视觉稿共用同一套令牌，不允许在代码里另起颜色、间距或时长。

## 1. 概念：仪器，而不是仪表盘

Digital 是一个**逻辑设计与仿真工作台**。用户在这里画原理图、看波形、调状态机、跑测试，一坐就是几小时。所以界面不扮演"数据大屏"，而是扮演**实验台上的一排仪器**：

- **纸与尺**：墨线像一张暖色绘图纸，蓝图像晒图纸，石墨与荧光像示波器面板。画布是主角，面板是夹具。
- **平、薄、准**：不透明面板 + 1px 细线分区；圆角只到 8px；投影只出现在浮层（菜单、面板、命令面板、Toast）。
- **一种强调色**：每套主题只有一个强调色，只给"当前焦点 / 主操作 / 运行状态"。其余层级靠墨色深浅与留白表达。
- **等宽只给数据**：标识符（`U1`、`74HC161`）、数值（`31.5 ns`）、代码、终端用等宽字体；界面文字一律无衬线。数值启用等宽数字（tabular numerals），仿真读数不跳动。
- **克制的动效**：动效只做三件事——确认操作、指明来源、保持空间连续。没有装饰性循环动画、没有发光呼吸灯、没有弹跳。

明确不做（反 AI-slop 清单）：渐变文字、无意义 KPI 卡片墙、成排胶囊标签、彩色 emoji 图标、超过 2 级的投影、全屏入场动画。

> **2026-12-24 方向修订**：用户明确要求重做 UI，同时提供「清透通透有质感」与「苹果毛玻璃」两套现代风格，并为按钮、菜单等补齐交互动画。因此玻璃拟态、柔和光晕与弹簧动效不再被禁止，而是**限定在现代族主题（Clear / Frost）**中作为一等视觉语言；经典族四套主题（墨线 / 石墨 / 蓝图 / 荧光）保持上面的「仪器」风格不变。两族共用同一套令牌与组件，由 `ThemeStyle`（`classic / clear / frost`）与 `WindowBackdrop`（`opaque / blurred`）驱动。

## 2. 八套主题（两族）

| 主题 | 气质 | 明暗 | `style` | `backdrop` | 强调色 | 典型场景 |
| --- | --- | --- | --- | --- | --- | --- |
| **清透·晨 Clear Light** `clear-light` | 晨雾浅蓝灰底、极光光晕、通透玻璃面板 | 浅色 | `clear` | `opaque` | 天青 `#0A6CE0` | 默认浅色；白天、长时间使用 |
| **清透·夜 Clear Dark** `clear-dark` | 深蓝夜空、冷色光晕、半透明深色玻璃 | 深色 | `clear` | `opaque` | 亮蓝 `#4DA3FF` | 默认深色；夜间 |
| **毛玻璃·昼 Frost Light** `frost-light` | 苹果式亚克力：桌面模糊透出 + 白色磨砂玻璃 | 浅色 | `frost` | `blurred` | 系统蓝 `#0A6CE0` | 想要桌面通透感、演示 |
| **毛玻璃·夜 Frost Dark** `frost-dark` | 深色亚克力 + 暗色磨砂玻璃 | 深色 | `frost` | `blurred` | 亮蓝 `#4DA3FF` | 深色桌面 + 通透感 |
| **墨线 Inkline** `inkline` | 暖纸、浓墨、一方朱砂印 | 浅色 | `classic` | `opaque` | 朱砂 `#B83A24` | 打印/讲义、经典仪器感 |
| **石墨 Graphite** `graphite` | 中性炭黑、旧铜、无彩而温 | 深色 | `classic` | `opaque` | 旧铜 `#D68E58` | 与深色 IDE 并排 |
| **蓝图 Blueprint** `blueprint` | 晒图纸的浅青、蓝黑墨线、刻度网格 | 浅色 | `classic` | `opaque` | 晒图蓝 `#1565A8` | 教学投影、工程制图感 |
| **荧光 Phosphor** `phosphor` | 示波器荧光屏的深绿、柔和的磷光、一点琥珀 | 深色 | `classic` | `opaque` | 荧绿 `#58E397` | 实验室暗环境、看波形 |

规则：

- 八套主题**等权**，每套都有完整的 `wireHi / wireLo / wireZ / wireX / bus / ok / warn / err / info` 信号色，以及 6 个玻璃令牌 `glass / glassStrong / glassBorder / glowA / glowB / windowTint`。
- **现代族（Clear / Frost）为首次启动默认**：「跟随系统」解析为 清透·晨（浅色系统）/ 清透·夜（深色系统）；经典族四套保留为「经典」分组。
- **清透 Clear**：窗口背景不透明，`ambient_backdrop` 绘制 `bg → bg+glowB` 的柔和渐变与三层同心圆光晕；面板/工具栏/状态栏为 `glass`（0.72 alpha）+ `glassBorder` + 柔和阴影；画布底色 `windowTint`（0.92 alpha）。
- **毛玻璃 Frost**：窗口背景设为 `WindowBackgroundAppearance::Blurred`（Windows 亚克力 / macOS 模糊），`ambient_backdrop` 只叠 `windowTint`（0.42 alpha）与光晕；面板 `glass`（0.55 alpha）、浮层 `glassStrong`（0.78 alpha），画布底色 `windowTint` 让桌面模糊透出。
- **经典 Classic**：保持原版仪器风格——不透明面板、1px 细线分区、无阴影；玻璃令牌退化为不透明色，`skin.rs` 的阴影函数返回空。
- 圆角：现代族 `xs4 / sm6 / md10 / lg14 / xl20`；经典族沿用 `xs4 / sm6 / md8 / lg12`。
- 主题在标题栏右侧主题切换器（三色色块 + 名称 + ▾）或 `Ctrl+K` 中即时切换，**260 ms 颜色过渡**，画布不重排；选择写入配置并在下次启动恢复。
- 画布底纹：点阵间距 20px（主格 100px 无点），蓝图网格 20px 细线 + 100px 主线；颜色用 `canvasGrid / canvasGridMajor`。
- 电源与信号语义：高电平永远用 `wireHi`，低电平 `wireLo`，高阻 `wireZ`，冲突/未知 `wireX`，总线 `bus`。颜色**从不单独承载信息**。

## 3. 令牌与工程落地

- **单一来源**：`docs/design/tokens.json` 保存主题色、字体、字号、字重、间距、圆角、动效、布局尺寸、z 序。
- **生成与校验**：`python scripts/gen_tokens.py` 生成 `docs/design/tokens.css` 并校验对比度（正文、次要文字、强调色上的文字 ≥ 4.5:1；控件边框 ≥ 3:1）。`--check` 用于 CI 防止手改生成物。当前四套主题全部通过。
- **命名**：JSON 用 camelCase（`lineStrong`），CSS 用 kebab-case（`--line-strong`）；Rust 侧字段用 snake_case（`line_strong`）。
- **GPUI 落地（M1）**：
  - **已落地（2026-12-24，`6c9c237`）**：`crates/digital-ui` 实现 `tokens.rs`（`include_str!` 内嵌 `tokens.json`，四主题 29 色 + 布局/字号/圆角/动效/字体）、`theme.rs`（`Theme` GPUI `Global` + `ThemeTokens::lerp` 供 260ms 过渡）、`i18n.rs`（191 键中英表）、`config.rs`（`%APPDATA%\Digital-RS\config.json` 原子写 + 损坏恢复）；`scripts/check_i18n.py` 门禁。G2–G6 外壳/画布/命令面板待做，详见 `docs/PROJECT.md` §9.5。
  - `digital-ui` 通过 `include_str!("../../../docs/design/tokens.json")` + `serde` 反序列化为 `Tokens`，`ThemeTokens` 为纯值类型；`Theme` 作为 GPUI `Global` 注入，切换主题即替换全局 + `cx.refresh_windows()`。
  - 颜色统一封装为 `Rgba`/`Hsla`；`rgba(...)` 的 `accentSoft / scrim / shadow` 解析为带 alpha 的颜色。
  - 间距、尺寸提供 `px(v)` 帮助函数；**禁止**在视图代码中出现裸十六进制颜色（CI 用 grep/clippy 自定义检查兜底）。
  - 图标以 16×16 SVG 资源存放在 `crates/digital-ui/assets/icons/`，单色 `currentColor`，1.4px 描边；优先用 GPUI SVG 元素渲染，若 0.3 的 SVG 能力不足，则用 `canvas` + `PathBuilder` 描边（保底方案，M1 第一周验证）。

## 4. 版式与窗口骨架

基准窗口 **1440×900**（最小 1120×720），125%/150%/200% 缩放下按逻辑像素布局，面板宽度不随缩放变化。

| 区域 | 尺寸 | 说明 |
| --- | --- | --- |
| 标题栏 | 高 36 | 字标 `Digital-RS`（Bahnschrift，`RS` 用强调色）、菜单（文件/编辑/视图/仿真/工具/帮助）、文档标题居中、主题切换器 + 窗口按钮靠右 |
| 文档标签栏 | 高 34 | 一个 `.dig` 一个标签；未保存显示小圆点（不显示 ×），激活标签顶部 2px 强调色条 |
| 工具栏 | 高 40 | 左：打开/保存、撤销/重做、工具（选择/连线/标注，或状态机工具）；中：运行/暂停、单步、复位、速度；右：**视图模式分段控件** + 缩放 |
| 左侧面板 | 宽 256 | 元件库（原理图/波形/测试视图）或状态机列表；可折叠 |
| 右侧检查器 | 宽 296 | 随选择变化：元件属性、信号属性、状态机属性、测试套件选项；可折叠 |
| 中央画布 / 视图 | 自适应 | 原理图：点阵/网格 + 图纸标签（左下）+ 缩放条（右下）；波形、测试、状态机为整幅中央视图 |
| 状态栏 | 高 26 | 左：就绪/仿真状态、时刻、速度；右：坐标、栅格、元件/网络计数或视图统计、当前主题，以及左右面板开关 |

- **视图模式**：`[原理图 | 波形 | 测试]` 是同一文档的三种完整中央视图（不是底部抽屉），切换时左侧面板与右侧检查器上下文同步变化。状态机文档用 `[状态机 | HDL 代码]`。
- **行与控件**：列表行高 28，输入/按钮高 28，面板头 32；小按钮 24 仅用于面板内次级操作。内边距 4/8/12/16 四档，不出现 5px、7px 之类"魔法数"。
- **面板折叠**：宽度 < 1200 时优先自动收起左侧面板；两侧面板折叠后，对应开关留在状态栏右端与"视图"菜单。中央视图最小宽度 560。
- **命令面板**：`Ctrl+K`（macOS `⌘K`）在距顶 92px 处打开，宽 580，分组（元件 / 命令 / 最近文件），模糊匹配，`↑↓` 选择、`Enter` 执行、`Esc` 关闭；打开时 120ms 淡入 + 4px 上移，背景 `scrim` 遮罩不做模糊。它同时是主题切换、元件插入、文件跳转的统一入口。
- **Toast**：右下角，状态栏上方 12px，最多一条；180ms 滑入，3.5 s 后自动消失，可带一个"撤销"动作。不用彩色边框，只用 `overlay` 底 + 投影 + 状态点。

## 5. 字体与排版

| 角色 | 字体栈 | 用途 |
| --- | --- | --- |
| 界面 UI | Segoe UI Variable Text → Segoe UI → Microsoft YaHei UI → PingFang SC → Noto Sans SC | 菜单、按钮、面板、正文 |
| 展示 Display | Bahnschrift → Segoe UI Variable Display → 中文回退 | 字标、大读数、Token 样张大标题；不用于正文 |
| 等宽 Mono | Cascadia Mono → Cascadia Code → Consolas → SF Mono → JetBrains Mono | 标识（U1、QA、74HC161）、数值（31.5 ns、100 MHz）、代码、快捷键帽、终端 |

- 字号阶梯：12 / 13 / 15 / 20 / 28 / 40 px；**正文最小 12px**，任何文字不得小于 12px（含图内标注、状态栏、快捷键帽）。字重只用 400 / 500 / 600。
- 行高：紧凑 1.2（大数字、标题）、舒适 1.35（面板标题）、正文 1.5；展示字号字距 -0.02em，正文 0。
- 数值（频率、周期、电压、坐标、计数）一律 `font-variant-numeric: tabular-nums`，实时仿真时宽度不抖动。
- 原理图内文字：元件名 13px/600，引脚名 12px/500，网络标签 12px，位号（U1）12px/600 用等宽；缩放 < 60% 时引脚名隐藏，< 40% 时只保留元件轮廓与位号。
- 中文优先：所有界面文案先写中文，再提供英文；不硬编码在视图里，见 §10。

## 6. 颜色使用规则

- **表面层级**：`bg`（窗口底/画布外缘）→ `surface`（面板、标题栏、标签栏、工具栏）→ `raised`（输入框、卡片、行内凸起）→ `overlay`（菜单、命令面板、Toast、弹窗）。深色主题同样遵循由深到浅的四级。
- **线条**：`line` 用于面板分隔、行分隔、网格弱线；`lineStrong` 用于标尺、分组边界；`lineControl` 是交互控件（输入框、复选、开关、未选分段）的边框，满足 3:1 非文本对比。
- **文字**：`ink` 正文与标题；`ink2` 次要信息（标签、表头、单位）；`ink3` 辅助说明、占位符、禁用文字以外的最弱层级。占位符用 `ink3`，禁用控件用 `ink3` + 40% 透明度且不响应指针。
- **强调色**：`accent` 用于主按钮、当前视图段、选中标签顶边、激活状态、波形光标、选中框；`accentSoft` 用于选中行/当前态的浅底；`accentInk` 是强调色上的文字色。**不能**把强调色用在普通正文、普通图标或状态成功的语义上（成功用 `ok`）。
- **状态色**：`ok / warn / err / info` 只用于状态，不用于装饰；必须与图标或文字成对出现。测试列表里失败行同时有红色 × 图标与"失败"文案。
- **画布**：原理图线条 1.6px，总线 3.2px，连接点半径 2.7px；选中框为 1.5px 强调色描边 + 四角 7×7 手柄（`raised` 底 + 强调色边框），不改变元件填充；悬停只加 `accentSoft` 的 1px 外发光轮廓（无模糊）。LED/七段笔段点亮使用 `wireHi` 或 `wireX/wireZ` 对应颜色，不加辉光。

## 7. 组件状态

| 组件 | 默认 | 悬停 | 按下 | 焦点 | 选中 / 激活 | 禁用 | 错误 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 主按钮 | `accent` 底 + `accentInk` 字，高 28，圆角 3 | 叠加 8% 黑/白提亮（按主题） | 叠加 14% + 80ms | 2px `focus` 外环，偏移 2px | — | 40% 透明，无指针 | — |
| 次要按钮 | `raised` 底 + `lineControl` 1px 边 + `ink` 字 | `hover` 底 | `active` 底 | 同上 | — | 同上 | — |
| 幽灵/安静按钮 | 无底无边，`ink2` 字/图标 | `hover` 底 | `active` 底 | 同上 | — | 同上 | — |
| 文本框 | `raised` 底 + `lineControl` 边，高 28，圆角 3 | 边框 `ink3` | — | 边框 `focus` + 2px `accentSoft` 环 | 内容全选底 `accentSoft` | `surface` 底 + `ink3` | 边框 `err`，下方 12px 错误文案 |
| 分段控件 | `surface` 底 + `lineControl` 边，段内文字 `ink2` | 段 `hover` | — | 整组焦点环 | 选中段 `raised` 底 + `ink` 字 + 600 字重 + 1px `lineStrong` 内描边 | 40% | — |
| 开关 | 轨道 `lineControl`，圆点 `raised` | 轨道 `ink3` | — | 焦点环 | 开：轨道 `accent`，圆点 `accentInk`，80ms 位移 | 40% | — |
| 复选框 | 14×14，`raised` 底 + `lineControl` 边 | 边框 `ink3` | — | 焦点环 | 勾选 `accent` 底 + `accentInk` 勾，无半选态则用横线 | 40% | — |
| 标签 Tag | `raised` 底 + `line` 边 + `ink2`，高 22，圆角 3 | 无 | 无 | — | — | — | 状态标签：`ok/err/warn/accent` 的圆点 + `ink` 字，底色 `surface` |
| 列表行 | 高 28，`ink` | `hover` 底 | 80ms 后选中 | 行内焦点环 | `accentSoft` 底 + 左侧 2px `accent` 竖条（或 `accent` 字） | `ink3` + 40% | — |
| 标签页 | 高 34，`ink2`，底部无边框 | `hover` 底 | — | 焦点环 | `surface` 底 + 顶部 2px `accent` + `ink` 字；未保存为 `accent` 圆点 | — | — |

- 快捷键帽（kbd）：高 18，圆角 3，`raised` 底 + `line` 1px 边 + 底边 1px 加深，等宽 12px，`ink2`；只出现在命令面板、提示与菜单右侧，不进入工具栏正文。
- 数据表（状态机输出表）：表头 12px `ink2`，行高 26，数字列等宽居中；`1` 用 `accent` + 600，`0` 用 `ink3`。
- 滚动条：8px 宽，滑块 `lineStrong`，悬停 `lineControl`，轨道透明；不自动隐藏（避免"找不到滚动条"），不在画布上出现。

## 8. 动效规范

所有时长与缓动取自 `tokens.json.motion`；GPUI 侧用 `with_animation` / `Animation::new(dur).with_easing(...)` 实现，状态保存在视图结构体中，动画结束回调里不重复触发重绘。

| 令牌 | 时长 | 缓动 | 用在哪 | 具体变化 |
| --- | --- | --- | --- | --- |
| `durInstant` | 80 ms | linear | 按钮/开关/复选按下、开关滑块 | 颜色叠加、位移 2px；反馈必须跟手 |
| `durFast` | 120 ms | `easeEnter` (0,0,0,1) | 菜单/下拉/提示/命令面板进入 | 不透明度 0→1 + 上移 4px；退出 90 ms `easeExit` |
| `durBase` | 180 ms | `easeStandard` (0.2,0,0,1) | 面板折叠/展开、检查器内容切换、Toast、标签激活条 | 宽度/平移或淡入淡出；不改变中央视图布局之外的元素位置 |
| `durSlow` | 260 ms | `easeStandard` | 主题切换 | 所有颜色令牌线性插值；禁用期间阴影、画布底纹同步插值；不缩放、不闪白 |
| `durDeliberate` | 360 ms | `easeStandard` | "适配窗口"相机、状态机自动布局、大纲展开 | 相机平移/缩放；用户一操作立即中止 |

约束：

- **只动 `transform` 与 `opacity` 等效的属性**；GPUI 中避免每帧触发布局重算（相机变换在绘制阶段做）。
- 波形游标、缩放拖拽、连线跟随指针为 1:1 实时（无缓动）；游标吸附到边沿时 80ms 小过渡。
- 仿真运行指示用静态 `accent` 圆点，**不做**呼吸闪烁；工具栏时钟数字每帧直接更新。
- 窗口尺寸/面板拖拽为实时；松手后 120ms 内完成吸附（可选 4px 吸附）。
- **减少动效**：读取平台设置（Windows `SPI_GETCLIENTAREAANIMATION`、macOS `NSWorkspaceAccessibilityDisplayShouldReduceMotion`、Linux `gtk-enable-animations`），开启后所有时长归零；主题切换、菜单、面板、相机全部即时完成。应用内不提供单独开关（跟随系统）。
- 过场不做整页转场；应用启动直接显示上次会话，无 Splash 动画。首个窗口 260ms 内可交互。

### 8.1 现代皮肤动效（落地于 `crates/app/src/skin.rs`）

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

所有颜色、圆角、时长取自 `Theme` 令牌；`skin.rs` 是唯一允许做透明度混合、阴影与弹簧构造的模块，视图代码不得出现裸色值。

## 9. GPUI 视图结构（M1 落地蓝图）

```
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

- 所有面板使用同构 `<section title meta>` 头部；每个面板内容区独立滚动，窗口整体不滚动。
- 视图模式与选择由 `AppState` 统一管理；工具栏、菜单、快捷键、命令面板都只调用同一组 `Action`，不复制逻辑（完整快捷键映射见 `docs/parity/shortcuts.md`）。
- 键盘焦点：Tab 顺序 = 标题栏 → 标签栏 → 工具栏 → 左面板 → 中央视图 → 右侧检查器 → 状态栏；每个可交互元素有明确焦点环；`Esc` 逐层关闭浮层；焦点进入模态时被捕获，关闭后归还触发元素。
- 输入法（IME）：所有文本输入（检查器名称/坐标、库搜索、命令面板、波形信号重命名、HDL 编辑器等）走同一个 `TextInput` 组件：支持组合预览（组合串以 `accent` 下划线显示）、提交、取消；组合期间不触发任何单键快捷键。M1 必须在真实 Windows 微软拼音下验收（沿用 M0 清单）。
- 指针：画布上工具切换用 `Space` 临时手型（与 Digital 一致）、`Esc` 取消当前连线/框选；右键上下文菜单与命令面板共用 Action 描述表。

## 10. 国际化、插件与新增界面

- **国际化**：中文为源语言，英文同步维护；字符串表按模块拆分（`menu / toolbar / library / inspector / waveform / fsm / tests / dialogs / status / errors`），以 `fluent`（FTL）或简单键值 TOML 存储于 `crates/digital-ui/i18n/`。菜单右侧保留助记符（`&文件`）或简化为无下划线但保留 Alt 展开；数字、单位与时间格式按 `Locale` 处理（`31.5 ns` 全局统一）。禁止在视图里硬编码中文或英文字符串；CI 加伪本地化（`[!! 文本 !!]`）截图冒烟测试防截断。
- **设置对话框**（`Ctrl+,`）：左侧分类 外观 / 仿真 / 编辑器 / 语言 / 插件 / 关于。
  - 外观：四张主题卡片（迷你色板 + 名称 + 明暗 + 一句话气质），点击即实时预览；画布底纹、显示网格点等选项。
  - 语言：简体中文 / English，切换即时生效，不重启。
- **WASM 插件管理器**（`工具 → 插件管理器`，替代原版 Java 组件 jar 拖放加载）：
  - 列表：插件名、版本、作者、ABI 版本徽标（如 `ABI 1`）、提供的元件/功能数量、启用开关；不兼容 ABI 的行显示 `warn` 标签与迁移提示。
  - 安装：选择 `.wasm` 文件（或包含清单的 `.zip`）；安装前展示权限/能力声明（仅逻辑元件、仅测试生成器、仅导入器等）；安装到用户配置目录 `plugins/`，支持卸载与"在文件夹中显示"。
  - 安全模型：沙箱执行、无文件/网络系统调用，宿主只暴露 ABI 1 的元件接口；加载失败或陷阱导致仿真停止时，状态栏显示 `err` 并可回到上一个正常时刻。
  - 内置元件库不经过插件层；插件元件在左侧元件库"自定义 (WASM)"分类下带插件小图标。
- **帮助菜单**：快捷键一览（可用 `Ctrl+/` 呼出浮层按当前上下文列出）、关于（版本、许可证 GPL-3.0、第三方声明、原始 Digital 致谢）。

## 11. 可访问性与质量门槛

- 文本对比度：正文/标题 ≥ 4.5:1，大号展示 ≥ 3:1，控件边界 ≥ 3:1（`gen_tokens.py` 已校验）。
- 不依赖颜色：运行/暂停/通过/失败/警告均同时有形状或文字；信号值在行尾有 `0/1/Z/X` 数字徽标。
- 全键盘可达；焦点环永不移除，只改变样式；禁用元素不可聚焦。
- 所有可点击目标 ≥ 24×24（图标按钮 28×28，文字按钮高 28）；列表行整行可点。
- 200% 系统缩放时布局不重叠；面板可折叠保证 1120×720 可用；不出现横向滚动条。
- 动效遵守系统"减少动态效果"；无自动播放装饰动画。
- 字体缺省回退链覆盖 Windows/macOS/Linux 常见中文字体；不打包商业字体（Bahnschrift/Segoe/Cascadia 为 Windows 系统字体，其他平台回退到系统无衬线/等宽并在"关于"中注明）。

## 12. 视觉稿索引

所有视觉稿为 **1440×900**，由 `docs/design/mockups/index.html` 通过 `scripts/render-mockups.ps1` 以无头 Chrome/Edge 渲染（Pencil MCP 在 M0 环境无法连接 Pencil 应用，改用 HTML/CSS 视觉稿；令牌仍来自同一 `tokens.css`）。

| 屏幕 | 查询参数 | 展示内容 |
| --- | --- | --- |
| 原理图编辑器 | `screen=editor` | `count4.dig`：74HC161 + 74HC4511 + 七段数码管 + LED，库/画布/检查器/状态栏 |
| 波形视图 | `screen=waveform` | 整幅时序视图：9 条信号 0–100 ns、游标 31.5 ns、总览、事件表、信号检查器 |
| 状态机 | `screen=fsm` | `traffic_fsm.dig`：Moore 四状态红绿灯、状态/转移/输入列表、输出表与编码 |
| 测试运行器 | `screen=tests` | `count4_tb.dig`：12 用例（11 过 1 败）、期望/实际对比波形、断言失败说明 |
| 命令面板 | `screen=palette` | `Ctrl+K` 搜索 "74hc16"：元件/命令/最近文件分组 + Toast |
| 令牌样张 | `screen=tokens` | 当前主题的色板、信号图例、字体阶梯、间距、圆角、动效条、控件状态 |

预览方式：浏览器打开 `docs/design/mockups/index.html?theme=<inkline|graphite|blueprint|phosphor>&screen=<screen>`（视觉稿仍覆盖经典四套；现代四套以真机截图为准）；重新出图：`powershell -ExecutionPolicy Bypass -File scripts/render-mockups.ps1`（24 张，位于 `docs/design/mockups/shots/<theme>-<screen>.png`）。

## 13. 待确认与后续

1. 应用正式名称与包名（影响标题栏字标、安装器、仓库名）；当前以 `Digital-RS` 占位。
2. 是否需要在四套主题之外再加高对比度主题（M4 可选项），以及是否提供"紧凑密度"（行高 24）——当前不做，避免超出令牌体系。
3. 波形/测试/FSM 视图的视觉稿已覆盖主要状态；HDL 编辑器、设置对话框、插件管理器、导入向导的详细视觉稿在进入对应里程碑前补充（沿用本简报令牌与版式）。
4. 视觉稿中所有数据（`count4.dig`、`traffic_fsm.dig`、`count4_tb.dig`）仅为设计示例；M1 起用真实 `.dig` 文件与真实仿真结果替换。
5. 超越清单（[`surpass.md`](surpass.md)，2026-12-22）：原版实现缺陷的体验/性能/可靠性超越目标 SUP-01…18 与待确认项 D-01…D-04。其中与本简报直接相关的设计承诺——波形双光标/事件表/主题化图表（SUP-05）、离线帮助搜索与 `F1` 上下文帮助（SUP-12）、运行时语言切换与 zh 完整翻译（SUP-13）、标签页/会话恢复/命令面板/查找替换/手动更新检查（SUP-16）、全键盘可达与 IME 正确（SUP-17）、配置/恢复面板的可见错误提示（SUP-07/08）——在 M1/M2 落地时与本文档同等约束；不因此新增原简报之外的视觉风格（仍禁止渐变文字、玻璃拟态、霓虹光晕、KPI 卡片墙等）。
