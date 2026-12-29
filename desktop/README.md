# 小Git书桌面版

Rust（tao + wry + 内置服务）桌面版：单 exe，前端与本地服务源码在仓库根目录。设计见
`docs/superpowers/specs/2026-12-27-xiaogit-desktop-design.md`，上游 JS → Rust 行为对照见
[`PARITY.md`](PARITY.md)，同步上游流程见 `docs/agents/sync-upstream.md`。

## 运行

双击 `desktop\dist\xiaogit-desktop.exe`（或 GitHub Release 下载的 `xiaogit-desktop-v<版本>.exe`）。
窗口加载 `http://127.0.0.1:17518/`，关闭窗口（含 Alt+F4）进程即退出；应用已在运行时再次启动会还原并聚焦已有窗口。
exe 可放在任意位置，不依赖 Node.js 或仓库目录（仅依赖系统自带的 WebView2）。

命令行开关：

- `--serve` — 只运行内置服务、不创建窗口（配合 `XIAOGIT_PORT`，供对照测试/调试）。
- `--version` — 打印显示版本（如 `1.1.2` 或 `1.1.2.1`）。
- `--license` — 打印内嵌的 lucide ISC 许可全文。
- 上游的 `--stdin-key` 未实现（设计非目标）；密钥请用设置页或 `DEEPSEEK_API_KEY` 环境变量。

## 数据目录

- `%LOCALAPPDATA%\xiaogit-desktop\webview\` — WebView2 用户数据（localStorage `xgit`、IndexedDB
  `xgit-activity`、会话），与 Chrome/Edge 完全隔离；应用 origin 固定为 `http://127.0.0.1:17518`。
- `%LOCALAPPDATA%\xiaogit-desktop\window.json` — 窗口位置、大小与最大化状态；文件缺失、损坏或窗口在屏幕外时回退到默认居中。
- 删除整个 `%LOCALAPPDATA%\xiaogit-desktop` 即清空应用数据与窗口几何（等价于重置）。
- 应用数据与配置均写在 `%LOCALAPPDATA%\xiaogit-desktop`（WebView2 用户数据由 `WebContext` 显式指定）；不写注册表。构建缓存也在该目录的 `cargo-target` 下。

## 环境变量

| 变量 | 作用 | 默认 |
| --- | --- | --- |
| `DEEPSEEK_API_KEY` | 启动时读取的密钥兜底（仅内存、不落盘）；非空时 `/status` 返回 `ready:true`，且 `/ai` 在请求体未带 `key` 时使用它 | 未设置 |
| `XIAOGIT_PORT` | 覆盖内置服务端口（仅测试/调试；正式数据按 `17518` 的 origin 保存，换端口看不到旧数据） | `17518` |
| `XIAOGIT_DEVTOOLS` | release 构建设为 `1` 时启用 WebView2 DevTools（debug 构建默认启用） | 未设置 |
| `XIAOGIT_TEST_ROUTES` | 设为 `1` 时启用测试慢路由 `/__slow`（`?ms=` 毫秒，默认 2000、上限 5000）；正常使用不要设置 | 未设置 |

## 构建

要求：Rust 工具链（MSVC，`x86_64-pc-windows-msvc`）与 Windows SDK（`rc.exe`）。Node 用于可选的
lucide 安装副本（`npm ci` 后嵌入 `node_modules/lucide`；未安装时构建回退到仓库内的
`desktop/vendor/lucide.min.js`），以及运行测试（`cargo test` 中的注入脚本测试调用 Node）和对照测试。
干净克隆的推荐顺序：`npm ci` → `build.ps1` → `cargo test` → `parity-check.mjs`。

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

测试全程不需要外网：GitHub / DeepSeek 上游由本地假服务替代；需要真实网络的用例标记了 `#[ignore]`，
默认跳过（`cargo test -- --ignored` 可手动运行，`live_deepseek_chat_completion` 需要 `DEEPSEEK_API_KEY`）。

`xiaogit-desktop.exe --serve` 只运行内置服务、不创建窗口（配合 `XIAOGIT_PORT` 覆盖端口，供对照测试/调试用）。

### 对照测试（Node 本地版 ↔ Rust 内置服务）

`desktop/tools/parity-check.mjs` 并排启动上游 Node 本地版（`node server.mjs`，127.0.0.1:5178）与桌面版
Rust 内置服务（`xiaogit-desktop.exe --serve`，`XIAOGIT_PORT` 指定空闲端口），逐项比对 `/status`、
5 个静态资源字节与 `Content-Type`、`/search`、`/images`、`/ai` 的错误路径，以及设置
`DEEPSEEK_API_KEY` 时 `/status` 的 `ready` 状态。`/search` 的结果值易变，只比对结构与字段类型。

前置：已 `npm ci`（本地版 `/icons.js` 取自 `node_modules/lucide`）、已运行 `build.ps1`、5178 端口空闲。

```powershell
node desktop\tools\parity-check.mjs
# 可选：--exe <path> 指定可执行文件；--rust-port <n> 指定 Rust 端口（默认自动选空闲端口）
```

逐项输出 `PASS` / `DIFF` / `UNVERIFIED`（差异含状态码、响应头、响应体摘要），末尾给出汇总；退出码 `0` 全部一致，
`1` 存在差异，`2` 环境或启动失败或正常路径未验证。走真实网络的正常用例（`/search`、`/images` 的配图）要求两端都返回 200；
两端返回相同的非 200 且正文一致（如 GitHub 不可达 → 502）时记为 `UNVERIFIED`，不计为 `PASS`。同步上游后必须运行一次；用例与上游规则的逐项对应见 [`PARITY.md`](PARITY.md)。

## 手动验收清单（smoke）

发版前在干净的桌面环境按顺序勾选。前置：

- 已执行 `powershell -File desktop\tools\build.ps1`，测试对象为 `desktop\dist\xiaogit-desktop.exe`。
- 关闭现有小Git书实例；验证首次启动前先备份或删除 `%LOCALAPPDATA%\xiaogit-desktop`（含 `webview\` 与 `window.json`）。
- 默认浏览器为 Chrome/Edge（验证外链）；除注明外均在未设置 `DEEPSEEK_API_KEY` 的环境下进行。

### 启动与基础浏览

- [ ] **启动底色一致**：双击 exe，窗口出现到页面渲染期间底色为白色（与上游 `body` 背景一致）；标题栏显示「小Git书」。
- [ ] **发现页**：默认进入「发现」，项目卡片、配图与标签正常显示；页面加载后标题变为「小Git书 · 发现开源好物」。
- [ ] **换一批**：点顶部「换一批」，新项目追加到顶部并出现「上次看到这里」分界；离开再回到发现页可接着看。
- [ ] **搜索**：在搜索框输入 `rust` 回车（或按 `/` 聚焦搜索框）有结果；输入 `#robotics` 等标签关键词也有结果。
- [ ] **自定义标签/热榜**（可选）：新建自定义标签可打开并「换一批」；热榜可切换近期榜。

### 数据持久化

- [ ] **收藏与记录重启保留**：收藏 1 个项目并浏览几个项目详情后关闭窗口；重新启动后「收藏」中该项目仍在，「我的」与浏览记录仍在，上次所在页面与位置恢复。
- [ ] **数据目录隔离**：确认数据位于 `%LOCALAPPDATA%\xiaogit-desktop\webview\`（不与 Chrome/Edge 混用），应用 origin 始终为 `http://127.0.0.1:17518`。

### 外链、分享与剪贴板

- [ ] **外链交浏览器**：在项目详情点击 GitHub 仓库链接或作者主页，系统默认浏览器打开对应页面，应用窗口不跳转。
- [ ] **分享复制**：点「分享项目」→「复制地址」，显示「仓库地址已复制」，粘贴到记事本得到 `https://github.com/<owner>/<repo>`；点「复制提示词」显示「安装提示词已复制」，粘贴内容完整。

### 导出下载

- [ ] **导出推荐脚本全流程**：设置页点「导出推荐脚本」弹出原生「另存为」对话框（默认目录为系统下载目录，文件名 `xiaogit-recommend.mjs`）；确认保存后底部出现导出进度条，完成后变为导出提示并显示保存路径，约 3 秒后消失；打开文件确认是有效的推荐脚本。
- [ ] **导出频道/榜单脚本**：自定义标签页或热榜页点「导出脚本」，同样弹出另存为（`xiaogit-channel.mjs` / `xiaogit-board.mjs`），进度条与提示正常。
- [ ] **取消另存为**：再次点「导出推荐脚本」，在另存为对话框点「取消」；不产生文件，不出现进度条与导出提示。
- [ ] **连续导出**：取消后再点「导出推荐脚本」仍能弹出另存为对话框（同一页面多次导出不被 WebView2 拦截）。

### 生命周期与窗口

- [ ] **关窗无残留**：点关闭按钮或 Alt+F4 后进程立即退出；任务管理器无 `xiaogit-desktop.exe` 残留，`netstat -ano | findstr 17518` 无监听。
- [ ] **二次启动聚焦**：应用运行时（可最小化或置于其他窗口后）再次双击 exe；不出现第二个窗口，已有窗口还原、聚焦并置前，第二个进程立即退出。
- [ ] **窗口几何恢复**：移动并调整窗口大小（非最大化）后关闭重启，恢复上次位置和大小；最大化后关闭重启仍最大化，还原后回到之前的普通几何；把 `window.json` 改成屏幕外坐标（如 `"x": 99999`）后重启，窗口回退到主屏居中。
- [ ] **最小尺寸**：把窗口拖到小于 960×600 时尺寸被限制在最小值。
- [ ] **端口占用报错**：用其他程序占用 17518（如 `node -e "require('net').createServer().listen(17518,'127.0.0.1')"`）后启动 exe，弹出中文错误对话框并退出，不改端口、不残留进程。

### 调试开关与无密钥状态

- [ ] **devtools 开关**：release 默认不启用 devtools（右键/快捷键无法打开开发者工具）；设置 `XIAOGIT_DEVTOOLS=1` 后启动（PowerShell：`$env:XIAOGIT_DEVTOOLS='1'; .\desktop\dist\xiaogit-desktop.exe`），右键出现「检查」并可打开 DevTools。
- [ ] **无密钥状态**：未设置 `DEEPSEEK_API_KEY` 时 `http://127.0.0.1:17518/status` 返回 `{"ready":false}`；设置页「模型连接」显示「可使用下方密钥」，不填密钥点「保存并测试连接」提示「请先在设置中填写 API Key」且不崩溃。
- [ ] **有密钥状态**（可选）：设置 `DEEPSEEK_API_KEY` 启动后 `/status` 返回 `{"ready":true}`，设置页显示「本地服务已配置密钥」；填写有效密钥（或使用环境变量）点「保存并测试连接」提示「连接成功」。

## 故障排查

- **启动弹出「无法监听 127.0.0.1:17518（端口已被其他程序占用）」**：应用不会改端口。先确认是否已有小Git书实例在运行；否则用 `netstat -ano | findstr 17518` 找到占用进程并关闭后重试。
- **页面空白 / 显示异常 / 数据想重置**：关闭应用后删除 `%LOCALAPPDATA%\xiaogit-desktop` 再启动；需要看控制台时用 `$env:XIAOGIT_DEVTOOLS='1'; .\desktop\dist\xiaogit-desktop.exe` 启动并打开 DevTools。
- **密钥不生效**：确认 `DEEPSEEK_API_KEY` 在启动进程前设置且非空，访问 `http://127.0.0.1:17518/status` 应返回 `{"ready":true}`；环境变量只在启动时读取，修改后需重启应用。
- **外链没有用系统浏览器打开 / 复制失败**：确认默认浏览器为 Chrome 或 Edge；外链由外壳交给 `ShellExecuteW`，剪贴板读与连续自动下载已由权限回调放行。
- **改了 `public/*` 或 `desktop/src/*` 后行为没变**：前端资源编译期嵌入，必须重新运行 `powershell -File desktop\tools\build.ps1`。
- **构建报错找不到链接器 / `rc.exe`**：安装 MSVC Build Tools 与 Windows SDK；编译缓存在 `%LOCALAPPDATA%\xiaogit-desktop\cargo-target`，可整体删除后重试。按本文命令（`build.ps1` 或设置 `CARGO_TARGET_DIR`）执行时仓库内不会产生 `target/`；直接裸跑 `cargo` 会在 `desktop/target` 生成目录（已在 `desktop/.gitignore` 忽略，但建议删掉）。
- **对照测试提示缺少 lucide**：在仓库根运行 `npm ci`；提示 5178 被占用：关闭 `npm start` 或其它占用 5178 的进程。
- **`release.ps1` 报版本不一致**：改完 `desktop/version.json` 后先重新运行 `build.ps1`；脚本会校验 exe 的 `--version` 与 Windows 文件版本。
- **`--version` / `--license` 在终端看不到输出**：exe 是 GUI 子系统程序，从终端运行时会附着父控制台；在 PowerShell 中可用 `.\desktop\dist\xiaogit-desktop.exe --version | Out-String` 捕获输出。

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

`desktop\dist\` 已 gitignore，资产与笔记不入库。同步上游时的版本更新步骤见 `docs/agents/sync-upstream.md`。
