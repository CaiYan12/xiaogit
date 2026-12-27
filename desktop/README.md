# 小Git书桌面版

Rust（tao + wry + 内置本地服务）桌面版：单 exe，前端与本地服务源码在仓库根目录。设计见
`docs/superpowers/specs/2026-12-27-xiaogit-desktop-design.md`。

## 构建

要求：Rust 工具链（MSVC，`x86_64-pc-windows-msvc`）。Node 仅用于可选的前端依赖 `lucide`
（`npm ci` 后嵌入 `node_modules/lucide`）；未安装时回退到仓库内的 `desktop/vendor/lucide.min.js`。

```powershell
powershell -File desktop\tools\build.ps1
```

脚本设置 `CARGO_TARGET_DIR=%LOCALAPPDATA%\xiaogit-desktop\cargo-target`（编译缓存不落在仓库内），
执行 `cargo build --release`，并把产物复制到 `desktop\dist\xiaogit-desktop.exe`。无需预先创建
target 目录或 `dist`，干净环境可直接跑通。

测试（与构建脚本一样把编译缓存放在 `%LOCALAPPDATA%`，不落在仓库内）：

```powershell
$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'xiaogit-desktop\cargo-target'
cargo test --manifest-path desktop\Cargo.toml
```

## 版本号

`desktop/version.json` 是唯一版本来源，不改根 `package.json`：

```json
{ "upstream": "1.1.2", "revision": 0 }
```

- `upstream`：三位版本，跟随上游 `package.json`。同步上游发版时更新它并把 `revision` 归零。
- `revision`：桌面侧修订号，仅桌面改动发版时 +1。
- 显示版本（`--version`、发布资产名）：`revision` 为 0 时为三位（`1.1.2`），否则四位（`1.1.2.1`）。
- Windows 文件版本（exe 属性中的 `FileVersion` / `ProductVersion`）：恒为四段，`revision` 填第四段
  （`1.1.2.0`、`1.1.2.1`）。

`build.rs` 读取 `version.json`，同时生成 exe 的版本资源并通过 `cargo:rustc-env` 把版本编译进二进制；
改 `version.json` 后重新构建即可，三者（文件属性、`--version`、发布资产名）保持一致。

## 发版

1. 更新 `desktop/version.json`（上游新版本 → 更新 `upstream` 并把 `revision` 置 0；仅桌面改动 → `revision` +1）。
2. 重新构建：`powershell -File desktop\tools\build.ps1`。
3. 生成资产与发布命令：

   ```powershell
   powershell -File desktop\tools\release.ps1
   ```

   脚本校验 exe 的 `--version` 与文件版本和 `version.json` 一致，复制出
   `desktop\dist\xiaogit-desktop-v<显示版本>.exe`，生成 `desktop\dist\release-notes-v<显示版本>.md`
   （注明所基于的上游提交，即本地 `main` 的提交），并打印命令但不自动创建 Release。
4. 确认后手动执行脚本打印的命令：

   ```powershell
   gh release create v<显示版本> -R CaiYan12/xiaogit "desktop\dist\xiaogit-desktop-v<显示版本>.exe" --title "v<显示版本>" --notes-file "desktop\dist\release-notes-v<显示版本>.md"
   ```

`desktop\dist\` 已 gitignore，资产与笔记不入库。
