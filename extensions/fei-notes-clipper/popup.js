const $ = (id) => document.getElementById(id);
const message = (key) => chrome.i18n.getMessage(key);
const modes = ["article", "selection", "link"];
let pageAvailable = false;
let saving = false;
let pastedHtml = "";

function localize() {
  document.documentElement.lang = chrome.i18n.getUILanguage();
  document.title = message("extName");
  for (const el of document.querySelectorAll("[data-message]")) el.textContent = message(el.dataset.message);
  for (const el of document.querySelectorAll("[data-placeholder]")) {
    el.placeholder = message(el.dataset.placeholder);
    el.setAttribute("aria-label", el.placeholder);
  }
}

async function activeTab() {
  const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
  return tab;
}

function setStatus(kind, text) {
  const el = $("status");
  el.textContent = text || "";
  el.parentElement.dataset.state = kind || "";
  el.parentElement.hidden = !text;
}

function busy(on) {
  saving = on;
  for (const id of [...modes, "area"]) $(id).disabled = on || !pageAvailable;
  for (const id of ["paste", "paste-content", "paste-cancel"]) $(id).disabled = on;
  updatePastePreview(on);
}

function textToHtml(text) {
  return text.split(/\r\n?|\n/).map((line) => {
    const paragraph = document.createElement("p");
    paragraph.textContent = line;
    return paragraph.outerHTML;
  }).join("");
}

function updatePastePreview(pending = false) {
  $("paste-preview").hidden = !pastedHtml;
  $("paste-save").disabled = pending || !(pastedHtml || $("paste-content").value.trim());
}

function installPaste() {
  const panel = $("paste-panel");
  const input = $("paste-content");
  const toggle = $("paste");
  function show(open) {
    panel.hidden = !open;
    $("try-page").hidden = open || pageAvailable || !$("try-page").dataset.available;
    toggle.setAttribute("aria-expanded", String(open));
    setStatus("", "");
    (open ? input : toggle).focus();
  }
  toggle.addEventListener("click", () => show(panel.hidden));
  $("paste-cancel").addEventListener("click", () => {
    pastedHtml = input.value = "";
    updatePastePreview();
    show(false);
  });
  input.addEventListener("input", () => {
    pastedHtml = "";
    updatePastePreview();
  });
  input.addEventListener("paste", (event) => {
    // Preserve rich HTML when it represents the whole field. Edits use the text shown.
    if (!event.isTrusted || input.selectionStart !== 0 || input.selectionEnd !== input.value.length) return;
    const html = event.clipboardData?.getData("text/html").trim();
    if (!html) return;
    event.preventDefault();
    pastedHtml = html;
    input.value = event.clipboardData.getData("text/plain");
    updatePastePreview();
  });
  panel.addEventListener("submit", async (event) => {
    event.preventDefault();
    if ($("paste-save").disabled) return;
    const html = pastedHtml || textToHtml(input.value);
    if (await save({ type: "fei-notes-clip", mode: "paste", html })) {
      pastedHtml = input.value = "";
      updatePastePreview();
    }
  });
}

async function init() {
  localize();
  $("build-version").textContent = `v${chrome.runtime.getManifest().version}`;
  installPaste();
  busy(false);
  $("shortcuts").addEventListener("click", async () => {
    const page = navigator.userAgent.includes("Edg/") ? "edge://extensions/shortcuts" : "chrome://extensions/shortcuts";
    try {
      await chrome.tabs.create({ url: page });
      window.close();
    } catch (_) {
      setStatus("err", message("shortcutOpenFailed"));
    }
  });
  $("open-sample").addEventListener("click", async () => {
    try {
      await chrome.tabs.create({ url: "https://feinotes.app/" });
      window.close();
    } catch (_) {
      setStatus("err", message("clipFailed"));
    }
  });
  const tab = await activeTab();
  if (!tab) { $("page").textContent = message("pageMissing"); return; }
  $("page").textContent = tab.title || message("pageUntitled");
  if (!/^https?:\/\//i.test(tab.url || "")) {
    $("try-page").dataset.available = "true";
    $("try-page").hidden = !$("paste-panel").hidden;
    return;
  }
  $("site").textContent = new URL(tab.url).host;
  $("site").hidden = false;
  pageAvailable = true;
  busy(saving);
  $("article").classList.add("primary");

  for (const mode of modes) {
    $(mode).addEventListener("click", () => save({ type: "fei-notes-clip", tabId: tab.id, mode }));
  }
  $("area").addEventListener("click", async () => {
    busy(true);
    setStatus("", "");
    try {
      const result = await chrome.runtime.sendMessage({ type: "fei-notes-area-start", tabId: tab.id });
      if (result?.ok) { window.close(); return; }
      setStatus("err", result?.error || message("pickerUnavailable"));
    } catch (_) {
      setStatus("err", message("pickerUnavailable"));
    } finally {
      busy(false);
    }
  });
  // Highlight the likely action without moving keyboard focus.
  try {
    const sel = await chrome.scripting.executeScript({
      target: { tabId: tab.id },
      func: () => {
        const s = window.getSelection && window.getSelection();
        if (!s || s.isCollapsed) return false;
        return !!(s.toString().trim() || s.getRangeAt(0).cloneContents().querySelector("img[src]"));
      },
    });
    if (sel?.[0]?.result) {
      $("article").classList.remove("primary");
      $("selection").classList.add("primary");
    }
  } catch (_) {} // The default action remains highlighted if injection is unavailable.
}

async function save(request) {
  busy(true);
  setStatus("pending", message("savePending"));
  try {
    const result = await chrome.runtime.sendMessage(request);
    if (result && result.ok) {
      if (result.picking) { window.close(); return; }
      setStatus("ok", result.toast || message("saved"));
      return true;
    } else {
      setStatus("err", result?.error || message("clipFailed"));
    }
  } catch (_) {
    setStatus("err", message("clipFailed"));
  } finally {
    busy(false);
  }
}

init().catch(() => { $("page").textContent = message("pageMissing"); });
