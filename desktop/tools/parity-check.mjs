#!/usr/bin/env node
// 上游 Node 本地版（server.mjs，127.0.0.1:5178）与桌面版 Rust 内置服务的 HTTP 契约对照测试。
//
// 用法：
//   node desktop/tools/parity-check.mjs [--exe <path>] [--rust-port <n>]
//
// 前置：
//   - npm ci（本地版的 /icons.js 取自 node_modules/lucide）
//   - powershell -File desktop\tools\build.ps1（生成 desktop\dist\xiaogit-desktop.exe）
//   - 5178 端口空闲（未被 npm start 占用）
//
// 退出码：0 = 全部一致；1 = 存在差异；2 = 环境或启动失败（含正常路径未验证）。

import { spawn } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import net from "node:net";
import path from "node:path";
import { fileURLToPath } from "node:url";

const repoRoot = fileURLToPath(new URL("../..", import.meta.url));
const NODE_PORT = 5178;
const DEFAULT_EXE = path.join(repoRoot, "desktop", "dist", "xiaogit-desktop.exe");
const LUCIDE_JS = path.join(repoRoot, "node_modules", "lucide", "dist", "umd", "lucide.min.js");
const REQUEST_TIMEOUT_MS = 30_000;

function parseArgs(argv) {
  const options = { exe: DEFAULT_EXE, rustPort: 0, help: false };
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--help" || arg === "-h") {
      options.help = true;
    } else if (arg === "--exe") {
      options.exe = path.resolve(argv[++i] ?? "");
    } else if (arg === "--rust-port") {
      const port = Number(argv[++i]);
      if (!Number.isInteger(port) || port < 1 || port > 65535) {
        throw new Error("--rust-port 需要 1..65535 的整数");
      }
      options.rustPort = port;
    } else {
      throw new Error(`未知参数：${arg}`);
    }
  }
  return options;
}

function usage() {
  return [
    "用法：node desktop/tools/parity-check.mjs [--exe <path>] [--rust-port <n>]",
    "",
    "  --exe <path>      桌面版可执行文件（默认 desktop/dist/xiaogit-desktop.exe）",
    "  --rust-port <n>   Rust 内置服务端口（默认自动选一个空闲端口，经 XIAOGIT_PORT 传入）",
    "",
    "退出码：0 = 全部一致；1 = 存在差异；2 = 环境或启动失败（含正常路径未验证）。",
  ].join("\n");
}

function freePort() {
  return new Promise((resolve, reject) => {
    const server = net.createServer();
    server.once("error", reject);
    server.listen(0, "127.0.0.1", () => {
      const { port } = server.address();
      server.close(() => resolve(port));
    });
  });
}

function delay(ms) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}

/// 每个请求独立短连接：不复用连接（tiny_http 响应不保证回 `Connection: close`，
/// 复用已关闭的连接会在下一次请求随机出现 ECONNRESET）。
const NO_KEEPALIVE_AGENT = new http.Agent({ keepAlive: false });

/// 发送真实 HTTP 请求；忽略 Date/Connection/Transfer-Encoding 等可变头，由调用方比较业务字段。
function send(port, { method = "GET", path: requestPath = "/", headers = {}, body = null } = {}) {
  return new Promise((resolve, reject) => {
    const requestHeaders = {
      Host: `127.0.0.1:${port}`,
      Connection: "close",
      ...headers,
    };
    if (body !== null) {
      requestHeaders["Content-Length"] = String(Buffer.byteLength(body));
    }
    const req = http.request(
      {
        host: "127.0.0.1",
        port,
        method,
        path: requestPath,
        headers: requestHeaders,
        setHost: false,
        agent: NO_KEEPALIVE_AGENT,
      },
      (res) => {
        const chunks = [];
        res.on("data", (chunk) => chunks.push(chunk));
        res.on("end", () =>
          resolve({ status: res.statusCode, headers: res.headers, body: Buffer.concat(chunks) }),
        );
        res.on("error", reject);
      },
    );
    req.setTimeout(REQUEST_TIMEOUT_MS, () => {
      req.destroy(new Error(`请求超时（${REQUEST_TIMEOUT_MS}ms）：${method} ${requestPath}`));
    });
    req.on("error", reject);
    if (body !== null) {
      req.write(body);
    }
    req.end();
  });
}

const children = new Set();

function killAll() {
  for (const child of children) {
    try {
      child.kill();
    } catch {
      // 已退出
    }
  }
}

process.on("exit", killAll);
process.on("SIGINT", () => {
  killAll();
  process.exit(130);
});

function spawnService(command, args, options) {
  const child = spawn(command, args, {
    cwd: repoRoot,
    env: options.env,
    stdio: ["ignore", "pipe", "pipe"],
  });
  child.output = { stdout: "", stderr: "" };
  const collect = (key) => (chunk) => {
    if (child.output[key].length < 8000) child.output[key] += chunk.toString("utf8");
  };
  child.stdout.on("data", collect("stdout"));
  child.stderr.on("data", collect("stderr"));
  children.add(child);
  child.once("exit", () => children.delete(child));
  return child;
}

async function stopChild(child) {
  if (!child || child.exitCode !== null) return;
  await new Promise((resolve) => {
    const timer = setTimeout(resolve, 3000);
    child.once("exit", () => {
      clearTimeout(timer);
      resolve();
    });
    try {
      child.kill();
    } catch {
      clearTimeout(timer);
      resolve();
    }
  });
}

function childLog(child) {
  const parts = [];
  if (child.output.stdout.trim()) parts.push(`stdout:\n${child.output.stdout.trim()}`);
  if (child.output.stderr.trim()) parts.push(`stderr:\n${child.output.stderr.trim()}`);
  return parts.join("\n");
}

async function waitReady(port, child, label, timeoutMs = 15_000) {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (child.exitCode !== null) {
      throw new Error(`${label} 启动后立即退出（退出码 ${child.exitCode}）\n${childLog(child)}`);
    }
    try {
      const reply = await send(port, { path: "/status" });
      if (reply.status === 200) return;
    } catch {
      // 尚未开始监听
    }
    await delay(100);
  }
  throw new Error(`${label} 在 ${timeoutMs}ms 内未就绪（127.0.0.1:${port}）\n${childLog(child)}`);
}

/// 启动一对服务（Node 本地版 + Rust 内置服务）；extraEnv 同时作用于两侧。
async function startPair({ exe, rustPort, extraEnv = {} }) {
  const env = { ...process.env, ...extraEnv };
  // 固定无密钥/无测试路由环境，避免 /status 与 /ai 401 结果受本机环境影响。
  delete env.DEEPSEEK_API_KEY;
  delete env.XIAOGIT_TEST_ROUTES;
  if (extraEnv.DEEPSEEK_API_KEY) env.DEEPSEEK_API_KEY = extraEnv.DEEPSEEK_API_KEY;

  const nodeServer = spawnService(process.execPath, ["server.mjs"], { env });
  const rustServer = spawnService(exe, ["--serve"], {
    env: { ...env, XIAOGIT_PORT: String(rustPort) },
  });
  try {
    await Promise.all([
      waitReady(NODE_PORT, nodeServer, "Node 本地版（node server.mjs）"),
      waitReady(rustPort, rustServer, "Rust 内置服务（xiaogit-desktop.exe --serve）"),
    ]);
  } catch (err) {
    await Promise.all([stopChild(nodeServer), stopChild(rustServer)]);
    throw err;
  }
  return {
    node: { port: NODE_PORT },
    rust: { port: rustPort },
    stop: async () => {
      await Promise.all([stopChild(nodeServer), stopChild(rustServer)]);
    },
  };
}

// ---------------------------------------------------------------------------
// 用例定义
// ---------------------------------------------------------------------------

function origin(port) {
  return `http://127.0.0.1:${port}`;
}

/// 构建具体请求；headers 可以是函数（按各自端口生成 Origin/Host 等）。
function buildRequest(target, spec) {
  const resolved = typeof spec.headers === "function" ? spec.headers(target.port) : spec.headers ?? {};
  return {
    method: spec.method ?? "GET",
    path: spec.path,
    headers: resolved,
    body: spec.body === undefined ? null : spec.body,
  };
}

const AI_MESSAGES = JSON.stringify([{ role: "user", content: "hi" }]);

const CASES = [
  // 静态资源（逐字节 + Content-Type + Cache-Control）
  { name: "GET /", path: "/" },
  { name: "GET /app.js", path: "/app.js" },
  { name: "GET /style.css", path: "/style.css" },
  { name: "GET /data.json", path: "/data.json" },
  { name: "GET /icons.js", path: "/icons.js" },
  { name: "GET /style.css?v=1（忽略查询串）", path: "/style.css?v=1" },

  // /status
  { name: "GET /status", path: "/status" },
  { name: "GET /status?t=1", path: "/status?t=1" },

  // 404 与同源校验
  { name: "GET /no-such-route → 404", path: "/no-such-route" },
  { name: "Host 不匹配 → 403", path: "/status", headers: { Host: "evil.example" } },
  {
    name: "Sec-Fetch-Site: cross-site → 403",
    path: "/status",
    headers: { "Sec-Fetch-Site": "cross-site" },
  },

  // /search（GitHub 数据易变：只比对结构与字段类型）
  // 走真实网络的正常用例标 expectStatus: 200：两端返回相同的非 200（如 GitHub 不可达 → 502）
  // 记为未验证而不是 PASS。预期 502 的错误用例（不存在的仓库、非法 JSON）不标注，两端一致即 PASS。
  {
    name: "GET /search（缺省查询）",
    path: "/search",
    compare: "search",
    expectStatus: 200,
  },
  {
    name: "GET /search?q=rust+lang&page=2",
    path: "/search?q=rust+lang&page=2",
    compare: "search",
    expectStatus: 200,
  },

  // /images
  { name: "GET /images（缺参数）→ []", path: "/images" },
  { name: "GET /images?id=owner（非法 id）→ []", path: "/images?id=owner" },
  {
    name: "GET /images?id=owner/repo&b=feat/x（非法分支）→ []",
    path: "/images?id=owner%2Frepo&b=feat%2Fx",
  },
  {
    name: "GET /images?id=microsoft/vscode&b=main",
    path: "/images?id=microsoft%2Fvscode&b=main",
    expectStatus: 200,
  },
  {
    name: "GET /images（不存在的仓库）→ 502",
    path: "/images?id=parity-check-no-such-owner%2Fno-such-repo&b=main",
  },

  // /ai 错误路径（不触达 DeepSeek）
  { name: "GET /ai → 403", path: "/ai" },
  {
    name: "POST /ai 缺少 Origin → 403",
    method: "POST",
    path: "/ai",
    headers: { "Content-Type": "application/json" },
    body: '{"messages":[]}',
  },
  {
    name: "POST /ai 跨站 Origin → 403",
    method: "POST",
    path: "/ai",
    headers: { Origin: "http://evil.example", "Content-Type": "application/json" },
    body: '{"messages":[]}',
  },
  {
    name: "POST /ai 非 application/json → 403",
    method: "POST",
    path: "/ai",
    headers: (port) => ({ Origin: origin(port), "Content-Type": "text/plain" }),
    body: '{"messages":[]}',
  },
  {
    name: "POST /ai 带 charset 的 Content-Type → 403",
    method: "POST",
    path: "/ai",
    headers: (port) => ({ Origin: origin(port), "Content-Type": "application/json; charset=utf-8" }),
    body: '{"messages":[]}',
  },
  {
    name: "POST /ai 请求体 35001 字节 → 413",
    method: "POST",
    path: "/ai",
    headers: (port) => ({ Origin: origin(port), "Content-Type": "application/json" }),
    body: "a".repeat(35_001),
  },
  {
    name: "POST /ai 无密钥 → 401",
    method: "POST",
    path: "/ai",
    headers: (port) => ({ Origin: origin(port), "Content-Type": "application/json" }),
    body: AI_MESSAGES,
  },
  {
    name: "POST /ai 空字符串密钥 → 401",
    method: "POST",
    path: "/ai",
    headers: (port) => ({ Origin: origin(port), "Content-Type": "application/json" }),
    body: '{"messages":[],"key":""}',
  },
  {
    name: "POST /ai 非法 JSON → 502",
    method: "POST",
    path: "/ai",
    headers: (port) => ({ Origin: origin(port), "Content-Type": "application/json" }),
    body: "not json",
  },
  {
    name: "POST /ai null 请求体 → 502",
    method: "POST",
    path: "/ai",
    headers: (port) => ({ Origin: origin(port), "Content-Type": "application/json" }),
    body: "null",
  },
];

const KEY_CASES = [{ name: "GET /status（设置 DEEPSEEK_API_KEY）", path: "/status" }];

// ---------------------------------------------------------------------------
// 比较与报告
// ---------------------------------------------------------------------------

function kindOf(value) {
  if (value === null) return "null";
  if (Array.isArray(value)) return "array";
  return typeof value;
}

/// /search 响应的结构描述：忽略 stars/id 等易变值，只保留字段顺序、类型与数组形状。
function searchShape(buffer) {
  const data = JSON.parse(buffer.toString("utf8"));
  if (!Array.isArray(data)) return `期望数组，实际 ${kindOf(data)}`;
  return JSON.stringify(
    data.map((item) => ({
      keys: Object.keys(item),
      id: kindOf(item.id),
      stars: kindOf(item.stars),
      lang: item.lang === null || typeof item.lang === "string" ? "string|null" : kindOf(item.lang),
      title: kindOf(item.title),
      desc: kindOf(item.desc),
      topics:
        kindOf(item.topics) === "array"
          ? `array<${[...new Set(item.topics.map(kindOf))].join("|")}>`
          : kindOf(item.topics),
      branch: kindOf(item.branch),
      imgs:
        kindOf(item.imgs) === "array" ? `array(${item.imgs.length})` : kindOf(item.imgs),
    })),
  );
}

function headerText(reply, name) {
  const value = reply.headers[name];
  return value === undefined ? "<无>" : String(value);
}

function preview(buffer) {
  const text = buffer.toString("utf8");
  if (text.length <= 400) return text;
  return `${text.slice(0, 400)}…（共 ${buffer.length} 字节）`;
}

function bodyDiff(nodeBody, rustBody) {
  if (nodeBody.equals(rustBody)) return null;
  const lines = [
    `响应体不同：Node ${nodeBody.length} 字节 / Rust ${rustBody.length} 字节`,
    `  Node: ${JSON.stringify(preview(nodeBody))}`,
    `  Rust: ${JSON.stringify(preview(rustBody))}`,
  ];
  if (nodeBody.length === rustBody.length) {
    const limit = Math.min(nodeBody.length, 4096);
    for (let i = 0; i < limit; i++) {
      if (nodeBody[i] !== rustBody[i]) {
        lines.push(`  首个差异字节偏移：${i}（Node ${nodeBody[i]} / Rust ${rustBody[i]}）`);
        break;
      }
    }
  }
  return lines;
}

function compareReply(spec, nodeReply, rustReply) {
  const diffs = [];
  if (nodeReply.status !== rustReply.status) {
    diffs.push(`状态码不同：Node ${nodeReply.status} / Rust ${rustReply.status}`);
  }
  // 标注了 expectStatus 的用例（走真实网络的正常路径）要求两端都返回该状态码。
  if (spec.expectStatus !== undefined) {
    if (nodeReply.status !== spec.expectStatus) {
      diffs.push(`Node 状态码 ${nodeReply.status}，期望 ${spec.expectStatus}`);
    }
    if (rustReply.status !== spec.expectStatus) {
      diffs.push(`Rust 状态码 ${rustReply.status}，期望 ${spec.expectStatus}`);
    }
  }
  for (const headerName of ["content-type", "cache-control"]) {
    const nodeValue = headerText(nodeReply, headerName);
    const rustValue = headerText(rustReply, headerName);
    if (nodeValue !== rustValue) {
      diffs.push(`${headerName} 不同：Node ${nodeValue} / Rust ${rustValue}`);
    }
  }
  if (spec.compare === "search" && nodeReply.status === 200 && rustReply.status === 200) {
    let nodeShape;
    let rustShape;
    try {
      nodeShape = searchShape(nodeReply.body);
    } catch (err) {
      diffs.push(`Node /search 响应不是合法 JSON：${err.message}`);
    }
    try {
      rustShape = searchShape(rustReply.body);
    } catch (err) {
      diffs.push(`Rust /search 响应不是合法 JSON：${err.message}`);
    }
    if (nodeShape !== undefined && rustShape !== undefined && nodeShape !== rustShape) {
      diffs.push(`结构不同：\n    Node: ${nodeShape}\n    Rust: ${rustShape}`);
    }
    return diffs;
  }
  const diff = bodyDiff(nodeReply.body, rustReply.body);
  if (diff) diffs.push(...diff);
  return diffs;
}

/// 跑一组用例，返回 { passed, failed, unverified }。
/// 标 expectStatus: 200 的正常用例两端返回相同的非 200 且正文一致（网络不可用等）时
/// 记为未验证，不算 PASS；未标注的错误用例保持原语义（两端一致含预期 502 即 PASS）。
async function runCases(cases, pair, sendFn = send) {
  let passed = 0;
  let failed = 0;
  let unverified = 0;
  for (const spec of cases) {
    const [nodeResult, rustResult] = await Promise.allSettled([
      sendFn(pair.node.port, buildRequest(pair.node, spec)),
      sendFn(pair.rust.port, buildRequest(pair.rust, spec)),
    ]);
    if (nodeResult.status === "rejected" || rustResult.status === "rejected") {
      failed++;
      console.log(`DIFF  ${spec.name}`);
      if (nodeResult.status === "rejected") {
        console.log(`      Node 请求失败：${nodeResult.reason.message}`);
      }
      if (rustResult.status === "rejected") {
        console.log(`      Rust 请求失败：${rustResult.reason.message}`);
      }
      continue;
    }
    const nodeReply = nodeResult.value;
    const rustReply = rustResult.value;
    if (
      spec.expectStatus === 200 &&
      nodeReply.status === rustReply.status &&
      nodeReply.status !== 200 &&
      nodeReply.body.equals(rustReply.body)
    ) {
      unverified++;
      console.log(`UNVERIFIED  ${spec.name}`);
      console.log(`      两端均返回 ${nodeReply.status}（网络不可用？），正常路径未验证`);
      continue;
    }
    const diffs = compareReply(spec, nodeReply, rustReply);
    if (diffs.length === 0) {
      passed++;
      console.log(`PASS  ${spec.name}`);
    } else {
      failed++;
      console.log(`DIFF  ${spec.name}`);
      for (const line of diffs) console.log(`      ${line}`);
    }
  }
  return { passed, failed, unverified };
}

async function runPhase({ exe, rustPort, extraEnv = {}, cases, label = "" }) {
  let pair;
  try {
    pair = await startPair({ exe, rustPort, extraEnv });
  } catch (err) {
    throw new Error(`启动服务失败${label}：${err.message}`);
  }
  try {
    return await runCases(cases, pair);
  } finally {
    await pair.stop();
  }
}

// ---------------------------------------------------------------------------
// 入口
// ---------------------------------------------------------------------------

async function main() {
  let options;
  try {
    options = parseArgs(process.argv.slice(2));
  } catch (err) {
    console.error(err.message);
    console.error(usage());
    return 2;
  }
  if (options.help) {
    console.log(usage());
    return 0;
  }

  if (!fs.existsSync(LUCIDE_JS)) {
    console.error(`缺少 ${LUCIDE_JS}，请先在仓库根目录运行 npm ci`);
    return 2;
  }
  if (!fs.existsSync(options.exe)) {
    console.error(`找不到桌面版可执行文件：${options.exe}`);
    console.error("请先运行 powershell -File desktop\\tools\\build.ps1，或用 --exe 指定路径");
    return 2;
  }
  const rustPort = options.rustPort || (await freePort());
  if (rustPort === NODE_PORT) {
    console.error(`Rust 端口不能与 Node 端口相同（${NODE_PORT}）`);
    return 2;
  }

  console.log(
    `对照测试：Node 本地版 127.0.0.1:${NODE_PORT} ↔ Rust 内置服务 127.0.0.1:${rustPort}`,
  );
  console.log(`Rust 可执行文件：${options.exe}`);
  console.log("");

  let totalPassed = 0;
  let totalFailed = 0;
  let totalUnverified = 0;

  try {
    try {
      const result = await runPhase({ exe: options.exe, rustPort, cases: CASES });
      totalPassed += result.passed;
      totalFailed += result.failed;
      totalUnverified += result.unverified;
    } catch (err) {
      console.error(err.message);
      return 2;
    }

    // 第二轮：设置密钥时 /status 的 ready 状态。
    try {
      const result = await runPhase({
        exe: options.exe,
        rustPort,
        extraEnv: { DEEPSEEK_API_KEY: "parity-check-dummy-key" },
        cases: KEY_CASES,
        label: "（密钥场景）",
      });
      totalPassed += result.passed;
      totalFailed += result.failed;
      totalUnverified += result.unverified;
    } catch (err) {
      console.error(err.message);
      return 2;
    }
  } finally {
    killAll();
  }

  const total = totalPassed + totalFailed + totalUnverified;
  console.log("");
  if (totalFailed > 0) {
    const unverifiedNote = totalUnverified > 0 ? `，${totalUnverified} 项未验证` : "";
    console.log(
      `结果：${total} 项中 ${totalPassed} 项一致，${totalFailed} 项存在差异${unverifiedNote}`,
    );
    return 1;
  }
  if (totalUnverified > 0) {
    console.log(
      `结果：${totalPassed} 项一致，${totalUnverified} 项未验证（正常路径未覆盖，如网络不可用），不计为全部一致`,
    );
    return 2;
  }
  console.log(`结果：${total} 项全部一致（PASS ${totalPassed} / DIFF 0）`);
  return 0;
}

export { CASES, KEY_CASES, buildRequest, compareReply, runCases };

// 仅作为脚本直接运行时执行 main；被测试 import 时不启动服务。
const invokedDirectly =
  process.argv[1] !== undefined &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);

if (invokedDirectly) {
  main().then(
    (code) => {
      process.exitCode = code;
    },
    (err) => {
      console.error(`对照测试异常：${err.stack || err.message || err}`);
      process.exitCode = 2;
    },
  );
}
