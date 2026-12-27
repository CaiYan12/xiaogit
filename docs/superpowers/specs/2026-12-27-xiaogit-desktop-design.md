# 小Git书桌面版（xiaogit-desktop）设计文档

日期：2026-12-27 ｜ 状态：已与用户逐条确认（grilling 两轮 + 追问）｜ 分支：`desktop`

## 目的

在 fork `CaiYan12/xiaogit` 上独立维护一个 Windows 桌面版：双击一个约 4–6MB 的 `.exe` 即打开「小Git书」本地版全部功能，关闭窗口即退出，不依赖 Node.js、不依赖仓库目录、不依赖安装目录，可直接作为 GitHub Release 资产分发（`xiaogit-desktop-v{版本}.exe`）。

## 目标 / 非目标

**目标**
- 单 exe 自包含：外壳 + 内置服务 + 嵌入前端，零外部运行时（仅系统自带 WebView2）。
- 行为与上游本地版（`npm start`）等价：静态页、`/status`、`/search`、`/images`、`/ai`、10 分钟缓存与全部过滤/限制规则。
- 生命周期与 Electron 一致：关窗即退出，无后台残驻、无孤儿进程（纯单进程天然满足）。
- 对上游已跟踪文件零修改：所有改动只落在新增路径，`git merge upstream/main` 永远无冲突。
- 数据持久化在独立于 Chrome 的位置，跨重启保留收藏、记录、设置。

**非目标**
- 不做安装程序、不写注册表、不做开机自启、不做系统托盘。
- 不做自动更新、不做代码签名、不做 macOS/Linux 版。
- 不改上游前端/服务代码来迁就外壳；不把桌面改动 PR 回上游（除非用户日后要求）。
- 不实现 `--stdin-key`（GUI 无此场景）；保留 `DEEPSEEK_API_KEY` 环境变量兜底。

## 约束（已核实的事实）

- 本机：Windows 11，Node 26（仅供对照测试与 `npm ci`），Rust 1.98 + MSVC 链接器 + Windows SDK `rc.exe`，WebView2 运行时 159.x 已装，默认浏览器 Chrome。
- 仓库路径含空格：`D:\Program Files\xiaogit`，脚本中一律加引号。
- 上游：`bigww41/xiaogit`，MIT（Copyright (c) 2026 bigww41）；`package.json` 版本 `1.1.2`；分支 `main`。
- 前端是原生 JS：`public/app.js`（IndexedDB `xgit-activity`、localStorage `xgit`、`navigator.clipboard.writeText`、Blob `<a download>`、`pagehide`/`visibilitychange`），`public/index.html` 引用 `/style.css`、`/icons.js`、`/app.js`（模块脚本）。
- 上游服务 `server.mjs` 固定 `127.0.0.1:5178`；`github.mjs` 被 Node 服务与 `build.mjs` 单文件构建共用。

## 方案取舍（为什么是 A2）

| 方案 | 结论 |
| --- | --- |
| Electron | 否决：体积 200MB+，用户认为过于臃肿。 |
| Chrome/Edge `--app` + 独立 profile 等窗口退出后停服务 | 否决：用户认为不可行，要真正的应用进程模型。 |
| Node 子进程 + Rust 外壳（A1） | 否决：exe 小但依赖系统 Node 与仓库目录，无法真正单文件交付。 |
| **纯 Rust 单 exe（A2，采用）** | 单文件 4–6MB、无外部依赖；代价是手工移植约 180 行 JS 服务逻辑（已记录对照表，另有对照测试兜底）。 |

对应 ADR：[`docs/adr/0001-rust-single-exe-desktop-shell.md`](../adr/0001-rust-single-exe-desktop-shell.md)、[`docs/adr/0002-zero-upstream-diff-fork-strategy.md`](../adr/0002-zero-upstream-diff-fork-strategy.md)、[`docs/adr/0003-fixed-port-17518-origin.md`](../adr/0003-fixed-port-17518-origin.md)。

## 架构（单进程）

```
xiaogit-desktop.exe
├── 主线程：tao 事件循环 + 窗口（原生标题栏），wry WebView2 加载 http://127.0.0.1:17518/
├── 服务线程：tiny_http 绑定 127.0.0.1:17518（只监听回环）
│   ├── 静态资源（include_bytes! 嵌入：index.html / app.js / style.css / data.json / lucide.min.js）
│   ├── /status、/ai（ureq + SChannel → api.deepseek.com）
│   └── /search、/images（ureq + SChannel → api.github.com / raw.githubusercontent.com，10 分钟内存缓存）
└── 注入脚本（with_initialization_script）：导出进度条 + 完成提示（Shadow DOM，命名空间 __xiaogitDesktop）
```

### 工程结构

```
desktop/
  Cargo.toml            name = "xiaogit-desktop"，version 跟随上游 package.json（三位 semver）
  build.rs              嵌入 public/* 与 lucide；生成 Windows 版本资源；rerun-if-changed
  version.json          版本唯一来源（upstream 三位版本 + desktop revision）
  icon.ico              由 public/index.html 彩虹猫 logo 生成（多尺寸 PNG-in-ICO）
  icon-32.rgba          窗口/任务栏运行时图标（32×32 RGBA）
  vendor/lucide.min.js  仓库已含 lucide 时的回退副本（ISC，附 LICENSE）
  src/main.rs           入口：CLI 开关（--serve/--version/--license）、单实例互斥量、端口绑定、窗口创建、事件循环、窗口几何持久化
  src/server.rs         路由、Host/Origin/Content-Type 校验、静态资源、/status、/focus、测试慢路由 /__slow
  src/github.rs         /search、/images 移植（github.mjs）与 10 分钟缓存
  src/ai.rs             /ai 代理（DeepSeek）
  src/shell.rs          导航/外链分类、devtools 开关、权限回调（纯逻辑）
  src/download.rs       导出下载纯逻辑（另存为初值、IPC 文件名、脚本调用串）
  src/download_ui.js    注入脚本（进度条/提示/a[download] 兜底上报）
  src/win.rs            原生另存为对话框、ShellExecuteW 打开外链、下载目录、IsZoomed、窗口句柄（HWND，作为对话框 owner）
  src/window_state.rs   窗口几何持久化与数据目录规则
  src/lucide.rs         lucide 资源定位（node_modules 优先，vendor 回退）
  src/version.rs        版本格式化（显示版本与 Windows 四段版本）
  tests/                Rust 集成/单元测试（含 Node 跑的 download_ui 脚本测试）
  tools/build.ps1       设 CARGO_TARGET_DIR=%LOCALAPPDATA%\xiaogit-desktop\cargo-target，cargo build --release，复制 exe 到 desktop/dist/
  tools/parity-check.mjs  Node↔Rust 对照测试
  tools/release.ps1     校验 exe 版本、生成发布资产与 release notes（不自动创建 Release）
  tools/gen-icon.mjs    由页面 logo 生成 icon.ico / icon-32.rgba
  README.md             运行/数据目录/环境变量/构建/发版/smoke/排障（不修改上游 README）
  PARITY.md             JS→Rust 逐函数对照表 + 上游改动检查清单
  dist/                 构建产物（gitignore）：xiaogit-desktop.exe、发布资产与 notes
  .gitignore            /dist
```

构建输出目录放在仓库外（`%LOCALAPPDATA%\xiaogit-desktop\cargo-target`），仓库内不留 `target/`。

### 端口与 origin

- 固定 `127.0.0.1:17518`（`XIAOGIT_PORT` 环境变量仅用于对照测试/调试覆盖）。origin `http://127.0.0.1:17518` 必须稳定：localStorage/IndexedDB 按 origin 隔离，端口变了数据就丢。
- 绑定失败时：若命名互斥量显示本应用实例已存在 → `POST /focus` 让其置前，自己退出；否则 `MessageBoxW` 报错后退出。不复用其它进程的服务。

### 路由与规则（与上游逐条对齐）

通用：仅 `127.0.0.1` 监听；`Host` 必须等于 `127.0.0.1:<port>` 且 `Sec-Fetch-Site != cross-site`，否则 403；JSON 响应 `Content-Type: application/json` + `Cache-Control: no-store`；其余 404 `{}`；未捕获错误 → 502 `{"error": "网络请求失败，请稍后再试"}`（GitHub 错误保留 `GitHub…` 文案）。

- 静态：`/`→index.html、`/app.js`、`/style.css`、`/data.json`、`/icons.js`（lucide）；`Content-Type` 加 `; charset=utf-8`。
- `GET /status` → `{ready: bool}`（`ready` = 启动时 `DEEPSEEK_API_KEY` 非空）。
- `POST /ai`：非 POST / `Origin` 非本 origin 或 `Content-Type` 非 `application/json` → 403；请求体 > 35000 字节 → 413；`{messages, key}`，密钥取 `key` 或环境变量，皆无 → 401 `{"error":"请先在设置中填写 API Key"}`；转发 `https://api.deepseek.com/chat/completions`：`model: deepseek-flash`、`thinking: {type: disabled}`、`max_tokens: 600`、35s 超时、`Authorization: Bearer …`；上游非 2xx → 同状态码 `{"error":"DeepSeek 请求失败（<status>），请检查密钥、余额或网络"}`；成功 → `{text: choices[0].message.content, model, tokens: usage.total_tokens, reasoning: !!choices[0].message.reasoning_content}`。
- `GET /search`：`q` 去空白截 160 字符，缺省 `stars:>2000`；`page` 取整数钳制到 1..40；请求 `https://api.github.com/search/repositories?per_page=24&page=N&sort=stars&q=<urlencode(q + " archived:false")>`；结果映射 `{id: full_name, stars: stargazers_count, lang: language, title: name, desc: description||"", topics, branch: default_branch, imgs: []}`；非 2xx → `GitHub 暂时无法返回数据（<status>）`。
- `GET /images`：`id` 须匹配 `^[\w.-]+/[\w.-]+$`、`b` 须匹配 `^[-\w.]+$`，否则 `[]`；base = `https://raw.githubusercontent.com/<id>/<b>/`；取 `README.md`，失败回退 `readme.md`；正则 `!\[[^\]]*\]\(<?([^ )>]+)|<img[^>]*?\bsrc=["']([^"']+)` ；过滤 `/badge|shields|logo|icon|\.svg|actions|sponsor|travis|avatar/i`；相对地址按 base 解析（去前导单斜杠）；仅保留 `https:` 且主机匹配 `(^|\.)(github\.com|githubusercontent\.com)$`；`/blob/`→`/raw/`；去重取前 6。
- 缓存：按 URL 键存 10 分钟，上限 150 条，超限淘汰最旧；出网超时 12s（`/ai` 35s）；请求头带 `User-Agent: xiaogit-desktop/<version>` 与 `Accept: */*`、不带凭据。
- 内部：`POST /focus` —— 仅本机、无 Origin 或 Origin 为本 origin 时接受，用于单实例唤出窗口。
- 仅测试：`GET /__slow?ms=N` —— 仅在 `XIAOGIT_TEST_ROUTES=1` 时启用（默认 2000ms、上限 5000ms），供并发/超时测试；正常使用返回 404。

### 窗口与生命周期

- 原生标题栏；初始 1280×860、最小 960×600、首次居中；窗口底色 `#f5f5f7` 防白闪；标题跟随 `document.title`。
- 几何记忆：`%LOCALAPPDATA%\xiaogit-desktop\window.json`（位置/大小/最大化），关闭时保存、启动时校验仍在可见屏幕内。
- 关窗（含 Alt+F4）→ 置退出标志 → 事件循环结束 → 进程退出（服务线程随进程结束）。
- 单实例：命名互斥量 `Local\xiaogit-desktop`；已有实例 → `POST /focus`（还原 + 聚焦 + 置前）→ 退出。
- 图标：窗口/任务栏运行时图标用 32×32 的 `icon-32.rgba`，exe 资源图标用 `icon.ico`（两者由 `tools/gen-icon.mjs` 从页面左上角彩虹猫 SVG 裁 44×44 方图光栅化生成）。

### 外链、导航、调试

- `with_navigation_handler`：只允许 `http://127.0.0.1:<port>` 开头的地址；其它 http/https → `ShellExecuteW` 用系统默认浏览器打开并拒绝导航；其他协议拒绝。
- `with_new_window_req_handler`：http/https 外链同上交系统浏览器，返回拒绝新窗。
- devtools：debug 构建启用；release 仅 `XIAOGIT_DEVTOOLS=1` 时启用。保留默认右键菜单。
- `navigator.clipboard.writeText`：依赖 127.0.0.1 属安全上下文；实际实现用 `with_clipboard(true)` + `with_permission_handler` 放行剪贴板读（`ClipboardRead`），并同时放行 `AutomaticDownloads`，避免连续导出脚本时 WebView2 静默拦截第二次下载；其余权限走默认流程。

### 下载（导出脚本）UX —— 零上游改动

页面现有实现：`public/app.js:2141-2157` 用 `Blob + <a download>` 导出 `xiaogit-recommend.mjs` / `xiaogit-board.mjs` / `xiaogit-channel.mjs`。壳侧处理：

1. `with_download_started_handler(url, &mut path) -> bool`：以 WebView2 给出的建议路径（系统「下载」目录 + 建议文件名）为初值弹出原生「另存为」对话框；取消返回 `false`；确认则赋绝对路径并返回 `true`，同时通知注入脚本显示不确定进度条（细胶囊，视觉模仿 `#toast`）。
2. `with_download_completed_handler(url, path, ok)`：成功 → 隐藏进度条并提示「已保存到 <path>」（约 3 秒后消失）；失败 → 提示「导出失败」。进度条最短显示 400ms 保证可见。壳按下载 URI 把每次开始与完成回调配对并分配编号（`PendingDownloads`），每次导出独立计时；交叠导出时等最后一个完成再显示提示，同批中有失败则显示「导出失败」（失败优先于成功）。
3. 注入脚本：`with_initialization_script` 注入自包含脚本，命名空间 `window.__xiaogitDesktop`，Shadow DOM 自建节点与样式，不读不写页面 `#toast` 与任何页面 id/class；壳用 `evaluate_script` 驱动 `__xiaogitDesktop.downloadStart(id)` / `downloadDone(id, ok, path)`。
4. 兜底（smoke 验证若 blob 下载拿不到建议文件名）：注入脚本监听 `a[download]` 点击并用 `with_ipc_handler` 把文件名上报给壳。仍然不碰上游文件。
5. wry 0.58.2 不暴露字节级进度；导出物是内存 Blob（几 KB），瞬时完成，故用不确定进度条。将来若需下载大文件再经 WebView2 `DownloadOperation` 取真实进度。

### 数据与配置位置

- `%LOCALAPPDATA%\xiaogit-desktop\webview\`：WebView2 用户数据（localStorage `xgit`、IndexedDB `xgit-activity`、会话），经 `WebContext::new(Some(dir))` 指定；与 Chrome/Edge 完全隔离；删此目录即清空应用数据。
- `%LOCALAPPDATA%\xiaogit-desktop\window.json`：窗口几何。
- 环境变量：`DEEPSEEK_API_KEY`（密钥兜底，启动时读取，仅内存）、`XIAOGIT_PORT`（覆盖端口）、`XIAOGIT_DEVTOOLS=1`（release 开 devtools）、`XIAOGIT_TEST_ROUTES=1`（仅测试：启用 `/__slow`）。

### 版本与发布

- 三位版本跟随上游根 `package.json`（初始 `1.1.2`）；上游发版 → 同步新版本并把桌面修订归零。
- 仅桌面侧改动 → 桌面修订 +1：显示版本 `1.1.2.1`、`1.1.2.2`……（Windows `FILEVERSION`/`PRODUCTVERSION` 四段：`1,1,2,1`），存放在 `desktop/version.json`（`{"upstream":"1.1.2","revision":0}`）由 `build.rs` 读取；不修改根 `package.json`。
- exe 资源：`FileDescription=小Git书`、`ProductName=小Git书`、`OriginalFilename=xiaogit-desktop.exe`。
- 产物流向：`tools/build.ps1` → `desktop\dist\xiaogit-desktop.exe`（gitignore）；发版用 `tools/release.ps1` 校验版本并复制为 `xiaogit-desktop-v{显示版本}.exe`、生成 release notes，然后手动执行其打印的 `gh release create v{显示版本} -R CaiYan12/xiaogit …` 命令；release notes 注明所基于的上游提交。
- 快捷方式：`tools/create-shortcuts.ps1` 未实现（见文末「实现偏离记录」）；用户可直接双击 exe 或自行创建快捷方式。

### 尺寸预算（release: lto="thin", strip, opt-level="s", panic="abort", codegen-units=1）

tao+wry+webview2 绑定 ≈ 2.5–3.5MB；ureq+SChannel、tiny_http、regex、serde_json、windows-sys ≈ 1–2MB；嵌入资源 ≈ 0.66MB。目标 ≤ 6MB。

### 上游同步方式

见 [`docs/agents/sync-upstream.md`](../agents/sync-upstream.md)（唯一权威步骤与行为移植清单）。要点：`main` 永远只做上游镜像快进；`desktop` 分支只新增文件；上游改 `server.mjs`/`github.mjs` 时手工移植到 `desktop/src/*.rs` 并跑 `tools/parity-check.mjs`。

## 验证

1. **对照测试** `node desktop/tools/parity-check.mjs`：同机起上游 Node 服务（5178）与 Rust 服务（`xiaogit-desktop.exe --serve`，`XIAOGIT_PORT` 由脚本自动选空闲端口，可用 `--rust-port` 指定），比对 `/status`、5 个静态资源字节与 `Content-Type`、`/search`、`/images` 的响应与错误路径（`/ai` 无密钥 401、非法请求 403/413/502），以及设置 `DEEPSEEK_API_KEY` 时 `/status` 的 `ready` 状态。
2. **Rust 单测**：`/images` 正则与过滤、`/search` 查询拼装与 page 钳制、缓存 TTL/上限、请求体上限。
3. **手动 smoke**（清单写入 `desktop/README.md`）：启动无白闪、标题正确、发现页/搜索/换一批正常、收藏与浏览记录重启后仍在、外链交 Chrome、分享复制、导出脚本出现另存为→进度条→完成提示、取消另存为不落盘、关窗后进程树无残留、二次启动聚焦旧窗、重启恢复窗口几何、`XIAOGIT_DEVTOOLS=1` 开 devtools、无 `DEEPSEEK_API_KEY` 时设置页状态正常。
4. **风险点优先验证**：blob 下载的建议文件名；`navigator.clipboard.writeText`；IndexedDB/localStorage 自定义数据目录跨重启持久；ureq+SChannel 对 api.github.com / api.deepseek.com 的 TLS。

## 构建

```powershell
npm ci                                              # 仅需一次：lucide 资源与对照测试前置（无则用 desktop/vendor 副本）
powershell -File desktop\tools\build.ps1             # CARGO_TARGET_DIR 指向 %LOCALAPPDATA%，产物复制到 desktop\dist\
```

## 实现偏离记录

2026-12-27 文档收尾（#11）时核对实现与设计的差异，均记录如下：

- **快捷方式脚本未实现**：设计中的 `tools/create-shortcuts.ps1` 未落地；不自动创建桌面/开始菜单快捷方式，exe 可直接运行。
- **新增模块/文件**：`src/shell.rs`、`src/download.rs`、`src/window_state.rs`、`src/version.rs`、`src/lucide.rs`、`icon-32.rgba`、`version.json`、`tests/`、`tools/release.ps1`、`tools/gen-icon.mjs`、`vendor/LICENSE`（`src/download_ui.js` 与 `PARITY.md` 已在原设计结构中）。
- **CLI 开关**：`--serve`（无窗口运行内置服务）、`--version`、`--license`（打印内嵌 lucide ISC 许可）为设计外新增；`--stdin-key` 仍未实现。
- **测试慢路由**：`GET /__slow` 仅在 `XIAOGIT_TEST_ROUTES=1` 时启用，用于并发/超时测试，正常使用返回 404。
- **权限回调**：放行 `ClipboardRead` 与 `AutomaticDownloads`（连续导出脚本时 WebView2 会拦截第二次自动下载），而非仅在剪贴板写被拒时兜底。
- **对照测试端口**：Rust 侧由 `parity-check.mjs` 自动选择空闲端口经 `XIAOGIT_PORT` 传入（不再固定 17518）。
- **发版流程**：手工复制 exe 的命令改为 `tools/release.ps1`（校验 `--version`/文件版本与 `version.json` 一致、生成资产与 release notes，打印但不执行 `gh release create`）。
- **运行时图标**：窗口/任务栏运行时图标用 `icon-32.rgba`（32×32），exe 资源图标用 `icon.ico`；两者由 `tools/gen-icon.mjs` 从同一份 44×44 标志生成。
- **上游差异**：`/search` 的 `page` 钳制、缓存容量等边缘差异见 `desktop/PARITY.md`「已知差异」。
