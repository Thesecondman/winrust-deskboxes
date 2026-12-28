# DeskBoxes

[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platform: Windows 10 / 11 x64](https://img.shields.io/badge/platform-Windows%2010%20%7C%2011%20x64-0078D4)

**中文** | [English](#english)

<img src="assets/icon.png" alt="DeskBoxes 图标" width="112">

## 中文

DeskBoxes 是面向 WinRust 的桌面分区与虚拟桌面伴随程序，使用 Rust 与原生 Win32 API 重写。它把桌面图标按规则归入可管理的分区，提供 Windows 虚拟桌面切换、窗口总览与聚合，并在 WinRust 搜索栏和顶栏中提供入口。程序默认按当前用户安装，不替换 Explorer，也不修改系统注册表。

### 功能

- **桌面分区**：按扩展名、关键词、文件夹与手动指定归类桌面图标；支持分区拖动、收起、滚动与布局锁定。
- **虚拟桌面**：切换上一个/下一个桌面、新建或关闭桌面、跳转到指定桌面；窗口总览支持搜索、窗口跳转与桌面间移动。
- **WinRust 集成**：随程序部署的 `mods/deskboxes.txt` 提供启动与搜索命令，`mods/deskboxes-bar.rhai` 在顶栏显示当前桌面编号；可在设置中隐藏 WinRust 原生桌面图标，并在退出或隐藏分区时恢复。
- **旧版兼容**：读取 `%APPDATA%\DeskBoxes\config.json` 中的布局、规则、手动归类和虚拟桌面设置；兼容带或不带 UTF-8 BOM 的文件，并保留未知字段，避免丢失其他版本写入的选项。
- **安全升级**：安装前只读校验旧配置，备份配置与将被替换的文件；通过已注册的窗口消息请求旧版 `DeskBoxes.exe` 退出，不结束 Explorer，不触碰其他模组。替换失败时自动回滚并重启旧版。
- **本地优先**：程序本身不发起网络请求、不含遥测，也不自动更新。

### 环境与构建

要求 Windows 10/11 x64、支持 Rust 2024 edition 的稳定版工具链。项目仅依赖 `serde`、`serde_json` 与 `windows-sys`，不需要 .NET 或管理员权限。

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --release --locked
cargo build --release --locked
# Cargo 包名为 deskboxes，发布文件统一命名为 DeskBoxes.exe
Copy-Item target\release\deskboxes.exe dist\DeskBoxes.exe -Force
```

若设置了 `CARGO_TARGET_DIR`，请从 `$env:CARGO_TARGET_DIR\release\deskboxes.exe` 复制。发布包保持以下相对布局，这样 `dist\smoke-local.ps1` 才能找到同级可执行文件与 `mods`：

```text
DeskBoxes-v1.0.0-windows-x64.zip
├── README.md
├── LICENSE
├── dist
│   ├── DeskBoxes.exe
│   └── smoke-local.ps1
└── mods
    ├── deskboxes.txt
    └── deskboxes-bar.rhai
```

### 安装、升级与卸载

1. 从 [Releases](https://github.com/Thesecondman/winrust-deskboxes/releases) 下载 `DeskBoxes-v1.0.0-windows-x64.zip` 并核对同页的 SHA-256。
2. 解压到普通可写目录，在 PowerShell 中先运行只读校验，再安装：

   ```powershell
   .\dist\DeskBoxes.exe --check
   .\dist\DeskBoxes.exe --install
   ```

3. 安装器会将文件部署到 `%LOCALAPPDATA%\WinRust\deskboxes\DeskBoxes.exe`，并写入 `%APPDATA%\WinRust\mods\deskboxes.txt` 与 `deskboxes-bar.rhai`，随后启动新主程序并等待其就绪。
4. 卸载时使用同一版本的发布包执行 `\dist\DeskBoxes.exe --uninstall`。它会停止 DeskBoxes，只删除与本版本包逐字节一致的已安装二进制和模组声明，以及空的顶栏设置；**不会删除 `config.json`、隐藏窗口恢复记录或其他模组**。

> **从旧版 C# / WPF 版升级**：`--install` 会先以只读方式校验旧配置并创建 `config.json.previous`，然后向标题为 `DeskBoxes:IPC_Host`、映像名为 `DeskBoxes.exe` 的旧进程发送注册消息 `DeskBoxes_WinRust_IPC_v1` 的退出命令 `11`。若旧版 10 秒内没有退出，安装会在替换任何文件前停止，并提示先从托盘退出旧版。替换前会把目标文件备份为 `*.previous`；新进程 12 秒内未就绪、或替换失败时，会自动恢复备份并重新启动旧版。

### 命令行

| 参数 | 说明 |
|---|---|
| `--install` / `--uninstall` | 安装或升级 / 同版本卸载 |
| `--check` | 只读校验现有配置，不创建、不重写配置 |
| `--taskview` / `--wintab` | 打开或关闭窗口总览 |
| `--desktop-next` / `--next`、`--desktop-prev` / `--prev` | 切换到下一个 / 上一个虚拟桌面 |
| `--desktop-new` / `--new-desktop`、`--desktop-close` / `--close-desktop` | 新建 / 关闭当前虚拟桌面 |
| `--desktop 1`…`9` 或 `--desktop-1`…`--desktop-9` | 跳到指定桌面 |
| `--restore-windows` / `--gather` | 将已跟踪窗口汇聚到当前桌面 |
| `--toggle`、`--settings`、`--refresh`、`--toggle-lock` | 显示/隐藏分区、设置、刷新图标、切换布局锁定 |
| `--exit` / `--quit` / `--close` | 退出主程序 |

主程序为单实例：再次启动命令时会通过已注册窗口消息转发给运行中的实例。`--install`、`--uninstall` 与 `--check` 不再弹出模态错误框，而是将分阶段记录和完整错误写入 `%TEMP%\DeskBoxes-cli.log`（UTF-8，每次调用重置）；退出码非 0 时先查看该日志。

### 数据位置与安全说明

- **仅为当前用户运行**：不需要管理员权限；安装写入 `%LOCALAPPDATA%\WinRust\deskboxes`、`%APPDATA%\WinRust\mods`，升级前在 `%APPDATA%\DeskBoxes` 创建配置备份。
- **不替换或结束 Explorer**：隐藏桌面图标只作用于 WinRust 桌面窗口下的 `SysListView32` 图标列表，并通过 `%APPDATA%\WinRust\desktop-icons-hidden.txt` 标记可逆；不调用 `taskkill explorer.exe`，不写注册表，不删除其他模组。
- **配置保护**：安装与 `--check` 都不会重写 `config.json`；运行期间只有在用户执行会改变布局的操作时才通过“临时文件 + 替换”保存配置。配置文件缺失或 `Boxes` 为空时才会生成默认布局。程序的 `Config` 保留 `#[serde(flatten)]` 捕获的未知字段，旧版的 `GuardReplaceExplorer`、`LightweightSoftwareRender` 等额外字段不会丢失。
- **运行时文件**：除配置外，程序会按需写入 `%APPDATA%\DeskBoxes\hidden-rust.json`（隐藏窗口恢复账本，用于还原被切走的窗口）、`%APPDATA%\WinRust\mods\settings\deskboxes-bar.ini`（顶栏编号）以及 `%APPDATA%\WinRust\desktop-icons-hidden.txt`。退出时还原图标列表并清空顶栏编号。
- **权限边界**：若当前账户无法写入自己的 `%APPDATA%` / `%LOCALAPPDATA%`（例如受限沙箱、只读配置或策略禁止写 AppData），`--install` 会在生成配置备份前失败，不会替换任何文件，也不会停止旧版；日志会明确标出失败阶段。请在普通交互式用户会话中运行安装。

### 本机冒烟验证

`dist\smoke-local.ps1` 用于已有 DeskBoxes 运行时的升级验证，不是首次安装脚本。它会检查旧主程序、备份并替换 `dist\DeskBoxes.exe`、核对 `config.json` 哈希未变化、验证已安装声明与顶栏设置、检查副屏上分区窗口数量，并测试窗口总览开关和分区隐藏/恢复。运行前请先备份 `%APPDATA%\DeskBoxes\config.json`；脚本会结束并重启 DeskBoxes，但不会结束 Explorer，也不会删除其他模组。

```powershell
# 仅在已运行 DeskBoxes、带副屏且允许替换本机 DeskBoxes 的验证机上执行
.\dist\smoke-local.ps1
```

### 许可证

[MIT](LICENSE)。

---

## English

DeskBoxes is a desktop icon grouping and virtual desktop companion for WinRust, rewritten in Rust with native Win32 APIs. It sorts desktop icons into rule-based boxes, drives Windows virtual desktops, provides a searchable window overview and aggregation, and integrates with WinRust search commands and the top bar. It installs per user, never replaces or terminates Explorer, and does not write to the registry.

### Features

- **Desktop boxes** for extensions, keywords, folders and manual assignments, with dragging, collapsing, scrolling and an optional layout lock.
- **Virtual desktops**: previous/next, new/close, jump to a desktop, plus a window overview for searching, focusing and moving windows between desktops.
- **WinRust integration**: bundled `mods/deskboxes.txt` startup/search commands and `mods/deskboxes-bar.rhai` top-bar desktop indicator; optional reversible hiding of WinRust's native desktop icon list.
- **Legacy compatibility**: reads `%APPDATA%\DeskBoxes\config.json` layouts, rules, manual assignments and virtual desktops, with or without a UTF-8 BOM, and preserves unknown fields across saves.
- **Safe upgrades**: validates the existing config read-only, backs up the config and every file before replacement, asks only the old `DeskBoxes.exe` host to exit through its registered exit IPC, and rolls back and restarts the old version if replacement or startup fails.
- **Local-first**: no telemetry, network calls or self-updater in the binary.

### Requirements and build

Windows 10/11 x64 and a stable Rust toolchain with Rust 2024 edition support. The crate depends only on `serde`, `serde_json` and `windows-sys`; no .NET or administrator rights are needed.

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --release --locked
cargo build --release --locked
# The Cargo package is named deskboxes; shipped binaries use DeskBoxes.exe
Copy-Item target\release\deskboxes.exe dist\DeskBoxes.exe -Force
```

If `CARGO_TARGET_DIR` is set, copy from `$env:CARGO_TARGET_DIR\release\deskboxes.exe`. The release zip keeps the repository layout (`dist\DeskBoxes.exe`, `dist\smoke-local.ps1` and `mods\...`) so the local smoke script resolves both the sibling binary and the declarations.

### Install, upgrade and uninstall

1. Download `DeskBoxes-v1.0.0-windows-x64.zip` from [Releases](https://github.com/Thesecondman/winrust-deskboxes/releases) and verify its published SHA-256.
2. Extract to a normal writable folder, then run the read-only config check and install:

   ```powershell
   .\dist\DeskBoxes.exe --check
   .\dist\DeskBoxes.exe --install
   ```

3. The installer deploys to `%LOCALAPPDATA%\WinRust\deskboxes\DeskBoxes.exe` and installs `%APPDATA%\WinRust\mods\deskboxes.txt` and `deskboxes-bar.rhai`, then starts the new host and waits until it is ready.
4. Uninstall from the **same version** with `\dist\DeskBoxes.exe --uninstall`. It stops DeskBoxes and removes only installed files that match this package byte-for-byte, plus an empty top-bar setting file. It does **not** delete `config.json`, the hidden-window recovery ledger or any other mod.

> **Upgrading from the C# / WPF version**: `--install` validates the old config read-only and copies it to `config.json.previous`, then posts registered message `DeskBoxes_WinRust_IPC_v1` with command `11` to the legacy `DeskBoxes:IPC_Host` window only after confirming its image is `deskboxes.exe`. If the old host does not exit within 10 seconds, installation stops before replacing anything and asks you to exit it from the tray. Existing target files are backed up as `*.previous`; replacement writes go through a temp file and rename. If the new host does not signal readiness within 12 seconds or replacement fails, the backups are restored and the previous host is relaunched.

### Command line

`--install`, `--uninstall`, `--check`, `--taskview`/`--wintab`, `--desktop-next`/`--next`, `--desktop-prev`/`--prev`, `--desktop-new`/`--new-desktop`, `--desktop-close`/`--close-desktop`, `--desktop 1`…`9` or `--desktop-1`…`--desktop-9`, `--restore-windows`/`--gather`, `--toggle`, `--settings`, `--refresh`, `--toggle-lock`, and `--exit`/`--quit`/`--close`.

DeskBoxes is single-instance; commands sent to an existing instance are forwarded through its registered window message. `--install`, `--uninstall` and `--check` do not show modal error dialogs: each resets `%TEMP%\DeskBoxes-cli.log` and writes stage-by-stage diagnostics and the full error there in UTF-8. Check that log whenever one of these commands exits non-zero.

### Data and safety

- **Per-user only**: no administrator rights. Installation writes only `%LOCALAPPDATA%\WinRust\deskboxes`, `%APPDATA%\WinRust\mods` and the `%APPDATA%\DeskBoxes` config backup. `--check` and `--install` never rewrite `config.json`.
- **Explorer is left alone**: hiding icons only targets the WinRust desktop `SysListView32` list and records a reversible marker at `%APPDATA%\WinRust\desktop-icons-hidden.txt`. There is no `taskkill explorer.exe`, no registry write and no other-mod cleanup.
- **Config preservation**: runtime saves happen only for user actions that change layout and use temp-file replacement. Defaults are generated only when the config is missing or `Boxes` is empty. Unknown config fields (for example `GuardReplaceExplorer` and `LightweightSoftwareRender`) are retained via `#[serde(flatten)]`.
- **Runtime files**: `%APPDATA%\DeskBoxes\config.json`, `%APPDATA%\DeskBoxes\hidden-rust.json` (reversible hidden-window ledger), `%APPDATA%\WinRust\mods\settings\deskboxes-bar.ini` and `%APPDATA%\WinRust\desktop-icons-hidden.txt`.
- **Permission boundary**: if the account cannot write its own `%APPDATA%` or `%LOCALAPPDATA%` (restricted sandbox, read-only profile or policy), `--install` fails before creating the config backup, replaces no files and does not stop the old version. The CLI log names the failed stage; run installation from a normal interactive user session.

### Local smoke check

`dist\smoke-local.ps1` is an upgrade check for a machine where DeskBoxes is already running, not a first-install script. It inspects the running legacy host, installs the adjacent `dist\DeskBoxes.exe`, verifies that the `config.json` hash is unchanged, checks declarations and top-bar settings, counts visible boxes on the secondary monitor, and opens/closes both the window overview and box visibility. Back up `%APPDATA%\DeskBoxes\config.json` first. The script restarts DeskBoxes only; it never kills Explorer or removes other mods.

```powershell
# Run only on a configured test machine with a running DeskBoxes host and a secondary monitor
.\dist\smoke-local.ps1
```

### License

[MIT](LICENSE).
