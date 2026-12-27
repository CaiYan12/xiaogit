# 桌面版行为对照（PARITY）

上游本地版的服务逻辑在 `server.mjs`（HTTP 路由与规则）和 `github.mjs`（`/search`、`/images` 与缓存）。
桌面版不运行 Node，这些逻辑手工移植在 `desktop/src/`。本文件是逐项对照表：**上游改了哪里 → 要检查 / 移植哪里**。

- 对照基线：上游 `bigww41/xiaogit` `package.json` 版本 `1.1.2`（`main` 分支）。
- 验证手段：`desktop/tools/parity-check.mjs`（Node 本地版 ↔ Rust 内置服务逐项比对）与 `desktop/tests/` 下的 Rust 测试。
- 同步流程：见 [`docs/agents/sync-upstream.md`](../docs/agents/sync-upstream.md)。
- 桌面版新增、上游不存在的接口与规则见「桌面版新增」；与上游的边缘差异见「已知差异」。

## 1. `server.mjs`

### 1.1 启动与配置

| 上游（`server.mjs`） | 行为 | Rust 对应 | 备注 |
| --- | --- | --- | --- |
| `process.chdir(...)` | 以仓库根为基准读取静态文件 | 无运行时路径：`desktop/src/server.rs` 的 `include_bytes!` 编译期嵌入 `public/*`；`desktop/build.rs` + `desktop/src/lucide.rs` 选择并嵌入 `icons.js` 与许可 | 改前端后必须重新构建 |
| `secret = process.env.DEEPSEEK_API_KEY \|\| ""` | 启动时读取密钥，空串视为未设置 | `desktop/src/main.rs::env_api_key` → `server.rs::Options.api_key` / `Context.api_key` | 仅内存、不落盘；`/status` 与 `/ai` 兜底共用 |
| `--stdin-key` | 从 stdin 读第一行密钥 | 未实现 | 设计非目标（GUI 无此场景） |
| `host = "127.0.0.1:5178"`、`listen(5178, "127.0.0.1")` | 只监听回环地址；Host 期望值 | `server.rs::DEFAULT_PORT` = `17518`（ADR-0003）、`parse_port` / `configured_port`（`XIAOGIT_PORT`）、`bind`（仅 `127.0.0.1`）；`main.rs::run` 先绑定再建窗口 | 端口差异是有意的（稳定应用 origin）；Host 期望值为实际绑定端口 |

### 1.2 通用请求处理

| 上游（`server.mjs`） | 行为 | Rust 对应 | 备注 |
| --- | --- | --- | --- |
| `files` 映射 | 5 个静态路由：`/`、`/app.js`、`/style.css`、`/data.json`、`/icons.js`；按扩展名定 `Content-Type` | `server.rs::static_asset`、常量 `INDEX_HTML` / `APP_JS` / `STYLE_CSS` / `DATA_JSON` / `ICONS_JS` | 路径匹配忽略查询串；`/icons.js` 由 `lucide.rs` 选源（`node_modules/lucide` 优先，`desktop/vendor/lucide.min.js` 回退） |
| `send(data, status)` | JSON 响应带 `Content-Type: application/json` 与 `Cache-Control: no-store` | `server.rs::json_response` / `respond_json` | 所有 JSON 响应（含 403/404/413/502）都带这两个头 |
| 静态资源响应 | 返回文件字节，`Content-Type: <type>; charset=utf-8`，不设 `Cache-Control` | `server.rs::handle` 静态分支 + `static_asset` | Rust 始终带 `Content-Length`（不用 chunked），字节与上游一致 |
| 同源校验 | `Host !== host` 或 `Sec-Fetch-Site === "cross-site"` → 403 `{}` | `server.rs::handle` 开头的 `host_ok` / `cross_site` → `respond_json(403, "{}")` | Rust 要求恰好一个 Host 头且值精确匹配 |
| URL 解析 | `new URL(req.url, ...)` 取 `pathname` / `searchParams` | `server.rs::handle` 按 `?` 切分 path/query；`github.rs::query_param` / `percent_decode` 实现 `URLSearchParams.get`（`+`→空格、`%XX` UTF-8、重复键取首个） | 静态与路由匹配只看 pathname |
| 未匹配路由 | 404 `{}` | `server.rs::handle` 的 `_` 分支 | |
| 异常兜底 | 未捕获错误 → 502；`e.message` 以 `GitHub` 开头则原样返回，否则 `网络请求失败，请稍后再试` | `server.rs::respond_github`（`github::Error::Status` 保留 `GitHub 暂时无法返回数据（<status>）`，其它 → `generic_error_body`）；`/ai` 非状态错误 → `generic_error_body` | 文案常量 `GENERIC_ERROR` |

### 1.3 路由

| 路由 | 上游（`server.mjs`） | Rust 对应 | 说明 |
| --- | --- | --- | --- |
| 静态 5 路由 | `Object.hasOwn(files, p)` | `server.rs::handle` 静态分支 | 见 1.2 |
| `GET /status` | `{ ready: !!secret }` | `server.rs::handle` 的 `"/status"` | 只看启动时环境变量；查询串忽略 |
| `POST /ai` | 校验后转发 DeepSeek | `server.rs::handle_ai` + `ai.rs::Ai::complete` | 见 1.4 |
| `GET /search` | `github("/search", s)` | `server.rs::handle` → `github.rs::Github::search` | 见 2.2 |
| `GET /images` | `github("/images", s)` | `server.rs::handle` → `github.rs::Github::images` | 见 2.3 |

### 1.4 `/ai` 逐条规则

| 上游（`server.mjs`） | Rust 对应 |
| --- | --- |
| 非 POST、`Origin` 非 `http://127.0.0.1:<port>`、或 `Content-Type` 非精确 `application/json` → 403 `{}` | `server.rs::handle_ai` 方法 / Origin / Content-Type 校验 → 403 `{}`（带 charset 也拒绝） |
| 请求体超过 35000 → 413 `{}` | `server.rs::AI_MAX_BODY = 35_000`，最多读到 35001 字节即判 413 |
| `JSON.parse(body)` 后解构 `{ messages, key }`；非法 JSON 或 `null` → 异常 → 502 | `serde_json::from_slice` 失败或 `null` → 502 generic；字段用 `get` 读取 |
| 密钥 `key \|\| secret`，都无 → 401 `{"error":"请先在设置中填写 API Key"}` | `server.rs::body_key`（JS 真值近似）+ `context.api_key`；无 → `MISSING_KEY_ERROR` 401 |
| 转发 `https://api.deepseek.com/chat/completions`：POST，`Content-Type: application/json`、`Authorization: Bearer <key>`，请求体 `{ model: "deepseek-flash", thinking: { type: "disabled" }, messages, max_tokens: 600 }`，35 秒超时 | `ai.rs::Ai::complete` + `ChatRequest` / `Thinking`；常量 `DEFAULT_BASE_URL` / `MODEL` / `MAX_TOKENS` / `TIMEOUT`；`messages` 缺失时不序列化（对齐 `JSON.stringify` 省略 `undefined`） |
| 上游非 2xx → 原状态码 `{"error":"DeepSeek 请求失败（<status>），请检查密钥、余额或网络"}` | `ai::Error::Status(status)` → `handle_ai` 返回同状态码同文案 |
| 成功 → `{ text: choices[0].message.content, model, tokens: usage.total_tokens, reasoning: !!choices[0].message.reasoning_content }` | `ai.rs::AiResponse` + `truthy`；缺 `choices[0].message` 或 `usage.total_tokens` → 502；`text` / `model` 缺失按 `JSON.stringify` 语义省略 |
| 网络 / 超时 / 解析错误 → 502 generic | `ai::Error::Other` → 502 generic |
| 请求头：`Content-Type`、`Authorization`（其余为 Node fetch 默认） | `ai.rs::Ai::new`（`ureq` + 系统 SChannel / 平台根证书），另带 `User-Agent: xiaogit-desktop/<显示版本>`、`Accept: */*` | 

## 2. `github.mjs`

### 2.1 缓存与出网 `get(url)`

| 上游（`github.mjs`） | 行为 | Rust 对应 | 备注 |
| --- | --- | --- | --- |
| `cache = new Map()`；`hit.time > Date.now()` 命中 | 按完整 URL 缓存 10 分钟；过期不续期 | `github.rs::Cache::get`（`expires > now`，不滑动）、`Github::get` | 命中不改变淘汰顺序 |
| 非 2xx → `throw Error("GitHub 暂时无法返回数据（" + status + "）")` | 错误文案 | `github.rs::Error::Status(status)` → `server.rs::respond_github` 转 502 同文案 | 错误不写入缓存 |
| `url.startsWith("https://api.")` 解析 JSON，否则读文本 | 响应解析类型 | `github.rs::Kind::{Json, Text}`、`get_json` / `get_text`、`Cached` | 调用方显式指定类型 |
| `if (cache.size > 150) cache.delete(cache.keys().next().value)`；`cache.set(url, { time: now + 600000, value })` | TTL 600000ms；上限 150；FIFO 淘汰最旧；已有键原位更新 | `github.rs::Cache::insert`、`CACHE_TTL = 600s`、`CACHE_CAPACITY = 150` | 容量边缘差异见「已知差异」 |
| `fetch(url, { credentials: "omit", signal: AbortSignal.timeout(12000) })` | 12 秒超时、不带凭据 | `github.rs::NETWORK_TIMEOUT = 12s`、`Github::new`（`ureq` + 系统 SChannel / 平台根证书，无凭据，`User-Agent: xiaogit-desktop/<显示版本>`） | UA 为桌面版有意添加 |

### 2.2 `/search`

| 上游（`github.mjs`） | 行为 | Rust 对应 | 备注 |
| --- | --- | --- | --- |
| `q = s.get("q")?.trim().slice(0, 160) \|\| "stars:>2000"` | 去首尾空白、截 160、空则缺省 | `github.rs::normalize_query` + `query_param` + `DEFAULT_QUERY` | 按 UTF-16 码元截断（对齐 JS `.slice`） |
| `page = Math.min(40, Number(s.get("page")) \|\| 1)` | 页码上限 40 | `github.rs::parse_page` + `MAX_PAGE = 40` | Rust 取整并钳制到 1..=40；边缘差异见「已知差异」 |
| 请求 `https://api.github.com/search/repositories?per_page=24&page=<page>&sort=stars&q=<encodeURIComponent(q + " archived:false")>` | 查询拼装 | `github.rs::search_url` + `encode_uri_component` + `PER_PAGE = 24` | 参数顺序与编码规则一致 |
| 结果映射 `{ id: full_name, stars: stargazers_count, lang: language, title: name, desc: description \|\| "", topics, branch: default_branch, imgs: [] }` | 响应字段与顺序 | `github.rs::Github::search` → `map_repo` → `SearchRepo` | 缺字段差异见「已知差异」 |
| 返回数组 JSON | 响应 | `server.rs::respond_github` 200 | `Content-Type: application/json` |

### 2.3 `/images`

| 上游（`github.mjs`） | 行为 | Rust 对应 | 备注 |
| --- | --- | --- | --- |
| `id` 须匹配 `^[\w.-]+/[\w.-]+$`，`b` 须匹配 `^[-\w.]+$`，否则 `[]` | 参数校验 | `github.rs::valid_repo_id` / `valid_branch` / `is_js_word_dot_dash` | JS `\w` 仅 ASCII |
| `base = "https://raw.githubusercontent.com/" + id + "/" + b + "/"` | 原始文件基地址 | `github.rs::Github::images` + `Config.raw_base` | 测试可替换 `raw_base` |
| 取 `README.md`，失败回退 `readme.md` | README 回退 | `Github::images`：`get_text(README.md)` 失败再取 `readme.md` | 错误不缓存 |
| `md.matchAll(/!\[[^\]]*\]\(<?([^ )>]+)\|<img[^>]*?\bsrc=["']([^"']+)/gi)` | 提取 Markdown / HTML 图片 | `github.rs::extract_images` 的 `IMAGE_RE`（`(?i)`） | 捕获组 1 或 2 |
| 过滤 `/badge\|shields\|logo\|icon\|\.svg\|actions\|sponsor\|travis\|avatar/i` | 排除徽章、图标等 | `extract_images` 的 `FILTER_RE`（`(?i)`） | 大小写不敏感 |
| `x.replace(/^\/(?!\/)/, "")` 后 `new URL(x, base)` | 解析相对地址 | `extract_images`：`strip_prefix('/')`（不破坏 `//host`）+ `base_url.join` | |
| 仅保留 `https:` 且主机匹配 `(^\|\.)(github\.com\|githubusercontent\.com)$` | 协议与主机白名单 | `extract_images` + `is_github_host` | 主机名小写后比较 |
| `u.href.replace("/blob/", "/raw/")` | 转换 GitHub 文件页地址 | `replacen("/blob/", "/raw/", 1)` | 只替换首个匹配 |
| `[...new Set(urls)].slice(0, 6)` | 去重并最多 6 张 | `out.contains` 去重 + `MAX_IMAGES = 6` | 保序 |

## 3. 桌面版新增（上游没有的行为）

| 行为 | Rust 位置 | 说明 |
| --- | --- | --- |
| `POST /focus` | `server.rs::handle` 的 `"/focus"`、`request_focus`；`main.rs` 的 `UserEvent::Focus` | 单实例唤出：非 POST → 404；带 `Origin` 且非本应用 origin → 403；触发 `Options.on_focus`（还原、聚焦、置前窗口）。无 Origin 允许（本机进程调用） |
| `GET /__slow?ms=N` | `server.rs::handle`、`slow_delay_ms` | 仅 `XIAOGIT_TEST_ROUTES=1` 时启用（默认休眠 2000ms、上限 5000ms），供并发/超时集成测试；正常使用不存在（404）。`parity-check.mjs` 会删除该环境变量 |
| CLI `--serve` | `main.rs::serve_only` | 不创建窗口，只运行内置服务（配合 `XIAOGIT_PORT`），供对照测试/调试 |
| CLI `--version` / `--license` | `main.rs::print_version` / `print_license` | 打印显示版本 / 内嵌的 lucide ISC 许可 |
| 出网请求头 | `github.rs::Github::new`、`ai.rs::Ai::new` | 带 `User-Agent: xiaogit-desktop/<显示版本>` 与 `Accept: */*` |
| 前端嵌入 | `server.rs` 的 `include_bytes!`、`build.rs`、`lucide.rs` | `public/*` 编译期嵌入；lucide 优先 `node_modules/lucide`，缺失回退 `desktop/vendor/lucide.min.js` |
| 窗口 / 外链 / 下载 / 剪贴板 / 几何持久化 | `main.rs`、`shell.rs`、`win.rs`、`window_state.rs`、`download.rs`、`download_ui.js` | 外壳行为，不涉及 HTTP 契约；见 `desktop/README.md` 与设计文档 |

## 4. 已知差异

| 项目 | 上游（Node） | 桌面版（Rust） | 影响 / 说明 |
| --- | --- | --- | --- |
| 端口 / 应用 origin | `127.0.0.1:5178` | `127.0.0.1:17518`（`XIAOGIT_PORT` 可覆盖） | 有意（ADR-0003） |
| `--stdin-key` | 支持 | 未实现 | 设计非目标 |
| 出网 `User-Agent` | Node fetch 默认 UA | `xiaogit-desktop/<显示版本>` + `Accept: */*` | 有意；不带凭据 |
| `/ai` 请求体上限计量 | `body.length`（UTF-16 码元） | 字节数（`AI_MAX_BODY`） | 仅非 ASCII 且接近 35000 字节时可能不同；ASCII 等价 |
| `/ai` 非字符串 `key` | `key \|\| secret` 原值拼进 `Bearer` | `body_key` 只接受非空字符串、非零数字、`true` | 页面正常只传字符串 |
| `/search` `page` 参数 | `Math.min(40, Number(...) \|\| 1)`：不取整、不设下限（`2.9`→`2.9`，`-5`→`-5`） | `parse_page` 取整并钳制到 1..=40（`2.9`→`2`，`-5`→`1`） | 页面正常传 1..40 的整数；设计规定 1..=40 |
| `/search` 响应缺字段 | `JSON.stringify` 省略值为 `undefined` 的键 | `SearchRepo` 始终输出 8 个键（字符串缺省 `""`、`stars` 为 0、`topics` / `imgs` 为 `[]`、`lang` 为 `null`） | GitHub 正常响应字段齐全；仅异常响应形状不同 |
| 缓存容量 | `cache.size > 150` 才淘汰，最多可存 151 条 | 严格 ≤150 条（`CACHE_CAPACITY`） | 仅极端容量边界；TTL 与 FIFO 顺序一致 |
| README 非 UTF-8 | `r.text()` 用 U+FFFD 替换非法字节 | `read_to_string` 失败 → 502 | 极少数非 UTF-8 README 的配图接口 |
| Host / Sec-Fetch-Site 边缘 | Host 精确比较；`Sec-Fetch-Site === "cross-site"`（大小写敏感） | 恰好一个 Host 头；`Sec-Fetch-Site` 大小写不敏感比较 | 正常客户端请求一致 |

## 5. 上游改动检查清单

### 改了 `server.mjs`

- [ ] 路由增删改：`desktop/src/server.rs::handle`（及 `/ai` 对应的 `handle_ai` / `ai.rs`）；更新本文件；在 `desktop/tests/server.rs`、`desktop/tests/ai.rs` 与 `desktop/tools/parity-check.mjs` 增加/调整用例。
- [ ] `files` / 静态资源 / `Content-Type`：`server.rs::static_asset`、`include_bytes!` 常量、`desktop/build.rs` 的 `rerun-if-changed` 列表、`lucide.rs`（`/icons.js`）。
- [ ] 同源校验、响应头、错误文案、404 / 502：`server.rs::handle`、`json_response`、`respond_github`、`GENERIC_ERROR`、`MISSING_KEY_ERROR`。
- [ ] `/ai` 校验、请求体上限、DeepSeek 请求/响应字段、超时、错误文案：`server.rs::handle_ai` + `ai.rs`（`TIMEOUT` / `MODEL` / `MAX_TOKENS` / `ChatRequest` / `AiResponse` / `truthy`）。
- [ ] `DEEPSEEK_API_KEY` / 启动逻辑：`main.rs::env_api_key`、`server.rs::Options.api_key`、`configured_port`。

### 改了 `github.mjs`

- [ ] `get()` 缓存 TTL / 容量 / 淘汰 / 超时 / 错误文案：`github.rs::Cache`、`CACHE_TTL` / `CACHE_CAPACITY` / `NETWORK_TIMEOUT`、`Github::get` / `fetch`、`server.rs::respond_github`。
- [ ] `/search` 查询归一化、分页、URL 编码、响应字段：`normalize_query` / `parse_page` / `encode_uri_component` / `search_url` / `map_repo` / `SearchRepo`。
- [ ] `/images` 参数校验、README 回退、提取/过滤正则、URL 解析与主机规则、`/blob/`→`/raw/`、去重与上限：`valid_repo_id` / `valid_branch` / `extract_images` / `is_github_host` / `MAX_IMAGES`。
- [ ] 新增第三方出网请求：检查 TLS（系统 SChannel / 平台根证书）、超时、UA、缓存配置。

### 改了 `public/*`

- [ ] 无需改 Rust：重新构建即嵌入新资源（`build.ps1`）。
- [ ] 若新增/改名静态资源（`public/index.html` 引用了新文件）：同步 `server.rs::static_asset` + `include_bytes!` 与 `desktop/build.rs` 的 `rerun-if-changed`。
- [ ] 若 `public/app.js` 改了导出文件名或 `a[download]` 行为：检查 `desktop/src/download.rs`（`DEFAULT_EXPORT_NAME`、`resolve_save_path`）与 `download_ui.js`。

### 改了 `build.mjs`

- [ ] 只影响在线单文件版；确认是否同时改动了 `public/*` 或服务契约（按上面两条处理）。

### 改了 `package.json`

- [ ] `version` 变化：更新 `desktop/version.json`（`upstream` = 新版本，`revision` 归 0）、`desktop/Cargo.toml` 的 `[package] version`（构建后 `Cargo.lock` 随之更新）、`desktop/tests/cli.rs` 中的期望版本；**不要改上游 `package.json`**。
- [ ] 依赖变化（如 lucide 升级）：重新 `npm ci` 后构建；按需更新 `desktop/vendor/lucide.min.js` 回退副本与 `desktop/vendor/LICENSE`。

### 每次同步后的验证

```powershell
powershell -File desktop\tools\build.ps1
$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'xiaogit-desktop\cargo-target'
cargo test --manifest-path desktop\Cargo.toml
node desktop\tools\parity-check.mjs
```

- `parity-check.mjs` 要求：已 `npm ci`、已构建、5178 端口空闲；退出码 `0` 才提交。
- 更新本文件中对应条目为新的上游行为；「已知差异」若仍存在则保留说明。
