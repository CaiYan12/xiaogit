// Node harness: drives src/download_ui.js against a tiny fake DOM + fake clock.
// Run by tests/download_ui.rs (and directly: `node desktop/tests/download_ui.mjs`).
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";
import vm from "node:vm";
import assert from "node:assert/strict";

const here = dirname(fileURLToPath(import.meta.url));
const source = readFileSync(join(here, "..", "src", "download_ui.js"), "utf8");

function makeEnv() {
  let now = 0;
  let nextTimerId = 1;
  const timers = new Map();
  const createdElements = [];
  const appendedToDocument = [];
  const pageQueries = [];
  const ipcMessages = [];

  class Element {
    constructor(tag) {
      this.nodeType = 1;
      this.tagName = String(tag).toUpperCase();
      this.children = [];
      this.parentNode = null;
      this.attributes = new Map();
      this.style = {};
      this.textContent = "";
      this.className = "";
      this.id = "";
      this.shadowRoot = null;
      this.listeners = [];
    }
    setAttribute(name, value) {
      this.attributes.set(name, String(value));
    }
    getAttribute(name) {
      return this.attributes.has(name) ? this.attributes.get(name) : null;
    }
    hasAttribute(name) {
      return this.attributes.has(name);
    }
    appendChild(child) {
      child.parentNode = this;
      this.children.push(child);
      return child;
    }
    attachShadow() {
      this.shadowRoot = new Element("#shadow-root");
      return this.shadowRoot;
    }
    addEventListener(type, fn, capture) {
      this.listeners.push({ type, fn, capture: !!capture });
    }
    querySelector(selector) {
      pageQueries.push(selector);
      return null;
    }
    getElementById() {
      pageQueries.push("getElementById");
      return null;
    }
  }

  class AnchorElement extends Element {
    constructor() {
      super("a");
    }
    get download() {
      return this.getAttribute("download") ?? "";
    }
    set download(value) {
      this.setAttribute("download", value);
    }
    click() {
      this.clicked = (this.clicked ?? 0) + 1;
    }
  }

  const documentElement = new Element("html");
  const body = new Element("body");
  documentElement.appendChild(body);
  const pageToast = new Element("div");
  pageToast.id = "toast";
  pageToast.textContent = "";
  body.appendChild(pageToast);
  const pageButton = new Element("button");
  pageButton.className = "pill";
  body.appendChild(pageButton);

  const documentListeners = [];
  const document = {
    documentElement,
    body,
    createElement(tag) {
      const el = String(tag).toLowerCase() === "a" ? new AnchorElement() : new Element(tag);
      createdElements.push(el);
      return el;
    },
    addEventListener(type, fn, capture) {
      documentListeners.push({ type, fn, capture: !!capture });
    },
    querySelector(selector) {
      pageQueries.push(selector);
      return null;
    },
    querySelectorAll(selector) {
      pageQueries.push(selector);
      return [];
    },
    getElementById(id) {
      pageQueries.push(id);
      return null;
    },
  };
  const originalAppend = body.appendChild.bind(body);
  body.appendChild = (child) => {
    appendedToDocument.push(child);
    return originalAppend(child);
  };

  const sandbox = {
    document,
    HTMLAnchorElement: AnchorElement,
    setTimeout(fn, delay = 0) {
      const id = nextTimerId++;
      timers.set(id, { fn, at: now + Math.max(0, Number(delay) || 0) });
      return id;
    },
    clearTimeout(id) {
      timers.delete(id);
    },
    Date: { now: () => now },
    JSON,
    Math,
    Object,
    String,
    console,
  };
  sandbox.window = sandbox;
  sandbox.ipc = { postMessage: (msg) => ipcMessages.push(msg) };
  vm.createContext(sandbox);
  vm.runInContext(source, sandbox, { filename: "download_ui.js" });

  function advance(ms) {
    const target = now + ms;
    for (;;) {
      let due = null;
      for (const [id, timer] of timers) {
        if (timer.at <= target && (due === null || timer.at < due.timer.at || (timer.at === due.timer.at && id < due.id))) {
          due = { id, timer };
        }
      }
      if (!due) break;
      timers.delete(due.id);
      now = due.timer.at;
      due.timer.fn();
    }
    now = target;
  }

  function overlay() {
    return appendedToDocument.find((el) => el.tagName === "XIAOGIT-DESKTOP-OVERLAY") ?? null;
  }
  function part(name) {
    const host = overlay();
    if (!host || !host.shadowRoot) return null;
    return host.shadowRoot.children
      .flatMap((child) => child.children.length ? child.children : [child])
      .find((el) => el.className === name) ?? null;
  }
  function shadowText() {
    const host = overlay();
    return host?.shadowRoot?.children?.map((c) => c.textContent ?? "").join("") ?? "";
  }

  return {
    sandbox,
    document,
    documentListeners,
    createdElements,
    appendedToDocument,
    pageQueries,
    ipcMessages,
    pageToast,
    pageButton,
    advance,
    overlay,
    part,
    shadowText,
  };
}

const PATH = String.raw`C:\Users\me\Downloads\xiaogit-recommend.mjs`;
const RESULTS = [];

function test(name, fn) {
  try {
    fn();
    RESULTS.push({ name, ok: true });
  } catch (error) {
    RESULTS.push({ name, ok: false, error });
  }
}

test("exposes namespace and stays invisible until a download starts", () => {
  const env = makeEnv();
  assert.equal(typeof env.sandbox.__xiaogitDesktop.downloadStart, "function");
  assert.equal(typeof env.sandbox.__xiaogitDesktop.downloadDone, "function");
  assert.equal(env.overlay(), null);
  assert.equal(env.pageQueries.length, 0, "must not query page nodes");
  assert.equal(env.pageToast.textContent, "");
});

test("downloadStart shows a shadow-DOM progress bar without touching page nodes", () => {
  const env = makeEnv();
  env.sandbox.__xiaogitDesktop.downloadStart(1);
  const host = env.overlay();
  assert.ok(host, "overlay host appended");
  assert.equal(host.id, "");
  assert.equal(host.className, "");
  assert.ok(host.shadowRoot, "uses shadow root");
  assert.equal(host.style.display, "block");
  assert.equal(env.part("bar").style.display, "block");
  assert.equal(env.part("label").style.display, "none");
  assert.equal(env.pageQueries.length, 0, "must not query page nodes");
  assert.equal(env.pageToast.textContent, "");
  assert.equal(env.pageButton.className, "pill");
});

test("done after 100ms keeps the bar until the 400ms floor, then shows path for 3s", () => {
  const env = makeEnv();
  env.sandbox.__xiaogitDesktop.downloadStart(1);
  env.advance(100);
  env.sandbox.__xiaogitDesktop.downloadDone(1, true, PATH);
  env.advance(299);
  assert.equal(env.part("bar").style.display, "block", "bar still visible at 399ms");
  assert.equal(env.part("label").textContent, "");
  env.advance(1);
  assert.equal(env.part("bar").style.display, "none");
  assert.equal(env.part("label").style.display, "block");
  assert.equal(env.part("label").textContent, "已保存到 " + PATH);
  assert.equal(env.overlay().style.display, "block");
  env.advance(2999);
  assert.equal(env.overlay().style.display, "block", "toast still visible just before 3s");
  env.advance(1);
  assert.equal(env.overlay().style.display, "none", "toast hidden after ~3s");
});

test("instant download still shows the bar for ~400ms", () => {
  const env = makeEnv();
  env.sandbox.__xiaogitDesktop.downloadStart(1);
  env.sandbox.__xiaogitDesktop.downloadDone(1, true, PATH);
  assert.equal(env.part("bar").style.display, "block");
  env.advance(399);
  assert.equal(env.part("bar").style.display, "block");
  assert.equal(env.part("label").textContent, "");
  env.advance(1);
  assert.equal(env.part("label").textContent, "已保存到 " + PATH);
});

test("done without start still shows the bar for ~400ms before the toast", () => {
  const env = makeEnv();
  env.sandbox.__xiaogitDesktop.downloadDone(1, true, PATH);
  assert.equal(env.part("bar").style.display, "block");
  env.advance(400);
  assert.equal(env.part("label").textContent, "已保存到 " + PATH);
});

test("failure shows 导出失败 without a path", () => {
  const env = makeEnv();
  env.sandbox.__xiaogitDesktop.downloadStart(1);
  env.sandbox.__xiaogitDesktop.downloadDone(1, false, PATH);
  env.advance(400);
  assert.equal(env.part("bar").style.display, "none");
  assert.equal(env.part("label").textContent, "导出失败");
  env.advance(3000);
  assert.equal(env.overlay().style.display, "none");
});

test("success without path falls back to 已保存", () => {
  const env = makeEnv();
  env.sandbox.__xiaogitDesktop.downloadStart(1);
  env.sandbox.__xiaogitDesktop.downloadDone(1, true, null);
  env.advance(400);
  assert.equal(env.part("label").textContent, "已保存");
});

test("out-of-order done before start still reaches the toast", () => {
  const env = makeEnv();
  env.sandbox.__xiaogitDesktop.downloadDone(1, true, PATH);
  env.sandbox.__xiaogitDesktop.downloadStart(1);
  env.advance(399);
  assert.equal(env.part("bar").style.display, "block");
  env.advance(1);
  assert.equal(env.part("label").textContent, "已保存到 " + PATH);
});

test("a second export restarts the bar and replaces the pending toast", () => {
  const env = makeEnv();
  env.sandbox.__xiaogitDesktop.downloadStart(1);
  env.sandbox.__xiaogitDesktop.downloadDone(1, true, PATH);
  env.advance(400);
  assert.equal(env.part("label").textContent, "已保存到 " + PATH);
  env.sandbox.__xiaogitDesktop.downloadStart(2);
  assert.equal(env.part("bar").style.display, "block");
  assert.equal(env.part("label").textContent, "");
  env.advance(3000);
  assert.equal(env.part("bar").style.display, "block", "previous toast timer must not hide the new progress");
  env.sandbox.__xiaogitDesktop.downloadDone(2, false, null);
  env.advance(400);
  assert.equal(env.part("label").textContent, "导出失败");
});

const SECOND_PATH = String.raw`C:\Users\me\Downloads\xiaogit-board.mjs`;

test("overlapping export keeps the bar while the second is still running", () => {
  const env = makeEnv();
  env.sandbox.__xiaogitDesktop.downloadStart(1);
  env.sandbox.__xiaogitDesktop.downloadDone(1, true, PATH);
  env.advance(300);
  env.sandbox.__xiaogitDesktop.downloadStart(2);
  // 400ms：A 的最短显示到期，但 B 仍在进行，A 的提示不能盖掉进度条。
  env.advance(100);
  assert.equal(env.part("bar").style.display, "block", "bar must stay while B is running");
  assert.equal(env.part("label").textContent, "", "A's toast must not replace B's progress");
  env.sandbox.__xiaogitDesktop.downloadDone(2, true, SECOND_PATH);
  env.advance(299);
  assert.equal(env.part("bar").style.display, "block", "B keeps its own 400ms floor");
  env.advance(1);
  assert.equal(env.part("label").textContent, "已保存到 " + SECOND_PATH);
});

test("second export keeps its own 400ms floor when the first finishes earlier", () => {
  const env = makeEnv();
  env.sandbox.__xiaogitDesktop.downloadStart(1);
  env.sandbox.__xiaogitDesktop.downloadDone(1, true, PATH);
  env.advance(300);
  env.sandbox.__xiaogitDesktop.downloadStart(2);
  env.sandbox.__xiaogitDesktop.downloadDone(2, true, SECOND_PATH);
  // 400ms：A 的计时到期，B 只经过了 100ms，不能被 A 的成功提示截断。
  env.advance(100);
  assert.equal(env.part("bar").style.display, "block", "A's timer must not cut B's floor short");
  assert.equal(env.part("label").textContent, "");
  env.advance(299);
  assert.equal(env.part("bar").style.display, "block");
  env.advance(1);
  assert.equal(env.part("label").textContent, "已保存到 " + SECOND_PATH);
});

test("interleaved exports with ids finish independently", () => {
  const env = makeEnv();
  env.sandbox.__xiaogitDesktop.downloadStart(1);
  env.advance(300);
  env.sandbox.__xiaogitDesktop.downloadStart(2);
  env.sandbox.__xiaogitDesktop.downloadDone(2, true, SECOND_PATH);
  env.advance(200); // 500ms：导出 1 失败，导出 2 仍在最短显示期内。
  env.sandbox.__xiaogitDesktop.downloadDone(1, false, null);
  assert.equal(env.part("bar").style.display, "block");
  assert.equal(env.part("label").textContent, "", "failed export 1 must not toast over export 2");
  env.advance(199);
  assert.equal(env.part("bar").style.display, "block");
  env.advance(1);
  assert.equal(env.part("label").textContent, "导出失败", "failure must not be hidden by later success");
});

test("a failed export still reports failure after a later export succeeds", () => {
  const env = makeEnv();
  env.sandbox.__xiaogitDesktop.downloadStart(1);
  env.sandbox.__xiaogitDesktop.downloadDone(1, false, null);
  env.advance(300);
  env.sandbox.__xiaogitDesktop.downloadStart(2);
  env.advance(100); // 400ms：导出 1 的失败计时到期，导出 2 仍在进行。
  assert.equal(env.part("bar").style.display, "block");
  env.sandbox.__xiaogitDesktop.downloadDone(2, true, SECOND_PATH);
  env.advance(300); // 700ms：导出 2 的最短显示到期。
  assert.equal(env.part("label").textContent, "导出失败", "failure must not be lost behind later success");
});

test("a failure toast does not leak into the next export", () => {
  const env = makeEnv();
  env.sandbox.__xiaogitDesktop.downloadStart(1);
  env.sandbox.__xiaogitDesktop.downloadDone(1, false, null);
  env.advance(400);
  assert.equal(env.part("label").textContent, "导出失败");
  env.advance(3000);
  env.sandbox.__xiaogitDesktop.downloadStart(2);
  env.sandbox.__xiaogitDesktop.downloadDone(2, true, SECOND_PATH);
  env.advance(400);
  assert.equal(env.part("label").textContent, "已保存到 " + SECOND_PATH);
});

test("fallback reports a[download] clicks via IPC without bubbling from detached links", () => {
  const env = makeEnv();
  const anchor = env.document.createElement("a");
  anchor.setAttribute("download", "xiaogit-board.mjs");
  const child = env.document.createElement("span");
  anchor.appendChild(child);
  const clickListener = env.documentListeners.find((l) => l.type === "click");
  assert.ok(clickListener, "document click listener registered");
  clickListener.fn({ target: child });
  assert.equal(env.ipcMessages.length, 1);
  assert.deepEqual(JSON.parse(env.ipcMessages[0]), { type: "export", name: "xiaogit-board.mjs" });

  clickListener.fn({ target: env.pageButton });
  assert.equal(env.ipcMessages.length, 1, "non-download clicks ignored");

  // The page exports via a detached anchor: `link.download = ...; link.click();`
  const detached = env.document.createElement("a");
  detached.download = "xiaogit-channel.mjs";
  detached.click();
  assert.equal(env.ipcMessages.length, 2);
  assert.deepEqual(JSON.parse(env.ipcMessages[1]), { type: "export", name: "xiaogit-channel.mjs" });
  assert.equal(detached.clicked, 1, "original anchor click still runs");
});

test("downloads still work when window.ipc is absent", () => {
  const env = makeEnv();
  delete env.sandbox.ipc;
  const anchor = env.document.createElement("a");
  anchor.download = "xiaogit-recommend.mjs";
  anchor.click();
  assert.equal(env.ipcMessages.length, 0);
  env.sandbox.__xiaogitDesktop.downloadStart(1);
  assert.equal(env.part("bar").style.display, "block");
});

let failed = 0;
for (const result of RESULTS) {
  if (result.ok) {
    console.log(`ok - ${result.name}`);
  } else {
    failed += 1;
    console.error(`not ok - ${result.name}`);
    console.error(result.error?.stack ?? result.error);
  }
}
if (failed > 0) process.exit(1);
console.log(`\n${RESULTS.length} tests passed`);
