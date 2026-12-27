# Domain Docs

How the engineering skills should consume this repo's domain documentation when exploring the codebase.

## Before exploring, read these

- **`GLOSSARY.md`** at the repo root, or
- **`GLOSSARY-MAP.md`** at the repo root if it exists: it points at one `GLOSSARY.md` per context. Read each one relevant to the topic.
- **`docs/adr/`**: read ADRs that touch the area you're about to work in.

If any of these files don't exist, **proceed silently**. Don't flag their absence; don't suggest creating them upfront. The `/domain-modeling` skill (reached via `/grill-with-docs` and `/improve-codebase-architecture`) creates them lazily when terms or decisions actually get resolved.

## Layout: single-context

This is a single-context repo (no `GLOSSARY-MAP.md`, no monorepo workspaces). Domain docs live at the root:

```
/
├── AGENTS.md
├── GLOSSARY.md
├── docs/adr/                    ← 架构决策记录（ADR）
├── docs/superpowers/specs/      ← 设计文档
├── public/          ← 上游前端（index.html, app.js, style.css, data.json）
├── server.mjs       ← 上游本地 Node 服务（静态文件, /ai, /search, /images）
├── github.mjs       ← 上游共享 GitHub 客户端
├── build.mjs        ← 上游单文件构建
├── docs/            ← GitHub Pages 输出 + docs/agents 配置
└── desktop/         ← 自研桌面版（Rust 单 exe：外壳 + 内置服务 + 嵌入前端）
```

Repo-specific notes for the glossary: the project's name is 小Git书 / RED.git; "本地版" means the upstream Node-backed local build (`npm start` → 127.0.0.1:5178), "在线版" means the single-file `docs/index.html`, "桌面版" means the self-maintained Rust single-exe app (`desktop/`, origin `http://127.0.0.1:17518`). Upstream-tracked files are never modified on this fork — new work lives in new paths only.

## Use the glossary's vocabulary

When your output names a domain concept (in an issue title, a refactor proposal, a hypothesis, a test name), use the term as defined in `GLOSSARY.md`. Don't drift to synonyms the glossary explicitly avoids.

If the concept you need isn't in the glossary yet, that's a signal: either you're inventing language the project doesn't use (reconsider) or there's a real gap (note it for `/domain-modeling`).

## Flag ADR conflicts

If your output contradicts an existing ADR, surface it explicitly rather than silently overriding:

> _Contradicts ADR-0007 (event-sourced orders), but worth reopening because…_
