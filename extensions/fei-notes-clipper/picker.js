// Page overlay shared by the element inspector and the two-endpoint range picker.
(() => {
  globalThis.FeiNotesClipPicker?.abort();
  let stop;

  const message = (key) => chrome.i18n.getMessage(key);
  const EXCLUDED = "script,style,template,[hidden]";
  // Use the popup's Fei Notes surface and accent inside the isolated shadow tree.
  const STYLE = `
    :host{all:initial;position:fixed;inset:0;z-index:2147483647;pointer-events:none;color-scheme:light dark;
      --surface:light-dark(#fff,#262626);--ink:light-dark(#171717,#fafafa);--muted:light-dark(#525252,#a3a3a3);
      --accent:light-dark(#1456f0,#a9bfff);--ring:light-dark(#00000012,#ffffff1a);--hover:light-dark(#f5f5f5,#ffffff0f);
      font:12px/1.4 -apple-system,BlinkMacSystemFont,system-ui,sans-serif;color:var(--ink)}
    :host([hidden]){display:none!important}
    *{box-sizing:border-box}
    [hidden]{display:none!important}
    .box{position:fixed;pointer-events:none}
    .margin{background:#f9cc9d8c}.border{background:#fbe69c9c}.padding{background:#c2df9eaa}.content{background:#82b7ee88}
    .selected{outline:1px solid var(--accent);outline-offset:-1px;background:color-mix(in srgb,var(--accent) 12%,transparent)}
    .tooltip,.toolbar{color:var(--ink);background:var(--surface);box-shadow:0 0 0 1px var(--ring),0 3px 12px #0003}
    .tooltip{position:fixed;display:flex;gap:10px;align-items:center;border-radius:8px;padding:5px 8px;max-width:calc(100vw - 16px);white-space:nowrap}
    code{font:11px ui-monospace,SFMono-Regular,Consolas,monospace;color:var(--accent);overflow:hidden;text-overflow:ellipsis}
    .size,.hint{color:var(--muted);white-space:nowrap}
    .toolbar{position:fixed;left:50%;bottom:16px;transform:translateX(-50%);pointer-events:auto;
      display:flex;align-items:center;gap:6px;border-radius:10px;padding:5px;max-width:calc(100vw - 24px)}
    .breadcrumbs{display:flex;max-width:min(440px,42vw);align-items:center;overflow:auto;scrollbar-width:none}
    .breadcrumbs:empty{display:none}
    button{font:inherit;border:0;border-radius:6px;background:transparent;color:inherit;cursor:pointer;padding:5px 8px;white-space:nowrap}
    button:hover:not(:disabled){background:var(--hover)}
    button:focus-visible{outline:2px solid var(--accent);outline-offset:-2px}
    button[aria-current]{color:var(--accent);background:color-mix(in srgb,var(--accent) 13%,var(--surface))}
    button:disabled{opacity:.46;cursor:default}
    .save{color:light-dark(#fff,#171717);background:var(--accent);font-weight:600}
    .save:hover:not(:disabled){background:color-mix(in srgb,var(--accent) 88%,var(--ink))}
    .save:focus-visible{outline-color:currentColor}
    .divider{width:1px;height:19px;background:var(--ring)}
    .hint{padding:0 5px}
    .result{padding:3px 7px;overflow-wrap:anywhere}
    @media(max-width:620px){.hint{display:none}.breadcrumbs{max-width:32vw}}
  `;

  function make(tag, cls, text) {
    const el = document.createElement(tag);
    if (cls) el.className = cls;
    if (text) el.textContent = text;
    return el;
  }

  function label(el) {
    const classes = [...el.classList].slice(0, 2).map((c) => `.${c}`).join("");
    return el.localName + (el.id ? `#${el.id}` : classes);
  }

  function insetRect(rect, edges, sign = 1) {
    return {
      top: rect.top + edges[0] * sign, right: rect.right - edges[1] * sign,
      bottom: rect.bottom - edges[2] * sign, left: rect.left + edges[3] * sign,
    };
  }

  function box(layer, cls, rect) {
    const width = rect.right - rect.left;
    const height = rect.bottom - rect.top;
    if (width <= 0 || height <= 0) return;
    const el = make("div", `box ${cls}`);
    Object.assign(el.style, { top: `${rect.top}px`, left: `${rect.left}px`, width: `${width}px`, height: `${height}px` });
    layer.appendChild(el);
  }

  function frameRect(rect, el) {
    let frame = { top: 0, left: 0, bottom: innerHeight, right: innerWidth };
    for (let p = el.parentElement; p && p !== document.body; p = p.parentElement) {
      const s = getComputedStyle(p);
      const r = p.getBoundingClientRect();
      if (/auto|scroll|hidden|clip/.test(s.overflowX)) {
        frame.left = Math.max(frame.left, r.left);
        frame.right = Math.min(frame.right, r.right);
      }
      if (/auto|scroll|hidden|clip/.test(s.overflowY)) {
        frame.top = Math.max(frame.top, r.top);
        frame.bottom = Math.min(frame.bottom, r.bottom);
      }
    }
    return { left: Math.max(rect.left, frame.left), top: Math.max(rect.top, frame.top),
      right: Math.min(rect.right, frame.right), bottom: Math.min(rect.bottom, frame.bottom) };
  }

  function start(mode) {
    stop?.();
    const clip = globalThis.FeiNotesClip;
    const rangeMode = mode === "range";
    const scope = rangeMode ? clip.findArticleRoot() : document.body;
    const selection = getSelection();
    const ranges = !rangeMode && selection && !selection.isCollapsed
      ? Array.from({ length: selection.rangeCount }, (_, i) => selection.getRangeAt(i).cloneRange()) : [];
    if (ranges.length) selection.removeAllRanges();
    const host = make("div");
    const shadow = host.attachShadow({ mode: "closed" });
    const stylesheet = new CSSStyleSheet();
    stylesheet.replaceSync(STYLE);
    shadow.adoptedStyleSheets = [stylesheet];
    const layer = make("div");
    const tooltip = make("div", "tooltip");
    tooltip.hidden = true;
    const tooltipName = make("code");
    const tooltipSize = make("span", "size");
    tooltip.append(tooltipName, tooltipSize);
    const bar = make("div", "toolbar");
    bar.setAttribute("role", "toolbar");
    bar.setAttribute("aria-label", message(rangeMode ? "rangeLabel" : "actionArea"));
    const breadcrumbs = make("div", "breadcrumbs");
    const hint = make("span", "hint", message(rangeMode ? "rangeHint" : "areaHint"));
    hint.setAttribute("role", "status");
    const save = make("button", "save", message("saveAction"));
    const cancel = make("button", "", message("cancelAction"));
    save.disabled = true;
    cancel.title = "Esc";
    save.title = "Enter";
    bar.append(breadcrumbs, hint, save, cancel);
    shadow.append(layer, tooltip, bar);
    document.documentElement.appendChild(host);

    const events = new AbortController();
    const listen = (name, fn) => window.addEventListener(name, fn, { capture: true, signal: events.signal });
    let hovered;
    let picked;
    let locked = false;
    let saving = false;
    let startPoint;
    let endPoint;
    let down;
    let dragging = false;
    let lastPointer;
    let raf = 0;
    let painted;
    stop = () => {
      events.abort();
      cancelAnimationFrame(raf);
      host.remove();
      if (ranges.length && selection.isCollapsed) {
        for (const range of ranges) {
          if (range.startContainer.isConnected && range.endContainer.isConnected) selection.addRange(range);
        }
      }
      stop = undefined;
    };
    cancel.addEventListener("click", () => stop?.());

    function hit(event) {
      const target = document.elementFromPoint(event.clientX, event.clientY);
      if (!(target instanceof Element) || target.closest(EXCLUDED) || target === host) return null;
      if (target.matches("iframe") && !globalThis.FeiNotesClipMedia.describe(target)) return null;
      return target;
    }

    function point(event) {
      const el = hit(event);
      return clip.rangePoint(el, scope.contains(el) ? scope : document.body);
    }

    function repaint() {
      if (!raf) raf = requestAnimationFrame(paint);
    }

    function renderBreadcrumbs() {
      if (painted === picked) return;
      painted = picked;
      breadcrumbs.replaceChildren();
      const path = [];
      for (let el = picked; el; el = el.parentElement) path.unshift(el);
      for (const el of path.slice(-7)) {
        const crumb = make("button", "", label(el));
        crumb.title = label(el);
        if (el === picked) crumb.setAttribute("aria-current", "true");
        crumb.addEventListener("click", () => { picked = el; locked = true; render(); });
        breadcrumbs.appendChild(crumb);
      }
      breadcrumbs.scrollLeft = breadcrumbs.scrollWidth;
    }

    function render() {
      if (!rangeMode) renderBreadcrumbs();
      save.disabled = rangeMode ? !(startPoint && endPoint) : !picked;
      repaint();
    }

    function paint() {
      raf = 0;
      layer.replaceChildren();
      tooltip.hidden = true;
      if (rangeMode) {
        if (!startPoint) return;
        const el = startPoint.scroller;
        if (!el?.isConnected) return;
        const doc = el === document.scrollingElement;
        const viewport = doc ? { left: 0, top: 0, right: innerWidth, bottom: innerHeight } : el.getBoundingClientRect();
        const a = startPoint;
        const b = endPoint?.scroller === el ? endPoint : a;
        const top = viewport.top + (doc ? 0 : el.clientTop) - el.scrollTop;
        const anchorRect = a.block?.isConnected ? a.block.getBoundingClientRect() : viewport;
        const endRect = b.block?.isConnected ? b.block.getBoundingClientRect() : anchorRect;
        box(layer, "selected", {
          left: Math.max(0, viewport.left, Math.min(anchorRect.left, endRect.left)),
          right: Math.min(innerWidth, viewport.right, Math.max(anchorRect.right, endRect.right)),
          top: Math.max(0, viewport.top, top + Math.min(a.top, b.top)),
          bottom: Math.min(innerHeight, viewport.bottom, top + Math.max(a.bottom, b.bottom)),
        });
        return;
      }
      if (!picked?.isConnected) return;
      const style = getComputedStyle(picked);
      const rect = picked.getBoundingClientRect();
      const draw = (cls, bounds) => box(layer, cls, frameRect(bounds, picked));
      if (locked) {
        for (const bounds of picked.getClientRects()) draw("selected", bounds);
      } else if (picked.getClientRects().length > 1) {
        for (const bounds of picked.getClientRects()) draw("content", bounds);
      } else {
        const edges = (part, suffix = "") => ["Top", "Right", "Bottom", "Left"]
          .map((side) => parseFloat(style[part + side + suffix]) || 0);
        draw("margin", insetRect(rect, edges("margin"), -1));
        draw("border", rect);
        const padding = insetRect(rect, edges("border", "Width"));
        draw("padding", padding);
        draw("content", insetRect(padding, edges("padding")));
      }
      const visible = frameRect(rect, picked);
      if (visible.bottom <= visible.top || visible.right <= visible.left) return;
      tooltip.hidden = false;
      tooltipName.textContent = label(picked);
      tooltipSize.textContent = `${Math.round(rect.width)} × ${Math.round(rect.height)}`;
      const tip = tooltip.getBoundingClientRect();
      tooltip.style.left = `${Math.max(8, Math.min(visible.left, innerWidth - tip.width - 8))}px`;
      tooltip.style.top = `${visible.top >= tip.height + 12 ? visible.top - tip.height - 5 :
        Math.min(innerHeight - tip.height - 8, visible.bottom + 5)}px`;
    }

    function intercept(event) {
      event.preventDefault();
      event.stopImmediatePropagation();
    }

    async function persist() {
      if (saving || (rangeMode ? !(startPoint && endPoint) : !picked?.isConnected)) return;
      saving = true;
      events.abort();
      host.hidden = true;
      let result;
      try {
        const page = rangeMode ? await clip.captureRange(startPoint, endPoint) : await clip.captureElement(picked);
        result = await chrome.runtime.sendMessage({ type: "fei-notes-area-save", page });
      } catch (err) {
        if (err.name === "AbortError") { stop?.(); return; }
        const key = err.name === "ClipRangeScroller" ? "rangeScroller" : err.name === "ClipBusy" ? "clipBusy" : "clipFailed";
        result = { error: message(key) };
      }
      layer.replaceChildren();
      tooltip.hidden = true;
      const saved = result?.result === "selection" && !result.incomplete && !result.imagesIncomplete
        ? message(rangeMode ? "savedRange" : "savedArea") : result?.toast;
      const status = make("span", "result", result?.error || saved || message("clipFailed"));
      status.setAttribute("role", "status");
      bar.replaceChildren(status);
      host.hidden = false;
      setTimeout(() => { if (host.isConnected) stop?.(); }, 2600);
    }
    save.addEventListener("click", () => { void persist(); });

    const inOverlay = (event) => event.composedPath().includes(host);
    listen("pointerdown", (event) => {
      if (inOverlay(event) || event.button !== 0) return;
      intercept(event);
      if (!rangeMode) return;
      const endpoint = point(event);
      if (!endpoint) return;
      down = { x: event.clientX, y: event.clientY };
      dragging = false;
      if (!startPoint || endPoint) {
        startPoint = endpoint;
        endPoint = undefined;
        hint.textContent = message("rangeEndHint");
      } else {
        endPoint = endpoint;
      }
      render();
    });
    listen("pointermove", (event) => {
      if (inOverlay(event)) return;
      const el = hit(event);
      lastPointer = event;
      if (!rangeMode) {
        if (!locked && picked !== el) { picked = hovered = el; render(); }
      } else if (down && startPoint && Math.hypot(down.x - event.clientX, down.y - event.clientY) > 5) {
        dragging = true;
        endPoint = point(event);
        render();
      }
    });
    listen("pointerup", (event) => {
      if (inOverlay(event) || event.button !== 0) return;
      if (!rangeMode) return;
      intercept(event);
      if (dragging) endPoint = point(event) || endPoint;
      down = undefined;
      dragging = false;
      if (endPoint) hint.textContent = message("saveHint");
      render();
    });
    listen("click", (event) => {
      if (inOverlay(event)) return;
      intercept(event);
      if (rangeMode) return;
      const target = hit(event);
      if (target) picked = hovered = target;
      locked = !!picked;
      if (picked) hint.textContent = message("areaReady");
      render();
    });
    listen("scroll", () => {
      if (rangeMode && down && dragging && lastPointer) {
        endPoint = point(lastPointer) || endPoint;
      }
      repaint();
    });
    listen("resize", repaint);
    listen("keydown", (event) => {
      if (event.key === "Escape") { intercept(event); stop?.(); return; }
      if (event.key === "Enter" && !inOverlay(event)) { intercept(event); void persist(); return; }
      if (rangeMode || !picked) return;
      if (event.key === "ArrowUp" && picked.parentElement) {
        intercept(event);
        picked = picked.parentElement;
        locked = true;
        render();
      } else if (event.key === "ArrowDown") {
        intercept(event);
        let child = hovered;
        while (child?.parentElement && child.parentElement !== picked) child = child.parentElement;
        child = child?.parentElement === picked ? child : picked.firstElementChild;
        if (child) picked = child;
        locked = true;
        render();
      }
    });
    return true;
  }

  globalThis.FeiNotesClipPicker = { start, abort: () => stop?.() };
})();
