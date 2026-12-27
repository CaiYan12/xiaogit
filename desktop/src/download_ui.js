// 小Git书桌面版注入脚本：导出进度条 + 导出提示 + a[download] 点击兜底上报。
//
// 由外壳经 with_initialization_script 注入，命名空间 window.__xiaogitDesktop。
// 自建 Shadow DOM 节点与样式，不读写页面 #toast 或任何页面 id/class。
(function () {
  "use strict";

  var NS = "__xiaogitDesktop";
  if (window[NS]) return;

  var MIN_PROGRESS_MS = 400;
  var TOAST_MS = 3000;
  var IPC_TYPE = "export";
  var OVERLAY_CSS =
    ".capsule{display:flex;align-items:center;justify-content:center;box-sizing:border-box;" +
    "min-width:88px;min-height:40px;background:#222e;color:#fff;border-radius:20px;" +
    "padding:10px 20px;font:14px/1.4 system-ui,-apple-system,'Segoe UI',sans-serif;}" +
    ".label{display:none;white-space:nowrap;max-width:70vw;overflow:hidden;text-overflow:ellipsis;}" +
    ".bar{display:none;width:160px;height:4px;border-radius:999px;" +
    "background:rgba(255,255,255,.28);overflow:hidden;position:relative;}" +
    ".thumb{position:absolute;top:0;bottom:0;width:40%;border-radius:999px;background:#fff;" +
    "animation:xiaogit-desktop-indeterminate 1.1s ease-in-out infinite;}" +
    "@keyframes xiaogit-desktop-indeterminate{0%{left:-40%}100%{left:100%}}";

  var host = null;
  var bar = null;
  var label = null;
  // 进行中或等待最短显示时间的导出：id -> { startedAt, done, timer }。
  // 每次导出独立计时，连续或交叠导出互不覆盖。
  var pending = new Map();
  // 本批（尚未全部结束的导出）里是否有失败：失败优先于成功提示，避免失败反馈被后来的成功盖掉。
  var batchFailed = false;
  var hideTimer = null;

  function now() {
    return Date.now();
  }

  function normalizeId(id) {
    return typeof id === "number" || typeof id === "string" ? id : 0;
  }

  function ensureHost() {
    if (host) return;
    host = document.createElement("xiaogit-desktop-overlay");
    // 视觉模仿页面底部 #toast：fixed、底部居中、pointer-events:none。
    host.style.cssText =
      "position:fixed;left:50%;bottom:45px;transform:translateX(-50%);" +
      "z-index:2147483647;pointer-events:none;display:none;font:inherit;";

    var root = host.attachShadow({ mode: "open" });

    var style = document.createElement("style");
    style.textContent = OVERLAY_CSS;

    var capsule = document.createElement("div");
    capsule.className = "capsule";

    label = document.createElement("span");
    label.className = "label";

    bar = document.createElement("span");
    bar.className = "bar";
    bar.setAttribute("role", "progressbar");
    bar.setAttribute("aria-label", "导出中");
    var thumb = document.createElement("span");
    thumb.className = "thumb";
    bar.appendChild(thumb);

    capsule.appendChild(label);
    capsule.appendChild(bar);
    root.appendChild(style);
    root.appendChild(capsule);
    (document.body || document.documentElement).appendChild(host);
  }

  function clearHide() {
    if (hideTimer !== null) {
      clearTimeout(hideTimer);
      hideTimer = null;
    }
  }

  function showProgress() {
    clearHide();
    ensureHost();
    host.style.display = "block";
    bar.style.display = "block";
    label.style.display = "none";
    label.textContent = "";
  }

  function showToast(done) {
    ensureHost();
    bar.style.display = "none";
    label.style.display = "block";
    if (!done.ok) {
      label.textContent = "导出失败";
    } else {
      label.textContent = done.text ? "已保存到 " + done.text : "已保存";
    }
    host.style.display = "block";
    clearHide();
    hideTimer = setTimeout(function () {
      hideTimer = null;
      if (host) host.style.display = "none";
    }, TOAST_MS);
  }

  function clearEntryTimer(entry) {
    if (entry.timer !== null) {
      clearTimeout(entry.timer);
      entry.timer = null;
    }
  }

  function complete(id) {
    var entry = pending.get(id);
    if (!entry) return;
    pending.delete(id);
    // 还有别的导出在进行：保持进度条，不让先完成的提示盖住它；等最后一个完成再提示。
    if (pending.size > 0) return;
    var failed = batchFailed;
    batchFailed = false;
    showToast(failed ? { ok: false, text: "" } : entry.done || { ok: false, text: "" });
  }

  function downloadStart(id) {
    var key = normalizeId(id);
    // 重复的开始事件，或完成先到（事件乱序）：保留已登记的计时。
    if (pending.has(key)) return;
    if (pending.size === 0) batchFailed = false;
    pending.set(key, { startedAt: now(), done: null, timer: null });
    showProgress();
  }

  function downloadDone(id, ok, path) {
    var key = normalizeId(id);
    var entry = pending.get(key);
    if (!entry) {
      // 完成先到（事件乱序）或缺少 start：从完成时刻起算最短显示时间。
      if (pending.size === 0) batchFailed = false;
      entry = { startedAt: now(), done: null, timer: null };
      pending.set(key, entry);
      showProgress();
    }
    entry.done = { ok: !!ok, text: typeof path === "string" ? path : "" };
    if (!entry.done.ok) batchFailed = true;
    clearEntryTimer(entry);
    var remaining = Math.max(0, MIN_PROGRESS_MS - (now() - entry.startedAt));
    if (remaining === 0) {
      complete(key);
    } else {
      entry.timer = setTimeout(function () {
        entry.timer = null;
        complete(key);
      }, remaining);
    }
  }

  // ---- 兜底：WebView2 对 blob 下载不提供含建议文件名的路径时，上报 a[download] 文件名 ----

  function reportName(name) {
    if (typeof name !== "string" || !name) return;
    try {
      if (window.ipc && typeof window.ipc.postMessage === "function") {
        window.ipc.postMessage(JSON.stringify({ type: IPC_TYPE, name: name }));
      }
    } catch (_) {
      // 忽略上报失败；外壳仍会用默认文件名兜底。
    }
  }

  function reportAnchor(anchor) {
    if (!anchor || typeof anchor.getAttribute !== "function") return;
    var name = anchor.getAttribute("download");
    if (!name && typeof anchor.download === "string") name = anchor.download;
    if (name) reportName(name);
  }

  function anchorFrom(node) {
    while (node && node.nodeType === 1) {
      if (node.tagName === "A" || node.tagName === "a") return node;
      node = node.parentNode;
    }
    return null;
  }

  document.addEventListener(
    "click",
    function (event) {
      var anchor = anchorFrom(event && event.target);
      if (anchor && anchor.hasAttribute && anchor.hasAttribute("download")) {
        reportAnchor(anchor);
      }
    },
    true
  );

  // 页面导出用的是游离 <a> 的 link.click()，事件不会冒泡到 document，
  // 因此在原型上挂钩 click 以捕获这类点击。
  var proto = window.HTMLAnchorElement && window.HTMLAnchorElement.prototype;
  if (proto && typeof proto.click === "function") {
    var originalClick = proto.click;
    proto.click = function () {
      try {
        if (this && this.hasAttribute && this.hasAttribute("download")) {
          reportAnchor(this);
        }
      } catch (_) {
        // 上报失败不影响页面下载本身。
      }
      return originalClick.apply(this, arguments);
    };
  }

  window[NS] = {
    downloadStart: downloadStart,
    downloadDone: downloadDone,
  };
})();
