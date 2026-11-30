const HOST = "app.feinotes.clip";
const MODES = ["article", "selection", "link"];
const message = (key) => chrome.i18n.getMessage(key);
const TOAST = {
  article: "savedArticle",
  selection: "savedSelection",
  link: "savedLink",
  paste: "savedPaste",
  "link-fallback": "savedFallback",
};

chrome.runtime.onInstalled.addListener(() => {
  chrome.contextMenus.removeAll(() => {
    const title = (key) => `${message("extName")} · ${message(key)}`;
    chrome.contextMenus.create({ id: "clip-article", title: title("actionArticle"), contexts: ["page"] });
    chrome.contextMenus.create({ id: "clip-selection", title: title("actionSelection"), contexts: ["selection"] });
    chrome.contextMenus.create({ id: "clip-link", title: title("actionLink"), contexts: ["page", "link"] });
  });
});

chrome.contextMenus.onClicked.addListener((info, tab) => {
  const mode = info.menuItemId.slice("clip-".length);
  if (tab?.id != null && MODES.includes(mode)) {
    clipFromBrowser(tab.id, mode, info.frameId, info.linkUrl);
  }
});

chrome.commands.onCommand.addListener((command, tab) => {
  const mode = command.slice("clip-".length);
  if (tab?.id != null && (MODES.includes(mode) || mode === "area")) clipFromBrowser(tab.id, mode);
});

function fromExtensionPage(sender) {
  const url = sender.url || "";
  return !sender.tab || url.startsWith(chrome.runtime.getURL(""));
}

chrome.runtime.onMessage.addListener((msg, sender, send) => {
  let task;
  if (msg?.type === "fei-notes-area-start" && fromExtensionPage(sender)) {
    task = startAreaPicker(msg.tabId);
  } else if (msg?.type === "fei-notes-image-crops" && sender.tab && sender.frameId === 0) {
    captureImageCrops(msg, sender).then(send, () => send(null));
    return true;
  } else if (msg?.type === "fei-notes-area-save" && sender.tab && sender.frameId === 0) {
    task = clipPickedArea(msg.page, sender.tab);
  } else if (msg?.type === "fei-notes-clip" && fromExtensionPage(sender)) {
    if (msg.mode === "paste") task = clipPaste(msg.html);
    else if (MODES.includes(msg.mode)) task = clipTab(msg.tabId, msg.mode);
  } else {
    return;
  }
  if (!task) return;
  task.then(send, () => send({ ok: false, error: message("clipFailed") }));
  return true;
});

async function startAreaPicker(tabId, pickerMode = "element") {
  const target = { tabId };
  try {
    await chrome.scripting.executeScript({ target, files: ["media.js", "images.js", "extract.js", "picker.js"] });
    const [run] = await chrome.scripting.executeScript({
      target,
      func: (mode) => globalThis.FeiNotesClipPicker.start(mode),
      args: [pickerMode || "element"],
    });
    if (!run?.result) return { ok: false, error: message("pickerUnavailable") };
    return { ok: true, picking: true, pickerMode: pickerMode || "element" };
  } catch (_) {
    return { ok: false, error: message("pickerUnavailable") };
  }
}

let nextScreenshot = 0;

async function captureImageCrops({ width, height, rects }, { tab, url }) {
  if (!/^https?:\/\//i.test(url || "") || tab.url !== url ||
      ![width, height].every(n => Number.isInteger(n) && n > 0 && n <= 16384) ||
      !Array.isArray(rects) || !rects.length || rects.length > 48) return null;
  const isSource = current => current.id === tab.id && current.active && current.url === url && !current.pendingUrl;
  let changed = false;
  const activated = info => { if (info.windowId === tab.windowId) changed = true; };
  const updated = (id, info) => { if (id === tab.id && (info.url || info.status === "loading")) changed = true; };
  chrome.tabs.onActivated.addListener(activated);
  chrome.tabs.onUpdated.addListener(updated);
  let screenshot;
  try {
    if (!isSource(await chrome.tabs.get(tab.id)) || changed || Date.now() < nextScreenshot) return null;
    nextScreenshot = Date.now() + 520;
    screenshot = await chrome.tabs.captureVisibleTab(tab.windowId, { format: "png" });
    if (!isSource(await chrome.tabs.get(tab.id)) || changed) return null;
  } finally {
    chrome.tabs.onActivated.removeListener(activated);
    chrome.tabs.onUpdated.removeListener(updated);
  }
  const bitmap = await createImageBitmap(await (await fetch(screenshot)).blob());
  try {
    const sx = bitmap.width / width, sy = bitmap.height / height;
    // The captured bitmap and layout viewport should describe the same view.
    if (Math.abs(sx - sy) > 0.03) return null;
    const crops = [];
    let remaining = 8 * 1024 * 1024;
    for (const rect of rects) {
      const { left, top, width: w, height: h } = rect || {};
      if (![left, top, w, h].every(Number.isFinite) || left < 0 || top < 0 || w < 8 || h < 8 ||
          left + w > width || top + h > height || remaining <= 0) {
        crops.push(null);
        continue;
      }
      const scale = Math.min(sx, sy, 1600 / Math.max(w, h));
      const canvas = new OffscreenCanvas(Math.round(w * scale), Math.round(h * scale));
      canvas.getContext("2d").drawImage(bitmap, left * sx, top * sy, w * sx, h * sy, 0, 0, canvas.width, canvas.height);
      const blob = await canvas.convertToBlob({ type: "image/webp", quality: 0.89 });
      if (blob.type !== "image/webp" || blob.size > 555 * 1024 || blob.size > remaining) {
        crops.push(null);
        continue;
      }
      remaining -= blob.size;
      const bytes = new Uint8Array(await blob.arrayBuffer());
      let binary = "";
      for (let i = 0; i < bytes.length; i += 8192) {
        binary += String.fromCharCode(...bytes.subarray(i, i + 8192));
      }
      crops.push(`data:image/webp;base64,${btoa(binary)}`);
    }
    return crops;
  } finally {
    bitmap.close();
  }
}

async function clipPickedArea(page, tab) {
  if (!page || page.url !== tab.url || !/^https?:\/\//i.test(tab.url || "")) {
    return { ok: false, error: message("pageChanged") };
  }
  return sendClip("selection", page);
}

async function clipFromBrowser(tabId, mode, frameId, linkUrl) {
  try {
    await chrome.action.setBadgeText({ tabId, text: "" });
    const reply = mode === "area" ? await startAreaPicker(tabId) : await clipTab(tabId, mode, frameId, linkUrl);
    if (reply.ok) return;
  } catch (_) {}
  await Promise.allSettled([
    chrome.action.setBadgeBackgroundColor({ tabId, color: "#B42318" }),
    chrome.action.setBadgeText({ tabId, text: "!" }),
  ]);
}

async function clipTab(tabId, mode, frameId = 0, linkUrl) {
  await chrome.action.setBadgeText({ tabId, text: "" });
  const tab = await chrome.tabs.get(tabId);
  const url = linkUrl || tab.url;
  if (!/^https?:\/\//i.test(url || "")) {
    return { ok: false, error: message("pageUnsupported") };
  }
  const page = { title: linkUrl ? "" : tab.title || "", url, html: "" };
  if (mode !== "link") {
    const target = { tabId, frameIds: [mode === "selection" ? frameId : 0] };
    let injected;
    try {
      await chrome.scripting.executeScript({ target, files: ["media.js", "images.js", "extract.js"] });
      injected = true;
    } catch (_) {
      // Restricted browser surfaces can still be saved as links.
    }
    if (injected) {
      const [capture] = await chrome.scripting.executeScript({
        target,
        func: async (mode) => {
          try { return await globalThis.FeiNotesClip.capture(mode); }
          catch (err) {
            const key = err.name === "AbortError" ? "clipCanceled" : err.name === "ClipBusy" ? "clipBusy" : "clipFailed";
            return { error: chrome.i18n.getMessage(key) };
          }
        },
        args: [mode],
      });
      if (capture?.result?.error) return { ok: false, error: capture.result.error };
      const active = await chrome.tabs.get(tabId);
      if (active.url !== url) return { ok: false, error: message("pageChanged") };
      if (capture?.result && (capture.result.url === url || frameId !== 0)) {
        const result = capture.result;
        page.title = result.title;
        page.html = result.html;
        page.incomplete = result.incomplete;
        page.imagesIncomplete = result.imagesIncomplete;
        if (mode === "selection" && result.needRange && !result.html) {
          return startAreaPicker(tabId, "range");
        }
      }
    }
  }
  return sendClip(mode, page);
}

async function clipPaste(html) {
  if (typeof html !== "string" || !html.trim()) {
    return { ok: false, error: message("pasteEmpty") };
  }
  return sendClip("paste", { title: message("pasteDocumentTitle"), url: "", html });
}

async function sendClip(mode, { title, url, html, incomplete, imagesIncomplete }) {
  let reply;
  try {
    reply = await chrome.runtime.sendNativeMessage(HOST, { version: 1, mode, title, url, html });
  } catch (_) {
    return { ok: false, error: message("hostUnavailable") };
  }
  if (!reply?.ok || !Object.hasOwn(TOAST, reply.result)) {
    return { ok: false, error: message("appImportFailed") };
  }
  const toast = reply.result === "link-fallback" ? message(TOAST[reply.result])
    : incomplete ? message("savedPartial")
    : imagesIncomplete ? message("savedImagesPartial") : message(TOAST[reply.result]);
  return { ...reply, incomplete, imagesIncomplete, toast };
}
