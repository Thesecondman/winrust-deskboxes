# 发布与官方收录清单

本文件面向维护者，给出从工作区到 GitHub Release、官方 `HuhDept/WinRust` mods 目录和 Store Mods 的完整交付顺序。

> **清单哈希说明**：`winrust.toml` 初始的 `sha256` 是 64 个 `0` 的格式占位值，因为压缩包尚未生成，真实哈希无法预先得知。发布前必须按第 3 步用最终 zip 的 SHA-256 替换；替换后不要重新打包同一个 Release 附件，否则需要再次更新清单。发布 zip **不包含** `winrust.toml`，避免“清单包含附件哈希、附件又包含清单”的循环。

## 1. 构建与测试（宿主机）

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --release --locked
cargo build --release --locked
```

将构建输出复制到发布包使用的 `dist` 目录：

```powershell
$ReleaseTarget = if ($env:CARGO_TARGET_DIR) { Join-Path $env:CARGO_TARGET_DIR 'release' } else { 'target\release' }
New-Item -ItemType Directory -Force -Path dist | Out-Null
Copy-Item (Join-Path $ReleaseTarget 'deskboxes.exe') 'dist\DeskBoxes.exe' -Force
```

## 2. 本机升级验证（已有 DeskBoxes 运行时的验证机）

先在脚本外独立备份实机配置并记录哈希；只运行一次冒烟，失败时先读日志和备份，不要盲目重试。

```powershell
$cfg = Join-Path $env:APPDATA 'DeskBoxes\config.json'
$cfgBackup = Join-Path $env:TEMP 'DeskBoxes-config-before-smoke.json'
Copy-Item -LiteralPath $cfg -Destination $cfgBackup -Force
$before = (Get-FileHash -LiteralPath $cfg -Algorithm SHA256).Hash
try {
  .\dist\smoke-local.ps1
} finally {
  if ((Get-FileHash -LiteralPath $cfg -Algorithm SHA256).Hash -ne $before) {
    Write-Error "config.json changed during smoke; inspect $cfgBackup immediately"
  }
}
```

冒烟脚本只重启 DeskBoxes，不结束 Explorer；它依赖副屏、正在运行的旧主程序及现有配置。若失败，查看 `$env:TEMP\DeskBoxes-cli.log`、`%APPDATA%\DeskBoxes\config.json` 以及安装器自动生成的 `*.previous` 备份。

## 3. 打包、回填哈希并校验 Store 清单

```powershell
$Version = '1.0.0'
$ReleaseDir = 'dist\release'
$Stage = Join-Path $ReleaseDir 'stage'
New-Item -ItemType Directory -Force -Path (Join-Path $Stage 'dist'), (Join-Path $Stage 'mods') | Out-Null
Copy-Item 'dist\DeskBoxes.exe' (Join-Path $Stage 'dist\DeskBoxes.exe') -Force
Copy-Item 'dist\smoke-local.ps1' (Join-Path $Stage 'dist\smoke-local.ps1') -Force
Copy-Item 'mods\deskboxes.txt', 'mods\deskboxes-bar.rhai' (Join-Path $Stage 'mods') -Force
Copy-Item 'README.md', 'LICENSE' $Stage -Force
$ZipName = "DeskBoxes-v$Version-windows-x64.zip"
$Zip = Join-Path $ReleaseDir $ZipName
Compress-Archive -Path (Join-Path $Stage '*') -DestinationPath $Zip -Force
$Hash = (Get-FileHash -LiteralPath $Zip -Algorithm SHA256).Hash.ToLowerInvariant()
"$Hash  $ZipName" | Set-Content -LiteralPath "$Zip.sha256" -Encoding ASCII
$ManifestPath = (Resolve-Path 'winrust.toml').Path
$Manifest = [IO.File]::ReadAllText($ManifestPath, [Text.Encoding]::UTF8)
$Manifest = $Manifest -replace '(?m)^sha256 = "[0-9a-fA-F]{64}"$', "sha256 = `"$Hash`""
[IO.File]::WriteAllText($ManifestPath, $Manifest, [Text.UTF8Encoding]::new($false))
$Hash
# 校验清单；本仓库已固定官方校验脚本，也可改用宿主上的官方副本
python scripts\check-store-manifest.py winrust.toml
```

退出码必须为 0，输出 `winrust.toml: OK`。`winrust.toml` 校验通过只代表字段格式正确，提交 Store 前仍必须确认 `sha256` 已是真实压缩包哈希。

## 4. Git 初始化、开源发布与 v1.0.0 Release

```powershell
# 若尚未初始化远端仓库
git init -b main
git add -A
git commit -m "DeskBoxes 1.0.0: native Rust rewrite"
git remote add origin https://github.com/Thesecondman/winrust-deskboxes.git
git push -u origin main

# 发布附件包含 zip、SHA-256 文本与独立 exe；清单下载指向 zip
gh release create v1.0.0 "$Zip" "$Zip.sha256" 'dist\DeskBoxes.exe' --repo Thesecondman/winrust-deskboxes --title 'DeskBoxes v1.0.0' --notes 'DeskBoxes v1.0.0 — native Rust desktop icon groups and virtual desktop companion for WinRust. Windows x64; per-user install; config-preserving upgrade with rollback.'
```

发布后把 `winrust.toml` 中的 `download`、`version` 与 Release 附件名逐字核对，并确认 `sha256` 等于 `DeskBoxes-v1.0.0-windows-x64.zip.sha256` 的第一列。

## 5. 官方 WinRust mods 目录 PR

`mods/deskboxes.txt`、`mods/deskboxes-bar.rhai` 和 `mods/index.txt` 的两行登记属于 `HuhDept/WinRust` 的官方模组目录；已准备的克隆工作区中三项应一起提交到 `fork` 的 `mods/deskboxes` 分支。先同步本仓库最新声明，再检查差异和脚本：

```powershell
$WinRustPr = Join-Path $env:TEMP 'WinRust-DeskBoxes-PR'
Copy-Item '.\mods\deskboxes.txt' (Join-Path $WinRustPr 'mods\deskboxes.txt') -Force
Copy-Item '.\mods\deskboxes-bar.rhai' (Join-Path $WinRustPr 'mods\deskboxes-bar.rhai') -Force
git -C $WinRustPr status --short
git -C $WinRustPr diff --check
git -C $WinRustPr diff -- mods/index.txt
# 用已安装的 rs-launcher 校验 Rhai 声明（路径按宿主实际安装位置）
& "$env:ProgramFiles\rs-search\rs-launcher.exe" --check (Join-Path $WinRustPr 'mods\deskboxes-bar.rhai')
```

确认 `mods/index.txt` 末尾包含以下两行且没有其他无关改动：

```text
deskboxes.txt | DeskBoxes | Startup and search commands for desktop groups and Win+Tab workspaces. Requires the DeskBoxes companion | Thesecondman
deskboxes-bar.rhai | DeskBoxes desktop indicator | Shows the current workspace on the top bar. Requires the DeskBoxes companion | Thesecondman
```

```powershell
git -C $WinRustPr add mods/deskboxes.txt mods/deskboxes-bar.rhai mods/index.txt
git -C $WinRustPr commit -m 'mods: add DeskBoxes companion commands and topbar indicator'
git -C $WinRustPr push fork mods/deskboxes
gh pr list --repo HuhDept/WinRust --head Thesecondman:mods/deskboxes
gh pr create --repo HuhDept/WinRust --base main --head Thesecondman:mods/deskboxes --title 'mods: add DeskBoxes companion commands and desktop indicator' --body 'Adds DeskBoxes startup/search commands and the top-bar workspace indicator, with catalog entries. Companion source and v1.0.0 release: https://github.com/Thesecondman/winrust-deskboxes . The .rhai file passes rs-launcher --check; the .txt declarations target the installed DeskBoxes.exe and do not call Explorer termination or remove other mods.'
```

## 6. WinRust Store（Mods 类别）申请

Store 规范要求项目仓库根目录提供 `winrust.toml`，由维护者按固定 commit 与附件 SHA-256 审核后写入 `store/index.txt`。在真实哈希已回填、清单校验通过、`winrust.toml` 已推送到公开仓库后，用当前提交和已发布附件生成建议索引行与提交说明：

```powershell
$Commit = (git rev-parse HEAD).Trim()
$ManifestUrl = "https://github.com/Thesecondman/winrust-deskboxes/blob/$Commit/winrust.toml"
$Proposed = "$ZipName | $Commit | $Hash | DeskBoxes | Mods | Thesecondman | Thesecondman/winrust-deskboxes"
$IssueBody = @"
Store submission — Mods category

Project: https://github.com/Thesecondman/winrust-deskboxes
Manifest at pinned commit: $ManifestUrl
Release: https://github.com/Thesecondman/winrust-deskboxes/releases/tag/v1.0.0
Archive: $ZipName
Commit: $Commit
SHA-256: $Hash
Declared permissions: per-user config and install files; window/virtual desktop management; reversible WinRust desktop icon visibility; tray, hotkeys and optional top-bar widget.

Suggested store/index.txt entry (after moderator review):
$Proposed
"@
Set-Content -LiteralPath 'dist\release\store-issue.md' -Value $IssueBody -Encoding UTF8
Set-Content -LiteralPath 'dist\release\store-index-proposed.txt' -Value $Proposed -Encoding ASCII
gh issue create --repo HuhDept/WinRust --title 'Store submission (Mods): DeskBoxes' --body-file 'dist\release\store-issue.md'
```

在维护者接受并合并 `mods/` PR、审核 Store 提交前，不要自行改动官方仓库的 `store/index.txt`。若审核者要求以 PR 形式补充索引，才在官方 fork 的新分支中追加 `$Proposed` 这一行并附上审核链接。
