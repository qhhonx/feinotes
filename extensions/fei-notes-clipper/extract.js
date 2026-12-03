// DOM extraction shared by full-page, text-range and element clipping.
(() => {
  const version = chrome.runtime?.getManifest?.().version || "";
  if (globalThis.FeiNotesClip?.version === version) return;
  const video = globalThis.FeiNotesClipMedia;
  const images = globalThis.FeiNotesClipImages;
  const NOISE = "nav,footer,aside,form,button,input,textarea,select,script,style,noscript,svg,canvas,template,link,dialog,[role='navigation'],[role='banner'],[role='contentinfo'],[role='toolbar'],[role='dialog']";
  const ARTICLE = "article,[role='article'],.post-content,.entry-content,.article-content,.markdown-body";
  const ARTICLE_BODY = "[itemprop~='articleBody'],[data-article-body],.article-body,.entry-body,.post-body," +
    "#article-content,#article_content,#news-content,#news_content,.article_content,.topic-content,.topic_content";
  const DOCUMENT = "[role='document'],[contenteditable='true'],[data-slate-editor='true']";
  const MAIN = "main,[role='main'],#content,#main";
  const HEADING = "h1,[role='heading'][aria-level='1'],[data-block-type='heading1']";
  const REPLY = "[itemprop~='comment'],[itemtype$='/Comment'],[rel~='author'],time,small,img";
  const IMAGE_ROLE = "[role='img']";
  const GRAPHIC_GROUP = "[role='application'][aria-label]:has(> canvas)";
  const PHOTO_GALLERY = ".swiper > .swiper-wrapper,[aria-roledescription='carousel']";
  const DIALOG = "dialog,[role='dialog']";
  const IMAGE_SURFACE = IMAGE_ROLE + ",a[href][aria-label],div[aria-label]:has(> [style*='background-image'])";
  const ATOMIC = "p,h1,h2,h3,h4,h5,h6,pre,blockquote,figure,table,ol,ul,dl,li,hr,img,[role='heading']," + IMAGE_ROLE + "," + video.selector;
  const MEDIA = "img[src]," + IMAGE_ROLE + "," + video.selector;
  const BLOCK = "block,flow-root,list-item,flex,grid,table".split(",");
  const EDITOR_LIST_ITEM = "[data-block-type='bullet'],[data-block-type='ordered']";
  const EDITOR_TEXT = "[data-block-type='text']";
  const EDITOR_HEADER = ".page-block-header";
  const BYLINE_FIELD = "[rel~='author'],[itemprop~='author'],[itemprop~='datePublished'],time[datetime]";
  const LIST_HINT = "data-feinotes-list";
  const NEST_HINT = "data-feinotes-nested";
  const TITLE_CONTROL = /[\u200b\u200e\u200f\u202a-\u202e\u2060-\u206f\ufeff]/g;
  const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  const norm = (text) => (text || "").replace(/\s+/g, " ").trim();
  const documentScroller = () => document.scrollingElement || document.documentElement;
  const ignored = (el) => (el.matches(NOISE) && !paintedGraphic(el)) || el.matches("[hidden]") || (el.matches("iframe") && !video.describe(el));
  const usable = (el) => !!(norm(el.textContent) || el.matches(MEDIA) || el.querySelector(MEDIA) || paintedGraphic(el));

  function matchesPageTitle(label, title) {
    return label && (label === title || (title.startsWith(label) && /^\s+[|—–·-]\s+/u.test(title.slice(label.length))));
  }

  function pageMeta(root, heading) {
    let title = titleText(document.querySelector("meta[property='og:title']")?.content || document.title);
    heading ??= root && [...root.querySelectorAll(HEADING)].find((el) => rendered(el) && titleText(el.innerText));
    const label = titleText(heading?.innerText || "");
    if (label && (!title || matchesPageTitle(label, title) || matchesPageTitle(label, titleText(document.title)))) title = label;
    else if (title) title = compactTitle(title);
    else title = titleText(document.querySelector("h1")?.innerText || "");
    return { title, url: location.href };
  }

  function titleText(text) {
    return norm(text.replace(TITLE_CONTROL, "")).replace(/^[\s\u200c\u200d]+|[\s\u200c\u200d]+$/g, "");
  }

  function compactTitle(title) {
    // Browser titles of posts sometimes contain the entire post and its URLs.
    const units = new Intl.Segmenter().segment(title);
    const end = [...units][109];
    if (!end) return title;
    const lead = [...new Intl.Segmenter(undefined, { granularity: "sentence" }).segment(title)][0]?.segment.trim();
    if (lead && lead.length >= 20 && lead.length <= end.index && !/https?:\/\//i.test(lead)) return `${lead}…`;
    const prefix = title.slice(0, end.index).replace(/https?:\/\/\S*$/i, "").trimEnd();
    return `${prefix}…`;
  }

  function hidden(el, style = getComputedStyle(el), selectedDialog = null) {
    return (el === selectedDialog ? el.matches("[hidden],dialog:not([open])") : ignored(el)) ||
      style.display === "none" || style.visibility !== "visible" ||
      Number(style.opacity) === 0 || style.contentVisibility === "hidden";
  }

  function rendered(el, selectedDialog = null) {
    for (let node = el; node; node = node.parentElement) {
      if (hidden(node, undefined, selectedDialog)) return false;
      if (node.matches("details:not([open])") && node !== el &&
          !node.querySelector(":scope > summary")?.contains(el)) return false;
    }
    return true;
  }

  function clean(node) {
    node.querySelectorAll(NOISE + ",[hidden],iframe,video,wistia-player,mux-player").forEach((el) => el.remove());
    for (const el of node.querySelectorAll("a[href],img[src]")) {
      const attr = el.localName === "a" ? "href" : "src";
      const value = el.getAttribute(attr).trim();
      try {
        if (!value) throw new Error("Empty URL");
        const url = new URL(value, document.baseURI);
        if (["https:", "http:"].includes(url.protocol) ||
            (attr === "href" && url.protocol === "mailto:") ||
            (attr === "src" && (value.startsWith("data:image/") || url.protocol === "blob:"))) el.setAttribute(attr, url.href);
        else el.removeAttribute(attr);
      } catch (_) {
        el.removeAttribute(attr);
      }
    }
    return usable(node) ? node.innerHTML : "";
  }

  // Some rich-text editors render headings and quotes as divs. Their DOM
  // attributes are semantic hints, never prerequisites for locating content.
  function semanticTag(el) {
    if (!el.matches("div,span")) return "";
    if (el.matches("[role='heading']")) {
      const level = Number(el.getAttribute("aria-level"));
      return level >= 1 && level <= 6 && Number.isInteger(level) ? `h${level}` : "h2";
    }
    const type = el.getAttribute("data-block-type");
    const heading = /^heading([1-6])$/.exec(type || "");
    return heading ? `h${heading[1]}` : type === "quote" ? "blockquote" : "";
  }

  function listType(el, style = getComputedStyle(el)) {
    if (!(el.matches("li,[role='listitem']," + EDITOR_LIST_ITEM) || style.display.includes("list-item"))) return "";
    const host = el.parentElement?.closest("ol,ul,menu");
    if (el.matches("li") && host) return host.matches("ol") ? "ol" : "ul";
    if (el.matches(EDITOR_LIST_ITEM)) return el.getAttribute("data-block-type") === "ordered" ? "ol" : "ul";
    if (host) return host.matches("ol") ? "ol" : "ul";
    return /^(?:decimal|lower-|upper-|armenian|georgian|hebrew|cjk-)/.test(style.listStyleType) ? "ol" : "ul";
  }

  function markerFor(el) {
    // Some document editors render the marker as a sibling of the item body.
    const marker = el.querySelector(".list-content")?.previousElementSibling;
    return marker && marker.closest(EDITOR_LIST_ITEM) === el ? marker : null;
  }

  function isListMarker(el) {
    if (el.nextElementSibling?.matches(".list-content") && el.closest(EDITOR_LIST_ITEM)) return true;
    return el.matches("[aria-hidden='true']") && el.parentElement?.matches("[role='listitem'],li") &&
      /^(?:[•◦○●▪▫‣·–—-]|\d+[.)、])$/.test(norm(el.textContent));
  }

  function isEditorSentinel(el) {
    return el.matches("[data-enter='true']") && /^[\s\u200b\ufeff]*$/.test(el.textContent);
  }

  function normalizeLists(parent) {
    let stack = [];
    for (const child of [...parent.childNodes]) {
      if (child.nodeType === Node.TEXT_NODE && !norm(child.data)) continue;
      if (child.nodeType !== Node.ELEMENT_NODE) { stack = []; continue; }
      normalizeLists(child);
      const type = child.getAttribute(LIST_HINT);
      if (!type) { stack = []; continue; }
      child.removeAttribute(LIST_HINT);
      if (parent.matches?.("ul,ol,menu")) continue;
      // ARIA lists can render nested items as siblings with explicit levels.
      const level = Number(child.getAttribute("aria-level")) || stack[0]?.level || 1;
      while (stack.length && stack.at(-1).level > level) stack.pop();
      if (stack.at(-1)?.level === level && stack.at(-1).type !== type) stack.pop();
      if (stack.at(-1)?.level !== level) {
        const list = document.createElement(type);
        const owner = stack.at(-1)?.last;
        if (owner) owner.appendChild(list);
        else child.before(list);
        stack.push({ type, level, list, last: null });
      }
      const group = stack.at(-1);
      group.list.appendChild(child);
      group.last = child;
    }
  }

  function nestedText(el) {
    if (!el.matches(EDITOR_TEXT)) return false;
    const content = el.firstElementChild;
    const line = content?.firstElementChild;
    return !!(line?.querySelector("[data-slate-editor]") &&
      line.nextElementSibling?.querySelector("[data-block-type],ul,ol"));
  }

  let colorCanvas;
  function srgb(color) {
    if (color.startsWith("rgb")) return color;
    // The block importer accepts sRGB. CSS Color 4 colors use other syntaxes.
    colorCanvas ||= document.createElement("canvas").getContext("2d", { willReadFrequently: true });
    if (!colorCanvas) return color;
    colorCanvas.clearRect(0, 0, 1, 1);
    colorCanvas.fillStyle = color;
    colorCanvas.fillRect(0, 0, 1, 1);
    const [r, g, b, a] = colorCanvas.getImageData(0, 0, 1, 1).data;
    return `rgba(${r}, ${g}, ${b}, ${a / 255})`;
  }

  function imageSource(el) {
    const src = el.currentSrc || el.getAttribute("src");
    try {
      const url = src && new URL(src, el.baseURI);
      return url && !url.username && !url.password ? url.href : "";
    } catch (_) { return ""; }
  }

  function imageWidth(el, clone) {
    const { width } = el.getBoundingClientRect();
    if (width >= 8 && width <= 1200) clone.setAttribute("data-feinotes-width", Math.round(width));
  }

  function gallerySlides(gallery) {
    const swiper = gallery.matches(".swiper-wrapper");
    const slides = swiper ? [...gallery.children].filter(el => el.matches(".swiper-slide")) :
      [...gallery.querySelectorAll("[aria-roledescription='slide']")];
    const photos = new Map();
    for (const [index, slide] of slides.entries()) {
      if (slide.closest(PHOTO_GALLERY) !== gallery) continue;
      const photo = [...slide.querySelectorAll("img[src],img[srcset]")].find(img => {
        const { width, height } = img.getBoundingClientRect();
        return width >= 160 && height >= 120 && /^(https?:|blob:|data:image\/)/i.test(imageSource(img));
      });
      if (!photo) continue;
      const ordinal = slide.getAttribute("data-swiper-slide-index");
      const position = swiper && /^\d+$/.test(ordinal || "") ? Number(ordinal) : index;
      const score = Number(photo.naturalWidth > 0) * 2 + Number(!slide.classList.contains("swiper-slide-duplicate"));
      if (!photos.has(position) || score > photos.get(position).score) photos.set(position, { photo, score });
    }
    return [...photos].sort(([a], [b]) => a - b).map(([, { photo }]) => photo);
  }

  function cloneGallery(gallery, captureImages) {
    if (!gallery || !captureImages) return null;
    const slides = gallerySlides(gallery);
    if (!slides.length) return null;
    const result = document.createElement("div");
    const seen = new Set();
    for (const photo of slides) {
      const source = imageSource(photo);
      if (seen.has(source)) continue;
      seen.add(source);
      const img = document.createElement("img");
      img.src = source;
      if (photo.alt) img.alt = photo.alt;
      imageWidth(photo, img);
      captureImages.addGalleryImage(photo, source);
      result.append(img);
    }
    return result;
  }

  function captionForPage(titles) {
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
      const text = titleText(node.data).slice(0, 24);
      if (text.length < 12 || !titles.some(title => title.startsWith(text))) continue;
      const el = node.parentElement;
      if (el && !el.closest("a,header,[role='navigation']") && rendered(el)) return el;
    }
    return null;
  }

  function mediaPost() {
    const titles = [pageMeta().title, titleText(document.title)];
    const heading = [...document.querySelectorAll(HEADING)].find(el =>
      rendered(el) && titles.some(title => matchesPageTitle(titleText(el.innerText || ""), title)));
    const mediaSelector = PHOTO_GALLERY + "," + video.selector;
    if (!document.querySelector(mediaSelector)) return null;
    // A photo post's browser title may be derived from its caption, with no heading in the page.
    const anchor = heading || captionForPage(titles);
    for (let branch = anchor?.parentElement, i = 0; branch?.parentElement && i < 6; branch = branch.parentElement, i++) {
      const column = branch.getBoundingClientRect();
      if (column.width < 160 || column.height < 24) continue;
      for (const peer of branch.parentElement.children) {
        if (peer === branch || !rendered(peer)) continue;
        const candidates = peer.matches(mediaSelector) ? [peer] : peer.querySelectorAll(mediaSelector);
        for (const media of candidates) {
          if (!rendered(media)) continue;
          const surface = media.matches(".swiper-wrapper") ? media.parentElement : media;
          const box = surface.getBoundingClientRect();
          const gap = Math.max(column.left - box.right, box.left - column.right);
          const overlap = Math.min(column.bottom, box.bottom) - Math.max(column.top, box.top);
          if (box.width < 160 || box.height < 120 || overlap < Math.min(column.height, box.height) * 0.5 ||
              gap < -8 || gap > Math.max(80, box.width * 0.5)) continue;
          if (media.matches(PHOTO_GALLERY)) {
            if (gallerySlides(media).length) return { root: branch, heading, gallery: media };
          } else {
            const player = video.describe(media);
            if (player) return { root: branch, heading, player };
          }
        }
      }
    }
    return null;
  }

  function cloneElement(el, style, list = listType(el, style), looseListItem = false, captureImages) {
    const tag = list ? "li" : semanticTag(el);
    const clone = tag && tag !== el.localName ? document.createElement(tag) : el.cloneNode(false);
    if (tag && tag !== el.localName) {
      for (const name of ["style", "aria-level"]) {
        if (el.hasAttribute(name)) clone.setAttribute(name, el.getAttribute(name));
      }
    }
    for (const name of clone.getAttributeNames()) {
      if (name.startsWith("on") || ["id", "contenteditable", LIST_HINT, NEST_HINT, "data-feinotes-width", "data-feinotes-caption"].includes(name)) clone.removeAttribute(name);
    }
    if (list && (looseListItem || !el.matches("li"))) clone.setAttribute(LIST_HINT, list);
    if (list && /^['"][-–—−]/.test(style.listStyleType)) clone.style.listStyleType = style.listStyleType;
    if (list === "ol" && !clone.hasAttribute("value")) {
      const explicit = el.getAttribute("aria-posinset");
      const marker = el.matches(EDITOR_LIST_ITEM) ? norm(markerFor(el)?.textContent).match(/^(\d+)[.)、]?$/)?.[1] : "";
      const ordinal = explicit || marker;
      if (ordinal && /^\d+$/.test(ordinal)) clone.setAttribute("value", ordinal);
      if (looseListItem && el.matches("li") && !clone.hasAttribute("value")) {
        const parent = el.parentElement;
        if (parent?.matches("ol[start]") && el === parent.querySelector(":scope > li")) {
          clone.setAttribute("value", parent.getAttribute("start"));
        }
      }
    }
    if (nestedText(el)) clone.setAttribute(NEST_HINT, "text");
    if (el.matches("img")) {
      const source = imageSource(el);
      if (source) clone.setAttribute("src", source);
      else clone.removeAttribute("src");
      clone.removeAttribute("srcset");
      imageWidth(el, clone);
      captureImages?.add(el, source);
    }
    if (clone.style && !el.matches("html,body,img")) {
      const parent = el.parentElement && getComputedStyle(el.parentElement);
      if (el.style?.color || (parent && style.color !== parent.color)) clone.style.color = srgb(style.color);
      if (el.matches("p,h1,h2,h3,h4,h5,h6,li,td,th,figcaption") || style.display === "block") {
        if (["center", "right", "end", "-webkit-center", "-webkit-right"].includes(style.textAlign)) {
          clone.style.textAlign = style.textAlign;
        }
      }
      if (parent && style.display.startsWith("inline")) {
        const weight = Number(style.fontWeight) >= 600;
        if (weight !== (Number(parent.fontWeight) >= 600)) clone.style.fontWeight = weight ? "bold" : "normal";
        const italic = /^(italic|oblique)/.test(style.fontStyle);
        if (italic !== /^(italic|oblique)/.test(parent.fontStyle)) clone.style.fontStyle = italic ? "italic" : "normal";
        if (/(underline|line-through)/.test(style.textDecorationLine)) {
          clone.style.textDecorationLine = style.textDecorationLine;
        }
      }
      const background = style.backgroundColor;
      if ((style.display.startsWith("inline") || el.matches("mark")) &&
          background !== "transparent" && background !== "rgba(0, 0, 0, 0)") {
        clone.style.backgroundColor = srgb(background);
      }
    }
    return clone;
  }

  function byline(fields) {
    const parts = fields.filter(rendered).map((el) => norm(el.innerText)).filter(Boolean);
    if (!parts.length) return null;
    const line = document.createElement("p");
    line.textContent = [...new Set(parts)].join(" · ");
    return line;
  }

  function bylineIn(header) {
    if (!header.matches("header") || !header.querySelector("h1,h2,[role='heading']")) return null;
    const parts = [...header.querySelectorAll(BYLINE_FIELD)].filter((el) =>
      el.closest("header") === header && !el.parentElement.closest(BYLINE_FIELD) && rendered(el));
    const sources = [...new Set(parts.map((el) => {
      let branch = el;
      while (branch.parentElement !== header) branch = branch.parentElement;
      return branch;
    }))].filter((branch) => {
      const texts = parts.filter((el) => branch.contains(el)).map((el) => norm(el.innerText));
      let remaining = norm(branch.innerText);
      for (const text of texts) remaining = remaining.replace(text, "");
      return !remaining.replace(/[\s·|,，／/—-]/g, "");
    });
    const line = byline(parts.filter((el) => sources.some((source) => source.contains(el))));
    return line && { line, sources };
  }

  function renderedImage(el) {
    // Some feeds paint accessible photos with CSS and hide their fallback img.
    if (!el.matches(IMAGE_SURFACE) || el.matches("img") || norm(el.textContent) ||
        [...el.querySelectorAll("img[src]")].some(img => rendered(img))) return null;
    const surfaces = [el, ...el.querySelectorAll("[style*='background-image']")];
    for (const surface of surfaces) {
      if (surface.closest(IMAGE_SURFACE) !== el || !rendered(surface)) continue;
      const { width, height } = surface.getBoundingClientRect();
      if (width < 36 || height < 36) continue;
      const match = /^url\((?:"([^"]+)"|'([^']+)'|([^"'()]+))\)$/.exec(getComputedStyle(surface).backgroundImage);
      const src = match?.slice(1).find(Boolean);
      if (!src) continue;
      try {
        const url = new URL(src, el.baseURI);
        if ((/^https?:$/.test(url.protocol) && !url.username && !url.password) ||
            url.protocol === "blob:" || url.href.startsWith("data:image/")) return { source: url.href, surface };
      } catch (_) {}
    }
    return null;
  }

  function accessibleImage(el, captureImages) {
    const rendered = renderedImage(el);
    if (!rendered) return null;
    const { source, surface } = rendered;
    const image = document.createElement("img");
    image.src = source;
    image.alt = el.getAttribute("aria-label") || el.querySelector("img[alt]")?.getAttribute("alt") || "";
    imageWidth(surface, image);
    captureImages?.add(surface, source, () => renderedImage(el)?.source === source, el.closest("a[href]") || el);
    return image;
  }

  function paintedGraphic(el) {
    if (!el.matches("svg,canvas," + GRAPHIC_GROUP) || el.closest("button,a,nav,[role='toolbar']")) return false;
    if (el.localName === "svg" && !el.matches("[role='img'],[aria-label],:has(> title),:has(> desc),:has(text)") &&
        !el.closest("figure")) return false;
    const { width, height } = el.getBoundingClientRect();
    return width >= 150 && height >= 90;
  }

  function graphicImage(el, captureImages) {
    if (!captureImages || !paintedGraphic(el)) return null;
    const image = document.createElement("img");
    image.src = captureImages.addGraphic(el);
    const label = norm(el.getAttribute("aria-label") || el.querySelector(":scope > title")?.textContent);
    if (label) {
      image.alt = label;
      if (label.length <= 160) image.setAttribute("data-feinotes-caption", label);
    }
    imageWidth(el, image);
    return image;
  }

  function figureCaption(figure) {
    if (!figure.matches("figure") || figure.querySelectorAll("img").length !== 1) return;
    const caption = figure.querySelector(":scope > figcaption");
    if (!caption || caption.querySelector("a[href]")) return;
    const text = norm(caption.textContent);
    if (!text || text.length > 500) return;
    figure.querySelector("img").setAttribute("data-feinotes-caption", text);
    caption.remove();
  }

  function graphicLegendLabel(el) {
    if (!el.matches("li button") || !el.closest("[role='group'][aria-label]")) return null;
    const figure = el.closest("figure");
    if (!figure || !figure.querySelector("[role='graphics-document']")) return null;
    const label = norm(el.innerText);
    return label ? document.createTextNode(label) : null;
  }

  function redundantPortrait(el) {
    if (!el.matches("img," + IMAGE_SURFACE) || el.closest("figure,table")) return false;
    const link = el.closest("a[href]");
    if (!link?.href || norm(link.textContent)) return false;
    const { width, height } = el.getBoundingClientRect();
    if (width < 24 || width > 56 || Math.abs(width - height) > 4) return false;
    for (let group = link.parentElement, level = 0; group && level < 4; group = group.parentElement, level++) {
      if ([...group.querySelectorAll("a[href]")].some(a => a.href === link.href && norm(a.textContent))) return true;
      if (group.matches("article,[role='article'],main,[role='main']")) break;
    }
    return false;
  }

  function cloneVisible(el, replacements, scopeRect, looseListItem = false, badges, captureImages) {
    const style = getComputedStyle(el);
    if (el.matches("button") && style.display !== "none" && style.visibility === "visible" && Number(style.opacity) > 0) {
      const label = graphicLegendLabel(el);
      if (label) return label;
    }
    if (badges?.has(el) || hidden(el, style) || isListMarker(el) || isEditorSentinel(el) ||
        (badges && redundantPortrait(el))) return null;
    if (style.position === "absolute" || style.position === "fixed") {
      const rect = el.getBoundingClientRect();
      // Off-canvas measuring and pre-render trees are not page content.
      if (rect.width && (rect.right <= scopeRect.left || rect.left >= scopeRect.right)) return null;
    }
    if (el.matches(video.selector)) {
      const reference = video.describe(el);
      if (reference) return video.card(reference);
      if (el.matches("iframe,video,wistia-player,mux-player")) return null;
    }
    if (badges && el.matches(PHOTO_GALLERY)) {
      const gallery = cloneGallery(el, captureImages);
      if (gallery) return gallery;
    }
    const image = graphicImage(el, captureImages) || accessibleImage(el, captureImages);
    if (image) return image;
    // This metadata strip has no semantic HTML or ARIA for its three groups.
    if (el.matches(".doc-info-wrapper") && el.closest(EDITOR_HEADER)) {
      return byline([...el.querySelectorAll(
        ":scope > .doc-info-group-person .docs-info-avatar-name-text, :scope > .doc-info-group-time .doc-info-time-item")]);
    }
    const clone = cloneElement(el, style, listType(el, style), looseListItem, captureImages);
    if (replacements.has(el)) {
      clone.innerHTML = replacements.get(el);
      return clone;
    }
    const metadata = bylineIn(el);
    for (const child of el.childNodes) {
      if (child.nodeType === Node.TEXT_NODE) clone.appendChild(child.cloneNode());
      if (child.nodeType !== Node.ELEMENT_NODE) continue;
      if (el.matches("details:not([open])") && !child.matches("summary")) continue;
      if (child.matches("img") && video.decorativeIcon(child, getComputedStyle(child))) continue;
      if (metadata?.sources.includes(child)) {
        if (child === metadata.sources[0]) clone.appendChild(metadata.line);
        continue;
      }
      const copy = cloneVisible(child, replacements, scopeRect, false, badges, captureImages);
      if (copy) clone.appendChild(copy);
    }
    figureCaption(clone);
    return clone;
  }

  function elementHtml(root, includeRoot = false, replacements = new Map(), record = false, badges, captureImages) {
    if (!root?.isConnected || !rendered(root)) return "";
    const rect = root.getBoundingClientRect();
    const clone = cloneVisible(root, replacements, rect.width ? rect : { left: 0, right: innerWidth }, includeRoot, badges, captureImages);
    if (!clone) return "";
    if (!includeRoot) {
      normalizeLists(clone);
      return clean(clone);
    }
    const wrap = document.createElement("div");
    wrap.appendChild(clone);
    // Normalize descendants before reparsing a record, but leave its own list
    // hint for grouping with adjacent records.
    normalizeLists(record ? clone : wrap);
    return clean(wrap);
  }

  function selectionHtml(captureImages) {
    const sel = getSelection();
    if (!sel || sel.isCollapsed) return "";
    const result = document.createElement("div");
    for (let i = 0; i < sel.rangeCount; i++) {
      const range = sel.getRangeAt(i);
      const common = range.commonAncestorContainer;
      const root = common.nodeType === Node.ELEMENT_NODE ? common : common.parentElement;
      const selectedDialog = root?.closest(DIALOG);
      if (!root || !rendered(root, selectedDialog)) continue;
      // Pair a DOM Range with its live nodes so scripted selections cannot
      // pull CSS-hidden content into an otherwise legitimate fragment.
      const cloneSelection = (node) => {
        if (!range.intersectsNode(node)) return null;
        if (node.nodeType === Node.TEXT_NODE) {
          const start = node === range.startContainer ? range.startOffset : 0;
          const end = node === range.endContainer ? range.endOffset : node.length;
          return document.createTextNode(node.data.slice(start, end));
        }
        if (node.nodeType !== Node.ELEMENT_NODE) return null;
        const style = getComputedStyle(node);
        if (hidden(node, style, selectedDialog) || isListMarker(node) || isEditorSentinel(node)) return null;
        if (node !== common && video.decorativeIcon(node, style)) return null;
        if (node.matches(video.selector)) {
          const reference = video.describe(node);
          if (reference) return video.card(reference);
          if (node.matches("iframe,video,wistia-player,mux-player")) return null;
        }
        const image = graphicImage(node, captureImages) || accessibleImage(node, captureImages);
        if (image) return image;
        const copy = node === selectedDialog ? document.createElement("div") :
          cloneElement(node, style, undefined, node === common, captureImages);
        for (const child of node.childNodes) {
          if (node.matches("details:not([open])") &&
              (child.nodeType !== Node.ELEMENT_NODE || !child.matches("summary"))) continue;
          const selected = cloneSelection(child);
          if (selected) copy.appendChild(selected);
        }
        figureCaption(copy);
        return copy;
      };
      let content = cloneSelection(common);
      if (!content) continue;
      for (let el = common.parentElement; el?.matches("a,b,strong,i,em,u,s,strike,del,code,mark,span"); el = el.parentElement) {
        const wrapper = cloneElement(el, getComputedStyle(el));
        wrapper.appendChild(content);
        content = wrapper;
      }
      result.appendChild(content);
    }
    normalizeLists(result);
    return clean(result);
  }

  function isScroller(el) {
    if (el === documentScroller()) return el.scrollHeight > el.clientHeight + 2;
    const style = getComputedStyle(el);
    return /^(auto|scroll|overlay)$/.test(style.overflowY) && el.clientHeight > 0 &&
      el.scrollHeight > el.clientHeight + 2 && !hidden(el, style);
  }

  function scrollerOf(el) {
    for (let node = el; node; node = node.parentElement) {
      if (isScroller(node)) return node;
    }
    return documentScroller();
  }

  function viewport(scroller) {
    if (scroller === documentScroller()) return { top: 0, bottom: innerHeight, left: 0, right: innerWidth, height: innerHeight };
    const rect = scroller.getBoundingClientRect();
    const top = rect.top + scroller.clientTop;
    const left = rect.left + scroller.clientLeft;
    const height = scroller.clientHeight;
    return { top, bottom: top + height, left, right: left + scroller.clientWidth, height };
  }

  function discoverScrollers(root) {
    const found = [];
    for (const el of root.querySelectorAll("*")) {
      if (el.clientHeight && el.scrollHeight > el.clientHeight + 2 && isScroller(el) && rendered(el)) found.push(el);
    }
    return found;
  }

  function readableScore(el) {
    if (!rendered(el)) return 0;
    const root = el.getBoundingClientRect();
    if (!root.width || !root.height) return 0;
    const text = norm(el.innerText);
    const linked = [...el.querySelectorAll("a")].reduce((sum, link) => sum + norm(link.innerText).length, 0);
    return Math.max(0, text.length - linked * 0.85) +
      Math.min(400, el.querySelectorAll("p,h1,h2,figure,table,pre,blockquote,[role='heading']").length * 16) +
      Math.min(400, el.querySelectorAll(MEDIA).length * 100);
  }

  function bestRoot(selector) {
    let score = 0;
    let root;
    for (const el of document.querySelectorAll(selector)) {
      const next = readableScore(el);
      if (next > score) { root = el; score = next; }
    }
    return { root, score };
  }

  function findArticleRoot() {
    const article = bestRoot(ARTICLE);
    const main = bestRoot(MAIN);
    const editor = bestRoot(DOCUMENT);
    const dominant = Math.max(article.score, main.score, editor.score);
    const body = bestRoot(ARTICLE_BODY);
    if (body.root && body.score >= 80 && body.score >= article.score * 0.45 && body.score >= editor.score * 0.75) return body.root;
    if (article.root && article.score >= dominant * 0.45) return article.root;
    if (editor.root && editor.score >= dominant * 0.75) return editor.root;
    if (main.root) return main.root;
    const scrollers = discoverScrollers(document.body);
    let chosen;
    let score = 0;
    for (const scroller of scrollers) {
      const next = readableScore(scroller);
      if (next > score) { chosen = scroller; score = next; }
    }
    return score >= 80 && score >= readableScore(document.body) * 0.25 ? chosen : document.body;
  }

  function repeatedBadges(root) {
    const groups = new Map();
    for (const image of root.querySelectorAll("img[src]")) {
      const { width, height } = image.getBoundingClientRect();
      if (!(width > 0 && height > 0 && width <= 32 && height <= 32) || image.closest("figure")) continue;
      const context = image.closest("p,li,td,th,small,[role='listitem']") || image.parentElement?.parentElement;
      if (!norm(context?.textContent)) continue;
      const src = (image.currentSrc || image.getAttribute("src")).split(/[?#]/, 1)[0];
      if (!src) continue;
      const matches = groups.get(src) || [];
      matches.push(image);
      groups.set(src, matches);
    }
    return new Set([...groups.values()].filter(images => images.length >= 4).flat());
  }

  function replyPanel(el) {
    if (el.matches("[aria-label],section,[role='region']") &&
        el.querySelectorAll("[itemprop~='comment'],[itemtype$='/Comment']").length >= 2) return true;
    const repeated = new Map();
    for (const row of el.children) {
      if (!row.classList.length || !rendered(row) || !row.querySelector(REPLY) ||
          !row.querySelector("a[href]") || norm(row.innerText).length < 12) continue;
      const shape = row.localName + "." + [...row.classList].sort().join(".");
      const count = (repeated.get(shape) || 0) + 1;
      if (count >= 3) return true;
      repeated.set(shape, count);
    }
    return false;
  }

  function discussionPost() {
    const titles = [pageMeta().title, titleText(document.title)];
    const heading = [...document.querySelectorAll(HEADING)]
      .find((el) => titles.some(title => matchesPageTitle(titleText(el.innerText || ""), title)) && rendered(el));
    if (!heading) return null;
    for (let panel = heading.parentElement; panel?.parentElement && panel !== document.body; panel = panel.parentElement) {
      const bounds = panel.getBoundingClientRect();
      if (!bounds.width || !bounds.height) continue;
      // A discussion thread below the lead panel is stronger evidence than an arbitrary section break.
      let replies;
      let sibling = panel.nextElementSibling;
      for (let i = 0; sibling && i < 6; i++, sibling = sibling.nextElementSibling) {
        if (!rendered(sibling)) continue;
        const next = sibling.getBoundingClientRect();
        const overlap = Math.min(bounds.right, next.right) - Math.max(bounds.left, next.left);
        if (next.top >= bounds.bottom - 4 && overlap >= Math.min(bounds.width, next.width) * 0.8 && replyPanel(sibling)) {
          replies = sibling;
          break;
        }
        if (norm(sibling.innerText).length > 180) break;
      }
      if (!replies) continue;
      const body = [...panel.children].filter((el) => {
        if (!rendered(el) || el.contains(heading) || !(heading.compareDocumentPosition(el) & Node.DOCUMENT_POSITION_FOLLOWING)) return false;
        // Ignore short, link-heavy controls while preserving rich post content.
        const text = norm(el.innerText);
        const linked = [...el.querySelectorAll("a")].reduce((sum, link) => sum + norm(link.innerText).length, 0);
        return (text.length >= 24 && linked < text.length * 0.65) || el.matches(MEDIA) || el.querySelector(MEDIA);
      });
      if (body.length === 1) return { root: body[0], heading, includeRoot: true };
      if (body.length > 1) return { root: panel, heading, includeRoot: false };
    }
    return null;
  }

  function blockAt(element, scope = document.body) {
    for (let el = element; el && scope.contains(el); el = el.parentElement) {
      if (ignored(el)) return null;
      if (el.matches(ATOMIC) || paintedGraphic(el) || semanticTag(el)) {
        // Keep intact list items and table rows when choosing a block range.
        return el.closest("li,tr") || el;
      }
      if (BLOCK.includes(getComputedStyle(el).display) && norm(el.innerText)) return el;
    }
    return null;
  }

  function rangePoint(element, scope) {
    const block = blockAt(element, scope);
    if (!block || !rendered(block)) return null;
    const scroller = scrollerOf(block);
    const rect = block.getBoundingClientRect();
    const view = viewport(scroller);
    return { block, scope, scroller, top: rect.top - view.top + scroller.scrollTop,
      bottom: rect.bottom - view.top + scroller.scrollTop };
  }

  function settle(root, ms = 90, limit = 460) {
    return new Promise((resolve) => {
      let quiet;
      const deadline = setTimeout(done, limit);
      const observer = new MutationObserver(() => {
        clearTimeout(quiet);
        quiet = setTimeout(done, ms);
      });
      function done() {
        clearTimeout(quiet);
        clearTimeout(deadline);
        observer.disconnect();
        resolve();
      }
      observer.observe(root, { childList: true, subtree: true, characterData: true,
        attributes: true, attributeFilter: ["open", "aria-expanded", "style", "src"] });
      // Include asynchronous rendering triggered by the scroll event.
      quiet = setTimeout(done, ms);
    });
  }

  function expand(root, view, restore, seen) {
    let changed = false;
    for (const details of root.querySelectorAll("details:not([open]),button:not([type='submit']):not([type='reset'])[aria-expanded='false'][aria-controls]")) {
      if (seen.has(details)) continue;
      const native = details.matches("details");
      const control = native ? details.querySelector(":scope > summary") : details;
      const target = native ? details : document.getElementById(details.getAttribute("aria-controls"));
      if (!control || !target || !root.contains(target) || target.matches(NOISE) ||
          control.closest("nav,aside,footer,form,dialog,[role='navigation'],[aria-haspopup]")) continue;
      const rect = control.getBoundingClientRect();
      const style = getComputedStyle(control);
      if (!rect.width || rect.bottom < view.top || rect.top > view.bottom || style.visibility !== "visible") continue;
      seen.add(details);
      if (native) {
        details.open = true;
        restore.push(() => { details.open = false; });
      } else {
        control.click();
        restore.push(() => {
          if (control.isConnected && control.getAttribute("aria-expanded") === "true") control.click();
        });
      }
      changed = true;
    }
    return changed;
  }

  function contentBlocks(root, view, replacements, rowMode = false) {
    const results = [];
    function visit(el) {
      const style = getComputedStyle(el);
      if (hidden(el, style) || (el !== root && /^(sticky|fixed)$/.test(style.position))) return;
      const rect = el.getBoundingClientRect();
      if (rect.height > 0 && (rect.bottom <= view.top || rect.top >= view.bottom ||
          rect.right <= view.left || rect.left >= view.right)) return;
      if (el !== root && replacements.has(el)) {
        results.push(el);
        return;
      }
      const atomic = el.matches(ATOMIC + ",header," + EDITOR_TEXT + "," + EDITOR_HEADER) ||
        semanticTag(el) || listType(el, style);
      if (paintedGraphic(el) || (el.matches(IMAGE_SURFACE) && renderedImage(el))) {
        results.push(el);
        return;
      }
      // A tall list/table can itself be the virtual track. Record mounted
      // rows/items instead of taking a different whole-list snapshot per frame.
      const track = el.matches("ol,ul,table,tbody,[role='list'],[role='rowgroup']") &&
        (rowMode || rect.height > view.height * 1.5);
      if ((atomic && !track && el !== root) || el.matches("tr,[role='listitem'],[role='row']")) {
        if (usable(el)) results.push(el);
        return;
      }
      const children = [...el.children].filter((child) => !ignored(child));
      const hasBlocks = children.some((child) => child.matches(ATOMIC + ",div,section,article,summary") ||
        BLOCK.includes(getComputedStyle(child).display));
      if (!hasBlocks && usable(el)) { results.push(el); return; }
      for (const child of children) visit(child);
    }
    visit(root);
    return results;
  }

  function identity(el) {
    const text = norm(el.innerText ?? el.textContent);
    const selector = MEDIA + "," + IMAGE_SURFACE;
    const elements = el.matches(selector) ? [el] : [...el.querySelectorAll(selector)];
    const media = elements.map((node) => node.matches("img")
      ? node.currentSrc || node.getAttribute("src")
      : node.matches(IMAGE_SURFACE) ? renderedImage(node)?.source : video.describe(node)?.href).filter(Boolean).join("|");
    return text || media || paintedGraphic(el) ? `${semanticTag(el) || el.localName}\n${text}\n${media}` : "";
  }

  function htmlForRecords(records) {
    let html = "";
    let wrapper = "";
    for (const { html: chunk, group } of records.sort((a, b) => a.y - b.y || a.x - b.x || a.order - b.order)) {
      if (group !== wrapper) {
        if (wrapper) html += wrapper === "table" ? "</tbody></table>" : `</${wrapper}>`;
        if (group) html += group === "table" ? "<table><tbody>" : `<${group}>`;
        wrapper = group;
      }
      html += chunk;
    }
    if (wrapper) html += wrapper === "table" ? "</tbody></table>" : `</${wrapper}>`;
    const template = document.createElement("template");
    template.innerHTML = html;
    normalizeLists(template.content);
    return template.innerHTML;
  }

  async function sweep(root, scroller, state, range) {
    const { replacements, seen, restore, deadline, signal, captureImages } = state;
    const records = new Map();
    const original = scroller.scrollTop;
    const view = () => viewport(scroller);
    const style = scroller.style;
    const properties = ["scroll-snap-type", "overflow-anchor"];
    const values = properties.map((key) => [key, style.getPropertyValue(key), style.getPropertyPriority(key)]);
    for (const key of properties) style.setProperty(key, "none", "important");
    const setTop = (top) => scroller.scrollTo({ top, behavior: "instant" });
    // Restore in reverse order after all nested surfaces and folds are done.
    state.scrollRestore.push(() => {
      setTop(original);
      for (const [key, value, priority] of values) {
        if (value) style.setProperty(key, value, priority);
        else style.removeProperty(key);
      }
    });
    let order = 0;
    let incomplete = false;
    let skipped = 0;
    const snapshot = async () => {
      const frame = view();
      const top = scroller.scrollTop;
      for (const el of contentBlocks(root, frame, replacements, !!range)) {
        const rect = el.getBoundingClientRect();
        const y = top + rect.top - frame.top;
        if (range && (y >= range.bottom - 0.5 || y + rect.height <= range.top + 0.5)) continue;
        const key = identity(el);
        if (!key) continue;
        const matches = records.get(key) || [];
        const existing = matches.find((item) =>
          Math.abs(item.y - y) <= 8 && Math.abs(item.x - rect.left) <= 16);
        if (existing) {
          existing.el = el;
          if (existing.html.includes("<img")) elementHtml(el, true, replacements, true, state.badges, captureImages);
          continue;
        }
        const html = elementHtml(el, true, replacements, true, state.badges, captureImages);
        if (!html) continue;
        const group = el.matches("tr") ? "table" : "";
        matches.push({ el, html, key, y, x: rect.left, order: order++, group });
        records.set(key, matches);
      }
      return captureImages.flush(signal, frame);
    };
    const lower = () => {
      if (range) return Math.max(0, range.top - 2);
      if (root === scroller) return 0;
      return Math.max(0, scroller.scrollTop + root.getBoundingClientRect().top - view().top);
    };
    const upper = () => {
      const max = Math.max(0, scroller.scrollHeight - scroller.clientHeight);
      if (range) return Math.max(0, Math.min(max, range.bottom - view().height + 2));
      if (root === scroller || root === document.body) return max;
      const bottom = scroller.scrollTop + root.getBoundingClientRect().bottom - view().top;
      return Math.max(0, Math.min(max, bottom - view().height + 2));
    };

    setTop(Math.min(lower(), upper()));
    await settle(root);
    for (;;) {
      if (signal?.aborted) throw new DOMException("Capture canceled", "AbortError");
      if (!range && expand(root, view(), restore, seen)) await settle(root, 110, 600);
      const imageStep = await snapshot();
      if (Date.now() >= deadline) { incomplete = true; break; }
      const here = scroller.scrollTop;
      const end = upper();
      if (here >= end - 2) {
        if (range) break;
        // A lazy loader may append content once the viewport reaches the end.
        await settle(root, 360, 720);
        if (upper() <= end + 2) { await snapshot(); break; }
      }
      const step = Math.min(imageStep ?? Infinity, view().height * 0.66);
      setTop(Math.min(upper(), here + Math.max(1, Math.floor(step))));
      await settle(root);
      if (scroller.scrollTop <= here + 0.5 && ++skipped >= 2) { incomplete = true; break; }
      if (scroller.scrollTop > here + 0.5) skipped = 0;
    }
    const all = [...records.values()].flat();
    const currentView = view();
    const evicted = all.some((item) => !item.el.isConnected || identity(item.el) !== item.key ||
      Math.abs(item.el.getBoundingClientRect().top - currentView.top + scroller.scrollTop - item.y) > 24);
    return { html: htmlForRecords(all), evicted, incomplete };
  }

  function notice(signalController) {
    const host = document.createElement("div");
    host.style.cssText = "all:initial;position:fixed;bottom:16px;right:16px;z-index:2147483647";
    const panel = document.createElement("div");
    panel.style.cssText = "color-scheme:light dark;background:light-dark(#fff,#262626);color:light-dark(#171717,#fafafa);padding:8px 12px;border-radius:10px;font:12px system-ui;box-shadow:0 0 0 1px light-dark(#00000012,#ffffff1a),0 3px 12px #0003";
    panel.setAttribute("role", "status");
    panel.textContent = chrome.i18n.getMessage("collecting");
    host.attachShadow({ mode: "closed" }).append(panel);
    document.documentElement.appendChild(host);
    const cancel = (event) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopImmediatePropagation();
      signalController.abort();
    };
    window.addEventListener("keydown", cancel, true);
    return () => { window.removeEventListener("keydown", cancel, true); host.remove(); };
  }

  let running = false;

  async function collect(root, { range, includeRoot = false, article = false, gallery, player } = {}) {
    if (!root?.isConnected) return { html: "" };
    if (running) throw new DOMException("", "ClipBusy");
    running = true;
    const controller = new AbortController();
    const captureImages = images.start();
    const state = { signal: controller.signal, deadline: Date.now() + 120000, replacements: new Map(),
      restore: [], scrollRestore: [], seen: new WeakSet(), badges: article ? repeatedBadges(root) : undefined, captureImages };
    const removeNotice = notice(controller);
    const { replacements, restore, scrollRestore, seen } = state;
    try {
      let incomplete = false;
      if (range) {
        const result = await sweep(root, range.scroller, state, range);
        return { ...captureImages.finish(result.html), incomplete: result.incomplete };
      }
      const lead = player ? video.card(player).outerHTML : cloneGallery(gallery, captureImages)?.innerHTML || "";
      const outer = scrollerOf(root);
      // Preserve each nested surface in its original position in the outer DOM.
      const inner = discoverScrollers(root).reverse();
      for (const scroller of inner) {
        if (state.signal.aborted) throw new DOMException("Capture canceled", "AbortError");
        const result = await sweep(scroller, scroller, state);
        incomplete ||= result.incomplete;
        if (result.evicted && result.html) replacements.set(scroller, result.html);
        if (Date.now() >= state.deadline) break;
      }
      if (isScroller(outer)) {
        const result = await sweep(root, outer, state);
        incomplete ||= result.incomplete;
        if (result.evicted && result.html) {
          if (!includeRoot || root.matches("html,body")) return { ...captureImages.finish(lead + result.html), incomplete };
          replacements.set(root, result.html);
        }
      } else {
        for (let pass = 0; pass < 12 && expand(root, viewport(outer), restore, seen); pass++) {
          await settle(root);
        }
      }
      const html = elementHtml(root, includeRoot, replacements, false, state.badges, captureImages);
      await captureImages.flush(state.signal);
      if (state.signal.aborted) throw new DOMException("Capture canceled", "AbortError");
      return { ...captureImages.finish(lead + html), incomplete };
    } finally {
      for (const undo of restore.reverse()) { try { undo(); } catch (_) {} }
      for (const undo of scrollRestore.reverse()) { try { undo(); } catch (_) {} }
      // Apply positions again after collapse-related layout and anchoring settle.
      if (scrollRestore.length && restore.length) {
        await wait(80);
        for (const undo of scrollRestore) { try { undo(); } catch (_) {} }
      }
      removeNotice();
      running = false;
    }
  }

  async function captureRange(start, end) {
    if (!start || !end) return { ...pageMeta(), html: "" };
    if (start.scroller !== end.scroller) {
      const a = start.block;
      const b = end.block;
      if (!a.isConnected || !b.isConnected) throw new DOMException("", "ClipRangeScroller");
      const range = document.createRange();
      const backwards = a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_PRECEDING;
      range.setStartBefore(backwards ? b : a);
      range.setEndAfter(backwards ? a : b);
      const selection = getSelection();
      const previous = [...Array(selection.rangeCount)].map((_, i) => selection.getRangeAt(i).cloneRange());
      selection.removeAllRanges();
      selection.addRange(range);
      try { return { ...pageMeta(), ...await captureSelection() }; }
      finally { selection.removeAllRanges(); previous.forEach((r) => selection.addRange(r)); }
    }
    const range = { scroller: start.scroller, top: Math.min(start.top, end.top), bottom: Math.max(start.bottom, end.bottom) };
    let scope = start.scope === end.scope && start.scope.isConnected ? start.scope : document.body;
    if (range.scroller !== documentScroller() && scope.contains(range.scroller)) scope = range.scroller;
    return { ...pageMeta(), ...await collect(scope, { range }) };
  }

  async function captureSelection() {
    const captureImages = images.start();
    const html = selectionHtml(captureImages);
    await captureImages.flush();
    return captureImages.finish(html);
  }

  globalThis.FeiNotesClip = {
    version, findArticleRoot, rangePoint,
    captureElement: async (element) => ({ ...pageMeta(), ...await collect(element, { includeRoot: true }) }),
    captureRange,
    async capture(mode) {
      if (mode === "link") return { ...pageMeta(), html: "" };
      if (mode === "selection") {
        const result = await captureSelection();
        return { ...pageMeta(), ...result, needRange: !result.html };
      }
      let post = mediaPost() || discussionPost();
      let root = post?.root ?? findArticleRoot();
      if (root === document.body && ![...root.querySelectorAll(HEADING)].some(rendered)) {
        // Some client-rendered pages update the tab title before mounting their article.
        await settle(root, 360, 1000);
        post = mediaPost() || discussionPost();
        root = post?.root ?? findArticleRoot();
      }
      return { ...pageMeta(root, post?.heading), ...await collect(root, {
        includeRoot: post?.includeRoot, article: true, gallery: post?.gallery, player: post?.player,
      }) };
    },
  };
})();
