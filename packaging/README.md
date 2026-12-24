# Digital RS 打包说明（Windows）

本目录包含 Windows 发布包所需的全部模板与资源；`scripts/package.ps1` 一键完成
release 构建 → 图标/版本资源写入 → NSIS 安装包 → 便携 zip → 冒烟检查，产物输出到
仓库根目录的 `dist/`（已在 `.gitignore` 中忽略）。

## 目录内容

| 文件 | 作用 |
|---|---|
| `installer.nsi` | NSIS 3.x Unicode 安装脚本：按用户安装（`RequestExecutionLevel user`，无需管理员）、开始菜单/桌面快捷方式、卸载、可选 `.dig` 文件关联（默认不勾选）。所有路径可用 `/D` 覆盖，默认相对本目录。 |
| `assets/digital-rs.ico` | 应用与安装包图标（rcedit 写入 exe，NSIS 用于安装器/卸载器/快捷方式）。 |
| `assets/icon-256.png` | 256×256 图标源文件（供文档/商店复用）。 |
| `README.txt` | 随包 `README.txt` 模板，`{{VERSION}}` 由打包脚本替换。 |
| `smoke.ps1` | 冒烟脚本：`CLI test` 跑 `FullAdder.dig`；`-Gui` 时启动 GUI 并确认进程存活后关闭。 |

## 前置工具

| 工具 | 说明 | 默认查找顺序 |
|---|---|---|
| Rust stable（GNU host） | `cargo build -p digital-rs --release --locked` | `PATH`、`%USERPROFILE%\.cargo\bin` |
| rcedit | 写入 exe 图标与版本资源（可选，缺失时降级跳过并警告） | `-RceditPath`、`RCEDIT_PATH`、`E:\digital-rs-target\packaging\rcedit-x64.exe`、`packaging\tools\rcedit-x64.exe`、`PATH` |
| NSIS 3.x | 生成安装包（可选，缺失时仅跳过安装包并警告） | `-NsisDir`、`NSIS_DIR`、`E:\digital-rs-target\packaging\nsis-3.10`、`C:\Program Files (x86)\NSIS`、`PATH` |

`fxc.exe` 由 `scripts/fetch-fxc.ps1` 准备到 `.tools/fxc/`（`.cargo/config.toml` 的
`GPUI_FXC_PATH` 指向它），打包脚本不负责下载。

## 用法

```powershell
# 仓库根目录；按需设置 CARGO_TARGET_DIR（本机为 E:\digital-rs-target）
$env:CARGO_TARGET_DIR = 'E:\digital-rs-target'
powershell -ExecutionPolicy Bypass -File scripts\package.ps1
```

常用参数：

| 参数 | 说明 |
|---|---|
| `-Version <x.y.z>` | 覆盖版本号（默认读取 `Cargo.toml` 的 `[workspace.package] version`）。 |
| `-ExePath <path>` | 跳过构建，直接使用已有 exe（配合 `-SkipBuild`）。 |
| `-ExamplesDir <dir>` / `-LibDir <dir>` | 随包示例/库目录；默认依次尝试 `DIGITAL_RS_EXAMPLES`/`DIGITAL_RS_LIB_DIR`、`D:\digital-ref\Digital-v0.31\Digital\{examples,lib}`、仓库内 `examples`/`lib`。找不到时警告并继续（安装包不含该目录）。 |
| `-OutDir <dir>` | 输出目录（默认 `dist`）。 |
| `-RceditPath` / `-NsisDir` | 显式指定工具路径。 |
| `-SkipBuild` / `-SkipInstaller` / `-SkipPortable` / `-SkipSmoke` | 跳过对应阶段。 |
| `-RequireInstaller` | NSIS 缺失时直接失败（CI 用）。 |
| `-GuiSmoke` | 额外执行 GUI 启动冒烟（需要桌面会话）。 |

## 产物

- `dist/Digital-RS-<version>-setup.exe`：NSIS 按用户安装包（LZMA 固实压缩）。
  安装到 `%LOCALAPPDATA%\Programs\Digital-RS`，仅写 `HKCU` 卸载键与快捷方式。
- `dist/Digital-RS-<version>-portable-win64.zip`：便携包，解压后根目录为
  `Digital-RS-<version>/`，含 `digital-rs.exe`、`LICENSE`、`NOTICE`、`README.txt`
  以及可选的 `examples/`、`lib/`。
- `dist/stage/`：暂存目录（安装包与便携包共用）。

## 版本与资源

- 版本号来自 `Cargo.toml` 的 `[workspace.package] version`（SemVer）。
- rcedit 写入：`FileDescription`/`ProductName` = Digital RS，`CompanyName` = zsf0201，
  `LegalCopyright` = GPL-3.0-or-later（含原版致谢），`FileVersion`/`ProductVersion`，
  `OriginalFilename` = `digital-rs.exe`，以及 `assets/digital-rs.ico`。
- release 构建在 `crates/app/src/main.rs` 使用 `windows_subsystem = "windows"`，
  双击不弹控制台；`CLI` 子命令通过 `AttachConsole` 复用父控制台，重定向输出时照常工作。

## CI

`.github/workflows/ci.yml` 的 Windows 任务在 `cargo test` 之后执行 release 构建与
`scripts/package.ps1`（`-RequireInstaller`），并上传 `dist/*.exe` 与 `dist/*.zip`。
CI runner 上若缺少 NSIS/rcedit，工作流会先尝试安装/下载；示例与库目录在 CI 上默认
不存在，因此 CI 产物不含 `examples/`、`lib/`（本地发布时从参考发行包复制）。

## 验证清单

1. `scripts/package.ps1` 退出码 0，`dist/` 下生成 setup.exe 与 portable zip。
2. `smoke.ps1` 对 stage 内 exe 跑 `CLI test -circ examples\combinatorial\FullAdder.dig` 输出 `passed`。
3. 静默安装到临时目录：`Digital-RS-<ver>-setup.exe /S /D=<dir>`，检查文件与卸载器；
   运行 `<dir>\uninstall.exe /S` 后目录与 `HKCU\...\Uninstall\Digital-RS` 被清理。
4. 便携 zip 解压即用（`digital-rs.exe` 与 `lib/`、`examples/` 同级）。
