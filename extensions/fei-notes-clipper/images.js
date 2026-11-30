// Save images from the active page before its browser session is gone.
(() => {
  const version = chrome.runtime?.getManifest?.().version || "";
  if (globalThis.FeiNotesClipImages?.version === version) return;
  const MAX_EDGE = 1600;
  const MAX_IMAGE = 740 * 1024;
  const CLIP_BUDGET = 30 * 1024 * 1024;
  const SVG_PAINT = "color,fill,fill-opacity,fill-rule,stroke,stroke-width,stroke-opacity,stroke-dasharray,stroke-dashoffset,stroke-linecap,stroke-linejoin,stroke-miterlimit,opacity,visibility,display,font-family,font-size,font-weight,font-style,letter-spacing,text-anchor,dominant-baseline,stop-color,stop-opacity,paint-order,shape-rendering,vector-effect".split(",");
  const equalRect = (a, b) => ["left", "top", "width", "height"].every(key => Math.abs(a[key] - b[key]) < 1);

  function pixelCopy(image, width, height, checkPaint = false) {
    if (!width || !height) return "";
    const scale = Math.min(1, MAX_EDGE / Math.max(width, height));
    const canvas = document.createElement("canvas");
    canvas.width = Math.max(1, Math.round(width * scale));
    canvas.height = Math.max(1, Math.round(height * scale));
    try {
      const ctx = canvas.getContext("2d");
      ctx.drawImage(image, 0, 0, canvas.width, canvas.height);
      if (checkPaint) {
        const bytes = ctx.getImageData(0, 0, canvas.width, canvas.height).data;
        let alpha = 3;
        while (alpha < bytes.length && !bytes[alpha]) alpha += 4;
        if (alpha >= bytes.length) return "";
      }
      return canvas.toDataURL("image/webp", 0.89);
    } catch (_) {
      // A decoded cross-origin image can still taint the canvas.
      return "";
    }
  }

  const fromImage = image => image.complete ? pixelCopy(image, image.naturalWidth, image.naturalHeight) : "";

  async function fromVector(svg, width, height) {
    // Complex SVGs are captured by the tab crop, which preserves their CSS and embedded media.
    if (svg.querySelector("image,foreignObject,animate,animateMotion,animateTransform,set")) return "";
    const originals = [svg, ...svg.querySelectorAll("*")];
    if (originals.length > 3500) return "";
    const copy = svg.cloneNode(true);
    const copies = [copy, ...copy.querySelectorAll("*")];
    for (const [i, element] of copies.entries()) {
      if (element.matches("script,style,a")) return "";
      for (const attr of [...element.attributes]) {
        if (attr.localName.startsWith("on") || attr.localName === "style") element.removeAttributeNode(attr);
        else if (attr.localName === "href" && !attr.value.startsWith("#")) return "";
      }
      const computed = getComputedStyle(originals[i]);
      for (const property of SVG_PAINT) {
        const value = computed.getPropertyValue(property);
        if (value && (!value.includes("url(") || /^url\(["']?#[\w:.-]+["']?\)$/.test(value))) element.style.setProperty(property, value);
      }
    }
    copy.style.removeProperty("opacity");
    const scale = Math.min(1, MAX_EDGE / Math.max(width, height));
    copy.setAttribute("width", String(Math.round(width * scale)));
    copy.setAttribute("height", String(Math.round(height * scale)));
    if (!copy.hasAttribute("viewBox")) copy.setAttribute("viewBox", `0 0 ${width} ${height}`);
    const markup = new XMLSerializer().serializeToString(copy);
    if (markup.length > 2 * 1024 * 1024) return "";
    const url = URL.createObjectURL(new Blob([markup], { type: "image/svg+xml" }));
    try {
      return await decodeUrl(url, svg, true);
    } finally {
      URL.revokeObjectURL(url);
    }
  }

  async function decodeUrl(source, original, checkPaint = false) {
    const image = new Image();
    // Read through ordinary browser CORS. This never requests cross-origin cookies.
    image.crossOrigin = "anonymous";
    if (original.referrerPolicy) image.referrerPolicy = original.referrerPolicy;
    image.src = source;
    let timer;
    try {
      await Promise.race([image.decode(), new Promise((_, reject) => { timer = setTimeout(reject, 700); })]);
      return checkPaint ? pixelCopy(image, image.naturalWidth, image.naturalHeight, true) : fromImage(image);
    } catch (_) {
      return "";
    } finally {
      clearTimeout(timer);
      image.removeAttribute("src");
    }
  }

  function inView(element, rect, hitRoot) {
    if (!element.isConnected || rect.width < 8 || rect.height < 8 || rect.left < 0 ||
        rect.top < 0 || rect.right > document.documentElement.clientWidth || rect.bottom > innerHeight) return false;
    // Skip clipped or covered content. Never collect the pixels of an overlay.
    const style = getComputedStyle(element);
    if (Number(style.opacity) !== 1) return false;
    // Rounded image corners are outside the element's hit region.
    return [[.2, .2], [.2, .8], [.8, .2], [.8, .8], [.5, .5],
      [.02, .5], [.98, .5], [.5, .02], [.5, .98]].every(([x, y]) =>
      hitRoot.contains(document.elementFromPoint(rect.left + x * rect.width, rect.top + y * rect.height)));
  }

  function start() {
    const saved = new Map();
    const attempted = new Set();
    const decoded = new Set();
    const graphics = new WeakMap();
    let nextGraphic = 0;
    let candidates = new Map();
    let used = 0;
    let nextScreenshot = 0;

    const add = (element, source, stillThere = () => element.currentSrc === source, hitRoot = element, gallery = false) => {
      if (!source || !/^(https?:|blob:|data:image\/)/i.test(source) || saved.has(source)) return;
      if (/^data:image\/(?:png|jpeg|webp|gif|bmp);base64,/i.test(source)) return;
      if (!candidates.has(source) || element.localName === "img") candidates.set(source, { element, stillThere, hitRoot, gallery });
    };
    return {
      add,
      addGalleryImage(element, source) { add(element, source, undefined, element, true); },
      addGraphic(element) {
        if (!graphics.has(element)) graphics.set(element, `data:image/x-fei-rendered,${nextGraphic++}`);
        const source = graphics.get(element);
        add(element, source, () => element.isConnected, element.parentElement || element);
        return source;
      },

      async flush(signal, view) {
        const pending = [];
        const decode = [];
        const nextViews = [];
        const store = (source, data) => {
          if (!/^data:image\/webp;base64,/.test(data) || data.length > MAX_IMAGE || used + data.length > CLIP_BUDGET) return false;
          saved.set(source, data);
          used += data.length;
          return true;
        };
        for (const [source, { element, stillThere, hitRoot, gallery }] of candidates) {
          if (used >= CLIP_BUDGET || signal?.aborted) break;
          if (element.localName === "img" && element.complete && element.naturalWidth && !attempted.has(source)) {
            attempted.add(source);
            if (store(source, fromImage(element))) continue;
          }
          if (element.localName === "canvas" && store(source, pixelCopy(element, element.width, element.height, true))) continue;
          const rect = element.getBoundingClientRect();
          if (element.localName === "svg" && !attempted.has(source)) {
            attempted.add(source);
            decode.push(fromVector(element, rect.width, rect.height).then(data => {
              if (!signal?.aborted && !saved.has(source)) store(source, data);
            }));
          }
          if (!decoded.has(source) && /^https?:/i.test(source) && decode.length < 24 && (gallery ||
              (chrome.runtime?.id && (element.localName !== "img" || (element.complete && element.naturalWidth)) &&
              rect.bottom > 0 && rect.top < innerHeight && rect.right > 0 && rect.left < innerWidth))) {
            decoded.add(source);
            decode.push(decodeUrl(source, element).then(data => {
              if (!signal?.aborted) store(source, data);
            }));
          }
          if (window !== top || document.visibilityState !== "visible" ||
              !chrome.runtime?.id || typeof chrome.runtime.sendMessage !== "function" ||
              (element.localName === "img" && (!element.complete || !element.naturalWidth))) continue;
          if (inView(element, rect, hitRoot)) pending.push({ source, element, rect, stillThere, hitRoot });
          if (view) {
            // A regular scroll step can move a photo from one clipped edge
            // straight to the other. Center it before leaving this viewport.
            const top = Math.max(0, view.top), bottom = Math.min(innerHeight, view.bottom);
            const span = bottom - top;
            if (rect.bottom > bottom - 24 && rect.top < bottom && rect.height <= span - 48 &&
                rect.left >= Math.max(0, view.left) && rect.right <= Math.min(innerWidth, view.right)) {
              const step = rect.top - top - (span - rect.height) / 2;
              if (step >= 12) nextViews.push({ source, step });
            }
          }
        }
        candidates = new Map();
        await Promise.all(decode);
        const nextStep = () => Math.min(Infinity, ...nextViews.filter(({ source }) => !saved.has(source)).map(({ step }) => step));
        if (!pending.length) return nextStep();
        const remaining = nextScreenshot - Date.now();
        if (remaining > 0) await new Promise(resolve => setTimeout(resolve, remaining));
        if (signal?.aborted || document.visibilityState !== "visible") return;
        const visible = pending.filter(({ source, element, rect, stillThere, hitRoot }) => !saved.has(source) &&
          stillThere() && equalRect(rect, element.getBoundingClientRect()) && inView(element, rect, hitRoot)).slice(0, 48);
        if (!visible.length) return nextStep();
        nextScreenshot = Date.now() + 560;
        const width = innerWidth, height = innerHeight;
        const viewport = visualViewport;
        if (viewport && (viewport.scale !== 1 || viewport.offsetLeft || viewport.offsetTop)) return;
        try {
          const crops = await chrome.runtime.sendMessage({
            type: "fei-notes-image-crops", width, height,
            rects: visible.map(({ rect }) => ({ left: rect.left, top: rect.top, width: rect.width, height: rect.height })),
          });
          if (signal?.aborted || !Array.isArray(crops) || width !== innerWidth || height !== innerHeight ||
              document.visibilityState !== "visible") return;
          for (const [i, { source, element, rect, stillThere, hitRoot }] of visible.entries()) {
            if (typeof crops[i] === "string" && stillThere() && equalRect(rect, element.getBoundingClientRect()) && inView(element, rect, hitRoot)) {
              store(source, crops[i]);
            }
          }
        } catch (_) {
          // The tab can lose its activeTab grant during the clip.
        }
        return nextStep();
      },

      finish(html) {
        if (!html || !/<img\b/i.test(html)) return { html };
        const template = document.createElement("template");
        template.innerHTML = html;
        // Count the serialized payload because repeated URLs can expand many times.
        let bytes = new TextEncoder().encode(JSON.stringify(html)).length;
        let imagesIncomplete = false;
        for (const image of template.content.querySelectorAll("img[src]")) {
          const source = image.getAttribute("src");
          const data = saved.get(source);
          if (data && bytes + data.length <= CLIP_BUDGET) {
            image.setAttribute("src", data);
            bytes += data.length;
          } else if (!/^data:image\/(?:png|jpeg|webp|gif|bmp);base64,/i.test(source)) {
            imagesIncomplete = true;
            if (!/^https?:/i.test(source)) {
              const alt = image.getAttribute("alt");
              if (alt) image.replaceWith(document.createTextNode(alt));
              else image.remove();
            }
          }
        }
        return { html: template.innerHTML, imagesIncomplete };
      },
    };
  }

  globalThis.FeiNotesClipImages = { start, version };
})();
