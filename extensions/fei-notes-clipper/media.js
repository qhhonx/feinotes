// Resolve public player references without loading or inspecting embedded frames.
(() => {
  const selector = [
    "video", "iframe", "wistia-player[media-id]", "mux-player[playback-id]",
    "blockquote.tiktok-embed[cite]", ".fb-video[data-href]",
    ".instagram-media[data-instgrm-permalink*='/reel/']", ".instagram-media[data-instgrm-permalink*='/tv/']",
  ].join(",");
  const players = [
    ["YouTube", /^(?:(?:www\.|m\.)?youtube\.com|(?:www\.)?youtube-nocookie\.com)$/, /^\/(?:embed\/[^/]+|(?:shorts|live)\/[^/]+|watch|playlist)\/?$/],
    ["YouTube", /^youtu\.be$/, /^\/[^/]+\/?$/],
    ["Vimeo", /^(?:player\.|www\.)?vimeo\.com$/, /^\/(?:video\/)?\d+(?:\/[^/]+)?\/?$/],
    ["Wistia", /^(?:fast\.)?wistia\.(?:com|net)$/, /^\/embed\/(?:iframe|medias)\/\w+\/?$/],
    ["Wistia", /^(?:[a-z0-9-]+\.)?wistia\.com$/, /^\/medias\/\w+\/?$/],
    ["Dailymotion", /^(?:www\.|geo\.)?dailymotion\.com$/, /^\/(?:embed\/video\/\w+|video\/\w+|player(?:\/[^/]+)?\.html)\/?$/],
    ["Dailymotion", /^dai\.ly$/, /^\/[^/]+\/?$/],
    ["Twitch", /^player\.twitch\.tv$/, /^\/$/],
    ["Twitch", /^clips\.twitch\.tv$/, /^\/[\w-]+\/?$/],
    ["Twitch", /^(?:www\.|m\.)?twitch\.tv$/, /^\/(?:videos\/\d+|collections\/[\w-]+|[\w-]+\/clip\/[\w-]+)\/?$/],
    ["Kick", /^player\.kick\.com$/, /^\/[\w-]+\/?$/],
    ["Rumble", /^(?:www\.)?rumble\.com$/, /^\/(?:embed\/v\w+|v[\w-]+\.html)\/?$/],
    ["VK Video", /^(?:vk\.com|vkvideo\.ru)$/, /^\/(?:video_ext\.php|video-?\d+_\d+)\/?$/],
    ["Loom", /^(?:www\.)?loom\.com$/, /^\/(?:embed|share)\/[\w-]+\/?$/],
    ["Streamable", /^(?:www\.)?streamable\.com$/, /^\/(?:e\/)?\w+\/?$/],
    ["TikTok", /^(?:www\.)?tiktok\.com$/, /^\/(?:player\/v1\/\d+|embed\/(?:v2\/)?\d+|@[^/]+\/video\/\d+)\/?$/],
    ["Instagram", /^(?:www\.)?instagram\.com$/, /^\/(?:reel|tv)\/[\w-]+(?:\/embed(?:\/captioned)?)?\/?$/],
    ["Facebook", /^(?:www\.|web\.|m\.)?facebook\.com$/, /^\/(?:plugins\/video\.php|[^/]+\/videos\/\d+|reel\/\d+|watch)\/?$/],
    ["X", /^(?:(?:www\.)?x\.com|(?:www\.|platform\.)?twitter\.com)$/, /^\/(?:i\/videos\/tweet\/\d+|[^/]+\/status\/\d+\/video\/\d+)\/?$/],
    ["哔哩哔哩", /^player\.bilibili\.com$/, /^\/player\.html$/],
    ["哔哩哔哩", /^(?:www\.|m\.)?bilibili\.com$/, /^\/(?:video\/(?:BV\w+|av\d+)|bangumi\/play\/(?:ep|ss)\d+)\/?$/i],
    ["AcFun", /^(?:www\.|m\.)?acfun\.cn$/, /^\/(?:player|v\/ac\d+)\/?$/],
    ["腾讯视频", /^v\.qq\.com$/, /^\/(?:txp\/iframe\/player\.html|iframe\/player\.html|x\/(?:page\/[\w-]+|cover\/[\w-]+(?:\/[\w-]+)?)\.html)$/],
    ["优酷", /^(?:player\.|v\.)?youku\.com$/, /^\/(?:embed\/[\w=-]+|v(?:_show)?\/id_[\w=-]+\.html)\/?$/],
    ["爱奇艺", /^open\.iqiyi\.com$/, /^\/developer\/player_js\/coopPlayerIndex\.html$/],
    ["爱奇艺", /^(?:www\.|m\.)?iqiyi\.com$/, /^\/v_[\w-]+\.html$/],
    ["抖音", /^open\.douyin\.com$/, /^\/player\/video\/?$/],
    ["抖音", /^(?:www\.|m\.)?douyin\.com$/, /^\/video\/\d+\/?$/],
    ["快手", /^(?:www\.|m\.)?kuaishou\.com$/, /^\/short-video\/[\w-]+\/?$/],
    ["西瓜视频", /^(?:www\.)?ixigua\.com$/, /^\/(?:iframe\/)?\d+\/?$/],
    ["芒果 TV", /^(?:www\.)?mgtv\.com$/, /^\/b\/\d+\/\d+\.html$/],
    ["TED", /^(?:embed\.|www\.)?ted\.com$/, /^\/talks\/\w+\/?$/],
    ["Cloudflare Stream", /^(?:iframe\.videodelivery\.net|customer-[a-z0-9]+\.cloudflarestream\.com)$/, /^\/[\w-]+(?:\/iframe)?\/?$/],
    ["Mux", /^player\.mux\.com$/, /^\/[\w-]+\/?$/],
    ["Brightcove", /^players\.brightcove\.net$/, /^\/\d+\/[^/]+\/index\.html$/],
    ["JW Player", /^cdn\.jwplayer\.com$/, /^\/players\/[\w-]+\.html$/],
    ["Kaltura", /^(?:[a-z0-9-]+\.)?kaltura\.com$/, /^\/p\/\d+\/.*(?:embedPlaykitJs|embedIframeJs|mwEmbedFrame)(?:\/|\.php|$)/i],
    ["PeerTube", /./, /^\/videos\/embed\/(?:[\da-f]{8}(?:-[\da-f]{4}){3}-[\da-f]{12}|[a-z0-9]{22})\/?$/i],
  ];

  function webUrl(value, base) {
    if (!value?.trim() || /[\u0000-\u001f\u007f]/.test(value) || value.length > 8192) return null;
    try {
      const url = new URL(value, base);
      return /^https?:$/.test(url.protocol) && !url.username && !url.password ? url : null;
    } catch (_) { return null; }
  }

  function providerFor(url) {
    const provider = players.find(([, host, path]) => host.test(url.hostname) && path.test(url.pathname))?.[0];
    const has = (...keys) => keys.some((key) => url.searchParams.get(key));
    if (url.hostname === "player.twitch.tv" && !has("channel", "collection", "video")) return null;
    if (url.hostname === "player.bilibili.com" && !has("bvid", "aid", "episodeId", "seasonId")) return null;
    if (url.hostname === "open.douyin.com" && !has("vid")) return null;
    if (provider === "AcFun" && url.pathname === "/player" && !has("id")) return null;
    if (url.pathname === "/watch" && provider === "YouTube" && !has("v")) return null;
    if (provider === "YouTube" && /^\/(?:playlist|embed\/videoseries)\/?$/.test(url.pathname) && !has("list")) return null;
    return provider;
  }

  function watchUrl(url, provider, base) {
    const param = (key) => url.searchParams.get(key);
    const id = url.pathname.split("/").filter(Boolean).at(-1);
    const page = (href) => webUrl(href)?.href;
    const withQuery = (href, entries) => {
      const result = new URL(href);
      for (const [key, value] of entries) if (value) result.searchParams.set(key, value);
      return result.href;
    };
    if (provider === "YouTube" && url.pathname.startsWith("/embed/")) {
      const list = param("list");
      if (id === "videoseries" && list) return withQuery("https://www.youtube.com/playlist", [["list", list]]);
      if (/^[\w-]{11}$/.test(id)) {
        return withQuery("https://www.youtube.com/watch", [["v", id], ["t", param("start") || param("t")], ["list", list]]);
      }
    }
    if (provider === "Vimeo" && url.hostname === "player.vimeo.com" && /^\d+$/.test(id) && !param("h")) {
      return page(`https://vimeo.com/${id}${url.hash}`);
    }
    if (provider === "Dailymotion") {
      const video = param("video") || (url.pathname.startsWith("/embed/video/") ? id : "");
      if (/^\w+$/.test(video || "")) return withQuery(`https://www.dailymotion.com/video/${video}`, [["start", param("startTime")]]);
    }
    if (provider === "Twitch") {
      const video = param("video")?.replace(/^v/, "");
      const channel = param("channel");
      const clip = param("clip");
      const collection = param("collection");
      if (/^\d+$/.test(video || "")) return withQuery(`https://www.twitch.tv/videos/${video}`, [["t", param("time")]]);
      if (url.hostname === "player.twitch.tv" && /^\w+$/.test(channel || "")) return page(`https://www.twitch.tv/${channel}`);
      if (url.hostname === "player.twitch.tv" && /^[\w-]+$/.test(collection || "")) return page(`https://www.twitch.tv/collections/${collection}`);
      if (url.hostname === "clips.twitch.tv" && /^[\w-]+$/.test(clip || "")) return page(`https://clips.twitch.tv/${clip}`);
    }
    if (provider === "Facebook" && url.pathname === "/plugins/video.php") {
      const target = webUrl(param("href"));
      if (target && providerFor(target) === "Facebook" && target.pathname !== url.pathname) return target.href;
    }
    if (provider === "Loom" && url.pathname.startsWith("/embed/")) return page(`https://www.loom.com/share/${id}`);
    if (provider === "Kick") return page(`https://kick.com/${id}`);
    if (provider === "Streamable" && url.pathname.startsWith("/e/")) return page(`https://streamable.com/${id}`);
    if (provider === "TED" && url.hostname === "embed.ted.com") return page(`https://www.ted.com/talks/${id}`);
    if (provider === "抖音" && url.hostname === "open.douyin.com" && /^\d+$/.test(param("vid") || "")) {
      return page(`https://www.douyin.com/video/${param("vid")}`);
    }
    if (provider === "腾讯视频" && url.pathname.endsWith("/player.html") && /^[\w-]+$/.test(param("vid") || "")) {
      return page(`https://v.qq.com/x/page/${param("vid")}.html`);
    }
    if (provider === "西瓜视频" && url.pathname.startsWith("/iframe/")) return page(`https://www.ixigua.com/${id}`);
    // Avoid persisting signed stream URLs or credentials from player bootstrap queries.
    if ([...url.searchParams.keys()].some((key) => /^(?:access[_-]?token|token|auth|signature|sig|hdnea|x-amz-.+)$/i.test(key))) {
      return webUrl(base)?.href;
    }
    return url.href;
  }

  function reference(value, base, { title, native = false, explicit = false, fallback = base } = {}) {
    const url = webUrl(value, base);
    const provider = url && providerFor(url);
    const direct = url && /\.(?:mp4|webm|mov|m4v|ogv|m3u8|mpd)$/i.test(url.pathname);
    if (!native && !(provider || direct || (url && explicit))) return null;
    const href = url ? watchUrl(url, provider, fallback) : webUrl(fallback)?.href;
    if (!href) return null;
    const name = title?.replace(/\s+/g, " ").trim().slice(0, 200);
    const label = name && provider && !name.toLowerCase().includes(provider.toLowerCase())
      ? `${provider} · ${name}` : name || provider || chrome.i18n.getMessage("clipVideo");
    return { href, label };
  }

  function describe(el) {
    const base = el.baseURI;
    const title = el.getAttribute("title") || el.getAttribute("aria-label");
    const fallback = el.ownerDocument.URL;
    if (el.matches("video")) {
      const sources = [el.currentSrc, el.getAttribute("src"),
        ...Array.from(el.querySelectorAll(":scope > source[src]"), (source) => source.getAttribute("src"))];
      return reference(sources.find((src) => webUrl(src, base)), base, { title, native: true, fallback });
    }
    if (el.matches("iframe")) {
      const explicit = el.matches("[itemprop~='embedUrl']") && !!el.closest("[itemtype$='/VideoObject']");
      const opts = { title, explicit, fallback };
      return reference(el.getAttribute("src"), base, opts) || reference(el.getAttribute("data-src"), base, opts);
    }
    const wistia = el.getAttribute("media-id");
    if (el.matches("wistia-player") && /^[a-z0-9]+$/i.test(wistia || "")) {
      return reference(`https://fast.wistia.net/embed/iframe/${wistia}`, base, { title, fallback });
    }
    const mux = el.getAttribute("playback-id");
    if (el.matches("mux-player") && /^[\w-]+$/.test(mux || "")) return reference(`https://player.mux.com/${mux}`, base, { title, fallback });
    return reference(el.getAttribute("cite") || el.getAttribute("data-instgrm-permalink") || el.getAttribute("data-href"), base, { title, fallback });
  }

  function card({ href, label }) {
    // The document importer already understands this native callout shape.
    const wrap = document.createElement("div");
    wrap.dataset.emojiId = "clapper";
    const callout = document.createElement("div");
    callout.className = "callout-block";
    const link = document.createElement("a");
    link.href = href;
    link.textContent = label;
    callout.append(link);
    wrap.append(callout);
    return wrap;
  }

  function decorativeIcon(el, style) {
    if (!el.matches("img") || !style.display.startsWith("inline")) return false;
    const { width, height } = el.getBoundingClientRect();
    if (!(width > 0 && height > 0 && width <= 32 && height <= 32)) return false;
    const line = el.closest("a") || el.closest("li,p,button,label,[role='listitem']") || el.parentElement;
    if (!line?.textContent.trim()) return false;
    const alt = el.getAttribute("alt");
    return el.matches("[aria-hidden='true'],[role='presentation'],[role='none']") || alt === "" ||
      (/^(?:[^>]+\.svg\s*>\s*)?icon$/i.test(alt?.trim() || "") &&
        /\.svg(?:[?#]|$)/i.test(el.currentSrc || el.getAttribute("src") || ""));
  }

  globalThis.FeiNotesClipMedia = { selector, describe, reference, card, decorativeIcon };
})();
