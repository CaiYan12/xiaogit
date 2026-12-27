// Node harness: 回归测试 tools/parity-check.mjs 的比较/判定逻辑（不启动服务、不联网）。
// 由 tests/parity_check.rs 调用（也可直接运行：node desktop/tests/parity_check.mjs）。
import assert from "node:assert/strict";
import { CASES, compareReply, runCases } from "../tools/parity-check.mjs";

const TESTS = [];

function test(name, fn) {
  TESTS.push({ name, fn });
}

const JSON_HEADERS = { "content-type": "application/json", "cache-control": "no-store" };
const NETWORK_ERROR = JSON.stringify({ error: "网络请求失败，请稍后再试" });
const SEARCH_BODY = JSON.stringify([
  {
    id: "owner/repo",
    stars: 1234,
    lang: "Rust",
    title: "repo",
    desc: "",
    topics: ["cli"],
    branch: "main",
    imgs: [],
  },
]);

function reply(status, body, headers = JSON_HEADERS) {
  return { status, headers, body: Buffer.from(body) };
}

const fakePair = { node: { port: 1 }, rust: { port: 2 } };

/// 按端口返回不同响应（1 = Node 侧，2 = Rust 侧）。
function responder(nodeReply, rustReply) {
  return async (port) => (port === fakePair.node.port ? nodeReply : rustReply);
}

/// 静默 console.log（runCases 会打印每项结果），返回执行期间收集的输出。
async function quietly(fn) {
  const original = console.log;
  const lines = [];
  console.log = (...args) => lines.push(args.join(" "));
  try {
    const result = await fn();
    return { result, lines };
  } finally {
    console.log = original;
  }
}

const NETWORK_CASES = CASES.filter((spec) => spec.expectStatus === 200);
const SEARCH_CASE = CASES.find((spec) => spec.name === "GET /search（缺省查询）");
const IMAGES_CASE = CASES.find((spec) => spec.name === "GET /images?id=microsoft/vscode&b=main");
const EXPECTED_502_CASE = CASES.find((spec) => spec.name === "GET /images（不存在的仓库）→ 502");

test("network-dependent normal cases are marked expectStatus: 200", () => {
  assert.ok(SEARCH_CASE?.expectStatus === 200, "search case marked");
  assert.ok(IMAGES_CASE?.expectStatus === 200, "images case marked");
  assert.deepEqual(
    NETWORK_CASES.map((spec) => spec.name).sort(),
    [
      "GET /images?id=microsoft/vscode&b=main",
      "GET /search（缺省查询）",
      "GET /search?q=rust+lang&page=2",
    ].sort(),
  );
});

test("both sides returning the same 502 on normal cases is unverified, not PASS", async () => {
  const { result, lines } = await quietly(() =>
    runCases(NETWORK_CASES, fakePair, responder(reply(502, NETWORK_ERROR), reply(502, NETWORK_ERROR))),
  );
  assert.deepEqual(result, { passed: 0, failed: 0, unverified: NETWORK_CASES.length });
  assert.equal(lines.filter((line) => line.startsWith("PASS")).length, 0, "no PASS for 502/502");
  assert.equal(
    lines.filter((line) => line.startsWith("UNVERIFIED")).length,
    NETWORK_CASES.length,
  );
});

test("502 on one side and 200 on the other is still a DIFF", async () => {
  const { result } = await quietly(() =>
    runCases([SEARCH_CASE], fakePair, responder(reply(502, NETWORK_ERROR), reply(200, SEARCH_BODY))),
  );
  assert.deepEqual(result, { passed: 0, failed: 1, unverified: 0 });
});

test("both sides returning 200 on a normal case compares and passes", async () => {
  const { result } = await quietly(() =>
    runCases([SEARCH_CASE], fakePair, responder(reply(200, SEARCH_BODY), reply(200, SEARCH_BODY))),
  );
  assert.deepEqual(result, { passed: 1, failed: 0, unverified: 0 });
});

test("expected 502 error cases still PASS when both sides match", async () => {
  const { result } = await quietly(() =>
    runCases(
      [EXPECTED_502_CASE],
      fakePair,
      responder(reply(502, NETWORK_ERROR), reply(502, NETWORK_ERROR)),
    ),
  );
  assert.deepEqual(result, { passed: 1, failed: 0, unverified: 0 });
});

test("normal-case 502 with different bodies is a DIFF, not unverified", async () => {
  const other = JSON.stringify({ error: "GitHub 暂时无法返回数据（404）" });
  const { result } = await quietly(() =>
    runCases([IMAGES_CASE], fakePair, responder(reply(502, NETWORK_ERROR), reply(502, other))),
  );
  assert.deepEqual(result, { passed: 0, failed: 1, unverified: 0 });
});

test("compareReply flags non-200 replies for expectStatus: 200 cases", () => {
  const diffs = compareReply(
    SEARCH_CASE,
    reply(502, NETWORK_ERROR),
    reply(502, NETWORK_ERROR),
  );
  assert.ok(diffs.length > 0, "502/502 must not compare as equal");
  assert.ok(diffs.some((line) => line.includes("期望 200")));
});

let failed = 0;
for (const { name, fn } of TESTS) {
  try {
    await fn();
    console.log(`ok - ${name}`);
  } catch (error) {
    failed += 1;
    console.error(`not ok - ${name}`);
    console.error(error?.stack ?? error);
  }
}
if (failed > 0) process.exit(1);
console.log(`\n${TESTS.length} tests passed`);
