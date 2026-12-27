# fork 零侵入：只新增文件，不修改任何上游已跟踪文件

为了让 `git merge upstream/main` 永远自动干净、并让用户随时可以手动同步上游，桌面版的一切代码、测试、图标、文档都放在新增路径（`desktop/`、`AGENTS.md`、`docs/agents/`、`docs/adr/`、`docs/superpowers/`、`GLOSSARY.md`）。`main` 是上游镜像（只快进），自研代码只进 `desktop` 分支。导出进度条/完成提示以及外链处理全部由外壳注入脚本和 wry 回调实现，不改 `public/`、`server.mjs`、`github.mjs`、`README.md`、`package.json`。

**代价**: 前端行为只能靠外壳侧叠加，不能直接复用页面内的私有 `toast()` 函数（改为注入独立 Shadow DOM 组件、视觉对齐）；上游服务端改动不会产生 git 冲突，但需要按 `desktop/PARITY.md` 手工移植到 Rust。
