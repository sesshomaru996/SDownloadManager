// Runs only when the user invokes the extension, in the browser's isolated world.
function collect() {
  const found = new Map();
  function add(raw, hint = "link", mime = "", resource = false) {
    if (!raw || !URL.canParse(raw)) return;
    const u = new URL(raw);
    if (!/^(https?|ftps?|magnet|thunder|flashget|qqdl):$/.test(u.protocol)) return;
    if (u.username || u.password) return;
    const path = u.pathname.toLowerCase();
    let type = hint;
    if (u.protocol === "magnet:" || path.endsWith(".torrent")) type = "torrent";
    else if (/\.(m3u8|mpd)$/.test(path) || /mpegurl|dash\+xml/i.test(mime)) type = "stream";
    else if (/\.(mp3|flac|aac|ogg|m4a|wav|opus|mp4|webm|mov|mkv|avi|m4v)$/.test(path) || /^(audio|video)\//i.test(mime)) type = "media";
    if (resource && type === "link") return;
    if (/^https?:$/.test(u.protocol)) u.hash = "";
    if (!found.has(u.href) || found.get(u.href) === "link" || type === "stream") found.set(u.href, type);
  }
  function scan(win) {
    const doc = win.document;
    for (const a of doc.querySelectorAll("a[href],area[href]")) {
      if (a.getAttribute("href").trim().replace(/^#.*/, "")) add(a.href, "link", a.type);
    }
    for (const el of doc.querySelectorAll("audio,video,video source,audio source")) {
      add(el.currentSrc || el.src, "media", el.type);
    }
    for (const r of win.performance.getEntriesByType("resource")) {
      add(r.name, ["audio", "video"].includes(r.initiatorType) ? "media" : "link", r.contentType, true);
    }
    for (const frame of doc.querySelectorAll("iframe")) {
      if (frame.contentDocument) scan(frame.contentWindow);
    }
  }
  scan(window);
  return Array.from(found, ([url, type]) => ({ url, type }));
}
