# 小Git书 · RED.git

小Git书是浏览 GitHub 开源项目的工具（按兴趣探索、收藏、自定义标签与热榜、AI 推荐）。这里同时承载上游本地版约定与 fork 后新增的桌面版术语。

## 语言

### 发行形态

**上游**:
`bigww41/xiaogit` 仓库，MIT 许可的原创项目，是本 fork 的只读同步来源。
_Avoid_: 原项目、官方

**本地版**:
由仓库根 `server.mjs` 提供的 Node 本地服务（`npm start`，`127.0.0.1:5178`）加 `public/` 前端。
_Avoid_: Node 版、服务端版

**在线版** / **单文件版**:
`build.mjs` 生成的内联单文件 `docs/index.html`，无本地服务，浏览器直连 GitHub 与 DeepSeek。
_Avoid_: 网页版

**桌面版**:
本 fork 独立维护的 Windows 应用 `xiaogit-desktop.exe`：纯 Rust 单可执行文件，内嵌本地服务与前端资源，只依赖系统 WebView2。
_Avoid_: 客户端、桌面壳（"壳"仅指其中的窗口部分）

### 桌面版

**外壳**:
桌面版中负责窗口、WebView2 视图、原生对话框与注入脚本的部分。
_Avoid_: 壳程序、wrapper

**内置服务**:
桌面版中移植自本地版 `server.mjs` / `github.mjs` 的 Rust 本地 HTTP 服务，监听 `127.0.0.1:17518`。
_Avoid_: 嵌入式服务器、后端

**应用 origin**:
`http://127.0.0.1:17518`，桌面版页面的固定来源；收藏、记录、设置按它持久化。
_Avoid_: 地址、域名

**导出文件**:
页面通过 `Blob` + `<a download>` 生成的脚本文件：`xiaogit-recommend.mjs`、`xiaogit-board.mjs`、`xiaogit-channel.mjs`。
_Avoid_: 下载物、导出脚本（作为名词时；指页面「导出脚本」按钮本身时除外）

**导出进度条**:
下载导出文件期间显示的底部不确定进度指示，视觉与提示（toast）一致；完成或失败后替换为导出提示。
_Avoid_: loading、进度动画

**导出提示**:
导出结束后的底部胶囊消息（成功显示保存路径，失败显示「导出失败」），约 3 秒消失。
_Avoid_: 弹窗、通知

**桌面修订号**:
仅桌面版改动时在三位上游版本后追加的第 4 位数字，上游发版时归零。
_Avoid_: build 号、patch 号

### 版本控制

**上游镜像**:
`main` 分支的角色：始终与 `upstream/main` 快进一致，不承载自研代码。
_Avoid_: 主分支（有歧义）

**同步上游**:
把 `upstream/main` 快进到 `main` 再合入 `desktop` 分支，并在上游改动服务逻辑时把 `server.mjs` / `github.mjs` 的差异移植到内置服务的过程。
_Avoid_: 更新、拉取（单独使用时指代不明）
