# 同步上游（Sync Upstream）操作手册

> 给任何会话 / 任何 agent：用户说「同步上游」「sync upstream」「上游更新了」时，**按本文件执行**。同步由用户主动触发，不要自行定时同步。

## 约定

- `origin` = `CaiYan12/xiaogit`（自己的 fork）；`upstream` = `bigww41/xiaogit`。
- `main` = **上游镜像**，只允许快进（`--ff-only`），永远不放任何自研提交。
- `desktop` = 自研分支，只新增文件（`desktop/`、`AGENTS.md`、`GLOSSARY.md`、`docs/agents/`、`docs/adr/`、`docs/superpowers/`）。上游不会改这些路径，所以合并应**永远无冲突**。
- 若合并真的出现冲突：说明某个上游已跟踪文件被本地改过。**不要**替用户裁决冲突——用 `git status` 找出被改的上游文件，`git checkout upstream/main -- <该文件>` 恢复成上游版本（自研逻辑必须放到 `desktop/` 等新增路径下），再继续。
- 工作目录含空格：`D:\Program Files\xiaogit`，命令里加引号。
- 行为对照表（上游 JS → Rust 模块）在 `desktop/PARITY.md`；桌面版构建/测试/运行/发版说明在 `desktop/README.md`。

## 步骤

```powershell
Set-Location "D:\Program Files\xiaogit"

# 1. 抓取上游并看清差异（本地 main 即上次同步到的上游提交）
git fetch upstream --prune
git log --oneline main..upstream/main            # 上游新增提交
git diff --stat main..upstream/main              # 哪些文件变了

# 2. 快进 main（上游镜像）并推送
git switch main
git merge --ff-only upstream/main
git push origin main
# （等价网页操作：fork 页 “Sync fork”；或 gh repo sync CaiYan12/xiaogit -b main）

# 3. 把 main 合入 desktop 分支
git switch desktop
git merge main
```

## 判断是否需要移植服务端改动

看第 1 步 `git diff --stat`：

- **只改了 `public/*`、`README.md`、`docs/*`、`dsh/`、`workbuddy/`**：无需改 Rust；其中只有 `public/*` 在编译期嵌入，改了它才需要重新构建（其余文件不影响桌面版产物）。
- **改了 `server.mjs` / `github.mjs`**：按 `desktop/PARITY.md` 的逐项对照表把差异移植到 `desktop/src/server.rs`、`github.rs`、`ai.rs`（出网/缓存规则在 `github.rs` 与 `ai.rs`），并：
  1. 更新 `desktop/PARITY.md` 中对应条目为新的上游行为（若「已知差异」不再成立则删除）。
  2. 在 `desktop/tests/` 补/改测试；若涉及可观测 HTTP 契约，在 `desktop/tools/parity-check.mjs` 加用例。
- **`public/index.html` 新增或改名了静态资源**：同步 `desktop/src/server.rs` 的 `static_asset` + `include_bytes!`，以及 `desktop/build.rs` 的 `rerun-if-changed` 列表。
- **改了 `build.mjs`**：只影响在线单文件版；确认是否同时改了 `public/*` 或服务契约。

## 版本号

- `desktop/version.json` 的 `"upstream"` 跟随上游根 `package.json` 的 `version`（如上游 `1.2.0` → 写成 `{"upstream":"1.2.0","revision":0}`，桌面修订归零）。
- 上游 `package.json` 版本变化时，同时更新：
  - `desktop/Cargo.toml` 的 `[package] version`（下次构建会更新 `desktop/Cargo.lock`）；
  - `desktop/tests/cli.rs` 中 `version_flag_prints_display_version` 的期望版本。
- 仅桌面侧改动导致发版时 `"revision"` 加 1（显示版本 `1.2.0.1`）。规则见 `desktop/README.md`「版本号」与设计文档。
- **不要修改上游根 `package.json`**。

## 构建、测试与对照

```powershell
# 4. 重新构建（public/* 与 lucide 在编译期嵌入，必须重建）
powershell -File desktop\tools\build.ps1

# 5. Rust 测试（默认不需要外网；注入脚本测试需要 Node）
$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'xiaogit-desktop\cargo-target'
cargo test --manifest-path desktop\Cargo.toml

# 6. 对照测试（前置：已 npm ci、已构建、5178 端口空闲；退出码 0 才算一致）
node desktop\tools\parity-check.mjs
```

- 未执行过 `npm ci` 时先在仓库根运行 `npm ci`。
- `parity-check.mjs` 会并排启动 `node server.mjs`（5178）与 `xiaogit-desktop.exe --serve`（自动选空闲端口，或 `--rust-port <n>`），逐项比对静态资源、`/status`、`/search`、`/images`、`/ai` 错误路径与密钥场景。
- 需要发版时，按 `desktop/README.md`「手动验收清单（smoke）」在干净桌面环境走一遍。

## 收尾

```powershell
# 7. 检查并提交（只应有 desktop/ 等新增路径下的改动）
git status --short
git add desktop AGENTS.md GLOSSARY.md docs/agents docs/adr docs/superpowers
git commit -m "Sync upstream <上游最新短哈希> into desktop"
git push origin desktop
```

## 发布 Release（仅用户要求发版时）

```powershell
# 8. 生成资产与 release notes（脚本校验 exe 的 --version / 文件版本与 version.json 一致，但不自动创建 Release）
powershell -File desktop\tools\release.ps1

# 9. 执行脚本打印的 gh release create 命令（示例）
gh release create "v<显示版本>" -R CaiYan12/xiaogit "desktop\dist\xiaogit-desktop-v<显示版本>.exe" --title "v<显示版本>" --notes-file "desktop\dist\release-notes-v<显示版本>.md"
```

## 红线

- 不向 `upstream` 推送（`git push upstream …` 永不执行）。
- 不在 `main` 提交自研代码。
- `gh issue` / `gh pr` / `gh release` 一律 `-R CaiYan12/xiaogit`。
- 不修改上游已跟踪文件；所有桌面相关新内容只放在新增路径。
