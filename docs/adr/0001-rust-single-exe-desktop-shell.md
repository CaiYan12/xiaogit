# 桌面版采用纯 Rust 单可执行文件（wry + tao + 内置服务）

桌面版要像原生应用一样"双击即用、关窗即退"，用户认为 Electron 过于臃肿，也否决了 Chrome `--app` 窗口配独立 profile 等待退出的做法，并希望产物是单个 exe。因此选择 `tao` + `wry` 驱动系统 WebView2，把上游 `server.mjs`/`github.mjs` 的逻辑移植进 `tiny_http` + `ureq` 的内置服务，前端资源编译期嵌入，得 4–6MB 单文件、零 Node 依赖。

**考虑过的选项**: Electron（200MB+，否决）；Chrome `--app` + 专用 profile 停服（用户认为不可行）；Rust/Chrome 壳 + Node 子进程（依赖系统 Node 与仓库目录，无法真正单文件）；浏览器直连的在线单文件版（放弃本地缓存与 `/ai` 代理）。

**代价**: 上游修改 `server.mjs`/`github.mjs` 后需手工移植到 Rust（见 `desktop/PARITY.md` 与 `docs/agents/sync-upstream.md`），用对照测试防漂移。
