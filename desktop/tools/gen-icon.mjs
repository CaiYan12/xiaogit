// Regenerates desktop/icon.ico (multi-size PNG-in-ICO) and desktop/icon-32.rgba
// (32x32 raw RGBA for the runtime window icon) from the rainbow cat logo in
// public/index.html. Requires Node 22+ and a local Chrome/Edge; no npm packages.
//
// Usage: node desktop/tools/gen-icon.mjs

import { spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { inflateSync } from "node:zlib";

const SIZES = [16, 24, 32, 48, 64, 128, 256];
const desktopDir = dirname(dirname(fileURLToPath(import.meta.url)));

// Square tile version of the logo (public/index.html lines 13-52): the same
// rainbow gradient and "reading cat" group, centered on a 44x44 canvas.
const SVG = `
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 44 44" width="100%" height="100%">
  <defs>
    <linearGradient id="logo-rainbow" x1="0%" y1="15%" x2="100%" y2="85%">
      <stop stop-color="#ed235d"/>
      <stop offset=".18" stop-color="#ed5720"/>
      <stop offset=".32" stop-color="#e79b00"/>
      <stop offset=".48" stop-color="#04a763"/>
      <stop offset=".63" stop-color="#009abb"/>
      <stop offset=".8" stop-color="#3856e8"/>
      <stop offset="1" stop-color="#a02bce"/>
    </linearGradient>
  </defs>
  <rect x="1" y="1" width="42" height="42" rx="10" fill="url(#logo-rainbow)"/>
  <g fill="white" transform="translate(0 1.5)">
    <g id="reading-cat">
      <path d="M10 19Q8 15 10 11L10 5Q10 3 12 4L17 7Q22 6 27 7L32 4Q34 3 34 5V11Q36 15 34 19L22 23Z" stroke="#0d0d0f" stroke-width="1.6" stroke-linejoin="round"/>
      <g fill="#0d0d0f">
        <ellipse cx="16.5" cy="13" rx="1.4" ry="1.9"/>
        <ellipse cx="27.5" cy="13" rx="1.4" ry="1.9"/>
        <path d="M20.5 14Q22 13.4 23.5 14Q22 17 20.5 14Z"/>
      </g>
      <path d="M8 18Q15 17.5 22 21Q29 17.5 36 18V34Q29 34 22 38Q15 34 8 34Z" stroke="#0d0d0f" stroke-width="1.6" stroke-linejoin="round"/>
      <path d="M22 21V37" stroke="#0d0d0f" stroke-width="1.4"/>
      <g stroke="#0d0d0f" stroke-width="1.5">
        <rect x="4.5" y="22" width="9" height="8" rx="4"/>
        <rect x="30.5" y="22" width="9" height="8" rx="4"/>
      </g>
      <path d="M26 24V31M26 28Q29 28 29 25" stroke="#0d0d0f" stroke-width="1.25" fill="none"/>
      <g fill="#0d0d0f"><circle cx="26" cy="24" r="1.1"/><circle cx="26" cy="31" r="1.1"/><circle cx="29" cy="25" r="1.1"/></g>
    </g>
  </g>
</svg>`;

const HTML = `<!doctype html><html><head><meta charset="utf-8"><style>
html,body{margin:0;padding:0;background:transparent;overflow:hidden}
svg{display:block;width:100vw;height:100vh}
</style></head><body>${SVG}</body></html>`;

function findBrowser() {
  const candidates = [
    process.env.CHROME_PATH,
    "C:/Program Files/Google/Chrome/Application/chrome.exe",
    "C:/Program Files (x86)/Google/Chrome/Application/chrome.exe",
    "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe",
    "C:/Program Files/Microsoft/Edge/Application/msedge.exe",
  ].filter(Boolean);
  const found = candidates.find((p) => existsSync(p));
  if (!found) throw new Error("Chrome or Edge not found; set CHROME_PATH");
  return found;
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

async function launchBrowser(profileDir) {
  const child = spawn(
    findBrowser(),
    [
      "--headless=new",
      "--disable-gpu",
      "--no-first-run",
      "--no-default-browser-check",
      "--remote-debugging-port=0",
      `--user-data-dir=${profileDir}`,
      "about:blank",
    ],
    { stdio: "ignore" },
  );
  const portFile = join(profileDir, "DevToolsActivePort");
  for (let i = 0; i < 100 && !existsSync(portFile); i++) await sleep(100);
  if (!existsSync(portFile)) throw new Error("Chrome did not open a DevTools port");
  const port = readFileSync(portFile, "utf8").split(/\r?\n/)[0];
  let target;
  for (let i = 0; i < 50 && !target; i++) {
    const list = await fetch(`http://127.0.0.1:${port}/json/list`).then((r) => r.json());
    target = list.find((t) => t.type === "page" && t.webSocketDebuggerUrl);
    if (!target) await sleep(100);
  }
  if (!target) throw new Error("Chrome page target not found");
  return { child, wsUrl: target.webSocketDebuggerUrl };
}

async function connect(wsUrl) {
  const ws = new WebSocket(wsUrl);
  await new Promise((resolve, reject) => {
    ws.onopen = resolve;
    ws.onerror = () => reject(new Error("DevTools WebSocket failed"));
  });
  let nextId = 0;
  const pending = new Map();
  ws.onmessage = (event) => {
    const message = JSON.parse(event.data);
    const entry = pending.get(message.id);
    if (!entry) return;
    pending.delete(message.id);
    if (message.error) entry.reject(new Error(message.error.message));
    else entry.resolve(message.result);
  };
  const send = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const id = ++nextId;
      pending.set(id, { resolve, reject });
      ws.send(JSON.stringify({ id, method, params }));
    });
  return { send, close: () => ws.close() };
}

async function renderPng(cdp, pageUrl, size) {
  await cdp.send("Emulation.setDeviceMetricsOverride", {
    width: size,
    height: size,
    deviceScaleFactor: 1,
    mobile: false,
  });
  await cdp.send("Emulation.setDefaultBackgroundColorOverride", {
    color: { r: 0, g: 0, b: 0, a: 0 },
  });
  await cdp.send("Page.navigate", { url: pageUrl });
  for (let i = 0; i < 100; i++) {
    const { result } = await cdp.send("Runtime.evaluate", {
      expression: "document.readyState === 'complete' && !!document.querySelector('svg')",
      returnByValue: true,
    });
    if (result.value === true) break;
    await sleep(50);
  }
  const { data } = await cdp.send("Page.captureScreenshot", {
    format: "png",
    fromSurface: true,
    clip: { x: 0, y: 0, width: size, height: size, scale: 1 },
  });
  return Buffer.from(data, "base64");
}

// Minimal PNG decoder: 8-bit RGB/RGBA, no interlacing (what Chrome emits).
function decodePng(png) {
  if (png.readUInt32BE(0) !== 0x89504e47) throw new Error("not a PNG");
  let width = 0;
  let height = 0;
  let colorType = 0;
  const idat = [];
  for (let pos = 8; pos < png.length; ) {
    const len = png.readUInt32BE(pos);
    const type = png.toString("ascii", pos + 4, pos + 8);
    const data = png.subarray(pos + 8, pos + 8 + len);
    if (type === "IHDR") {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      if (data[8] !== 8 || data[12] !== 0) throw new Error("unsupported PNG format");
      colorType = data[9];
    } else if (type === "IDAT") {
      idat.push(data);
    }
    pos += 12 + len;
  }
  if (colorType !== 2 && colorType !== 6) throw new Error(`unsupported PNG color type ${colorType}`);
  const channels = colorType === 6 ? 4 : 3;
  const raw = inflateSync(Buffer.concat(idat));
  const stride = width * channels;
  const pixels = Buffer.alloc(width * height * channels);
  const paeth = (a, b, c) => {
    const p = a + b - c;
    const pa = Math.abs(p - a);
    const pb = Math.abs(p - b);
    const pc = Math.abs(p - c);
    return pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
  };
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)];
    for (let x = 0; x < stride; x++) {
      const value = raw[y * (stride + 1) + 1 + x];
      const left = x >= channels ? pixels[y * stride + x - channels] : 0;
      const up = y > 0 ? pixels[(y - 1) * stride + x] : 0;
      const upLeft = y > 0 && x >= channels ? pixels[(y - 1) * stride + x - channels] : 0;
      let out;
      switch (filter) {
        case 0: out = value; break;
        case 1: out = value + left; break;
        case 2: out = value + up; break;
        case 3: out = value + ((left + up) >> 1); break;
        case 4: out = value + paeth(left, up, upLeft); break;
        default: throw new Error(`bad PNG filter ${filter}`);
      }
      pixels[y * stride + x] = out & 0xff;
    }
  }
  if (channels === 4) return { width, height, rgba: pixels };
  const rgba = Buffer.alloc(width * height * 4);
  for (let i = 0, j = 0; i < pixels.length; i += 3, j += 4) {
    rgba[j] = pixels[i];
    rgba[j + 1] = pixels[i + 1];
    rgba[j + 2] = pixels[i + 2];
    rgba[j + 3] = 255;
  }
  return { width, height, rgba };
}

function buildIco(images) {
  const header = Buffer.alloc(6);
  header.writeUInt16LE(0, 0);
  header.writeUInt16LE(1, 2);
  header.writeUInt16LE(images.length, 4);
  const entries = [];
  let offset = 6 + images.length * 16;
  for (const { size, png } of images) {
    const entry = Buffer.alloc(16);
    entry[0] = size >= 256 ? 0 : size;
    entry[1] = size >= 256 ? 0 : size;
    entry[2] = 0;
    entry[3] = 0;
    entry.writeUInt16LE(1, 4);
    entry.writeUInt16LE(32, 6);
    entry.writeUInt32LE(png.length, 8);
    entry.writeUInt32LE(offset, 12);
    entries.push(entry);
    offset += png.length;
  }
  return Buffer.concat([header, ...entries, ...images.map((i) => i.png)]);
}

const workDir = mkdtempSync(join(tmpdir(), "xiaogit-icon-"));
const pagePath = join(workDir, "icon.html");
writeFileSync(pagePath, HTML, "utf8");
const pageUrl = "file:///" + pagePath.replace(/\\/g, "/").replace(/ /g, "%20");
const { child, wsUrl } = await launchBrowser(join(workDir, "profile"));
try {
  const cdp = await connect(wsUrl);
  await cdp.send("Page.enable");
  const images = [];
  for (const size of SIZES) {
    images.push({ size, png: await renderPng(cdp, pageUrl, size) });
  }
  cdp.close();
  writeFileSync(join(desktopDir, "icon.ico"), buildIco(images));
  const rgba32 = decodePng(images.find((i) => i.size === 32).png);
  if (rgba32.width !== 32 || rgba32.height !== 32) throw new Error("unexpected 32px render size");
  writeFileSync(join(desktopDir, "icon-32.rgba"), rgba32.rgba);
  console.log(`wrote icon.ico (${images.length} sizes) and icon-32.rgba (${rgba32.width}x${rgba32.height})`);
} finally {
  child.kill();
  await sleep(300);
  rmSync(workDir, { recursive: true, force: true });
}
