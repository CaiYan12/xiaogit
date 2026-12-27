# AGENTS.md

小Git书（RED.git）的二次开发分支：在上游 `bigww41/xiaogit`（MIT）基础上维护本地版和桌面 App。

## Repo layout

- `public/` — 前端：`index.html`、单文件原生 JS `app.js`、`style.css`、24 个精选仓库快照 `data.json`。
- `server.mjs` — 本地服务（127.0.0.1:5178）：静态文件、`/ai`（DeepSeek 代理）、`/search`、`/images`、`/status`。
- `github.mjs` — 共享 GitHub 客户端，10 分钟内存缓存。
- `build.mjs` — 把前端内联成单文件 `docs/index.html`，同步到 `workbuddy/` 并生成 `NOTICE.md`。
- `docs/` — GitHub Pages 发布产物 + `docs/agents/` 配置。
- `dsh/`、`workbuddy/` — 宿主插件封装。
- `desktop/` — 自研 Windows 桌面版（Rust，tao+wry+内置服务，单 exe）：`src/` 外壳与内置服务、`tests/` 测试、`tools/` 构建/对照/发布脚本、`PARITY.md`（上游 JS→Rust 逐项对照）、`README.md`（运行/数据目录/环境变量/构建/发版/smoke/排障）、`version.json`（版本唯一来源）。

## Commands

- `npm ci` — 安装依赖（仅 `lucide`；`desktop/tools/parity-check.mjs` 需要）。
- `npm start` — 启动本地服务，http://127.0.0.1:5178 。
- `npm run build` — 重新生成 `docs/index.html`、`workbuddy/skills/xiaogit/xiaogit.html`、`NOTICE.md`。
- 桌面版构建：`powershell -File desktop\tools\build.ps1` → 产物 `desktop\dist\xiaogit-desktop.exe`（编译缓存 `%LOCALAPPDATA%\xiaogit-desktop\cargo-target`）。
- 桌面版测试：`$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'xiaogit-desktop\cargo-target'; cargo test --manifest-path desktop\Cargo.toml`（注入脚本测试需要 Node；默认不需要外网）。
- 桌面版对照测试：`node desktop\tools\parity-check.mjs`（需先 `npm ci` 与构建、5178 端口空闲；逐项比对 Node 本地版 ↔ Rust 内置服务，退出码 0 为一致）。
- 桌面版发版：`powershell -File desktop\tools\release.ps1`（校验 exe 版本与 `desktop\version.json`，生成资产与 notes，打印但不执行 `gh release create`）。

## Git

- `origin` = `CaiYan12/xiaogit`（自己的 fork），`upstream` = `bigww41/xiaogit`。
- `main` 镜像上游（只 `--ff-only`）；自研代码在 `desktop` 分支，只新增文件（`desktop/` 等），上游已跟踪文件一律不改。
- **同步上游**：用户说「同步上游 / sync upstream」时，严格按 `docs/agents/sync-upstream.md` 操作（快进 main → 合入 desktop → 若 server.mjs/github.mjs 有改动则按 `desktop/PARITY.md` 移植到 `desktop/src/*.rs` 并更新对照表 → 更新 `desktop/version.json`（及 `Cargo.toml`/`cli.rs` 期望版本）→ 重建 → 跑 `cargo test` 与 `node desktop/tools/parity-check.mjs` → 提交推送；发版用 `desktop\tools\release.ps1`）。同步由用户手动触发。
- 桌面版：源码在 `desktop/`（Rust，tao+wry+内置服务，单 exe）；设计与决策见 `docs/superpowers/specs/2026-12-27-xiaogit-desktop-design.md`、`docs/adr/`；术语见 `GLOSSARY.md`；构建/运行/数据目录/环境变量/smoke/排障见 `desktop/README.md`；行为对照见 `desktop/PARITY.md`。

## Constraints

- 只监听 127.0.0.1，不要暴露到公网；密钥不得写入仓库或日志。
- 项目目录含空格（`D:\Program Files\xiaogit`），在 shell 中始终加引号。
- 文件含大量中文，读写时保持 UTF-8。

## Agent skills

### Issue tracker

Issues live in GitHub Issues on `CaiYan12/xiaogit` (always pass `-R CaiYan12/xiaogit`; never the upstream). See `docs/agents/issue-tracker.md`.

### Triage labels

Default five-role vocabulary (`needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`). See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: `GLOSSARY.md` at the root, ADRs in `docs/adr/`. See `docs/agents/domain.md`.
