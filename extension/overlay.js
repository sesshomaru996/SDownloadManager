(() => {
  function eligible(video, rect, width, height) {
    return (!video.paused || video.played.length > 0) && rect.width >= 200 && rect.height >= 120 &&
      rect.bottom > 0 && rect.right > 0 && rect.left < width && rect.top < height
  }
  if (typeof module !== 'undefined') {
    module.exports = eligible
    return
  }

  const api = globalThis.browser || chrome
  const SPECIAL = /(^|\.)(youtube\.com|youtube-nocookie\.com|youtu\.be|vimeo\.com|facebook\.com|instagram\.com|tiktok\.com|twitch\.tv|dailymotion\.com|x\.com|twitter\.com|bilibili\.com)$/i
  const VIDEO_PATH = /\/(watch|shorts|live|embed|clip|reel|reels|video|videos|v|status|p|tv)\b|^\/[\w-]{11}$|\/\d{6,}/i

  // Hover previews and feeds play videos on pages that are not the video's own page (YouTube home,
  // search, a channel). Use the video's own link when the page is not one.
  function videoPageUrl(video) {
    if (VIDEO_PATH.test(location.pathname + location.search) && location.pathname !== '/') return location.href
    let node = video
    for (let i = 0; node && i < 10; i++, node = node.parentElement) {
      for (const a of node.querySelectorAll?.('a[href]') || []) {
        try {
          const u = new URL(a.href, location.href)
          if (u.origin === location.origin && VIDEO_PATH.test(u.pathname + u.search) && u.pathname !== '/') return u.href
        } catch {}
      }
    }
    return ''
  }
  const vi = api.i18n.getUILanguage().startsWith('vi')
  const label = vi ? 'Tải video' : 'Download video'
  const items = new Map()
  let pointer

  function create(video) {
    const host = document.createElement('div')
    host.style.cssText = 'all:initial!important;position:fixed!important;z-index:2147483647!important'
    const button = document.createElement('button')
    button.style.cssText = 'cursor:pointer;background:#1164ce;color:white;border:1px solid #ffffff55;border-radius:7px;padding:6px 10px;font:600 13px system-ui;box-shadow:0 2px 8px #0005;white-space:nowrap'
    button.textContent = label
    button.onclick = async event => {
      event.stopPropagation()
      if (!event.isTrusted) return
      button.disabled = true
      try {
        const own = videoPageUrl(video)
        if (!own && SPECIAL.test(location.hostname)) throw Error('no-link')
        const result = await api.runtime.sendMessage({ op: 'video', pageUrl: own || location.href, title: document.title, src: video.currentSrc })
        if (!result?.ok) throw Error(result?.error || 'unknown')
        button.textContent = vi ? 'Đã gửi' : 'Sent'
      } catch (e) {
        // Show the real reason: "Cannot connect" alone gives nobody anything to act on.
        // After the extension is reloaded, pages that were already open keep a dead copy of this script.
        const stale = /context invalidated|Receiving end|message port closed/i.test(e.message)
        const reason = e.message === 'no-link' ? (vi ? 'Mở video rồi bấm lại' : 'Open the video, then retry')
          : stale ? (vi ? 'Tải lại trang (F5) rồi bấm lại' : 'Reload the page (F5), then retry')
          : (vi ? 'Lỗi: ' : 'Error: ') + (e.message || '').slice(0, 80)
        button.textContent = reason
        console.warn('S Download Manager:', e.message)
      }
      setTimeout(() => { button.textContent = label; button.disabled = false }, 5000)
    }
    host.attachShadow({ mode: 'closed' }).append(button)
    const item = { host, button, last: Date.now() }
    items.set(video, item)
    return item
  }

  function sync() {
    const visible = new Set()
    for (const video of document.querySelectorAll('video')) {
      const r = video.getBoundingClientRect()
      if (!eligible(video, r, innerWidth, innerHeight) || !video.checkVisibility({ opacityProperty: true, visibilityProperty: true })) continue
      visible.add(video)
      const item = items.get(video) || create(video)
      const { host, button } = item
      const parent = document.fullscreenElement || document.documentElement
      if (host.parentNode !== parent) parent.append(host)
      if (pointer && pointer.clientX >= r.left && pointer.clientX <= r.right &&
          pointer.clientY >= r.top && pointer.clientY <= r.bottom) item.last = Date.now()
      const display = Date.now() - item.last < 3200 || button.matches(':focus-visible') ? 'block' : 'none'
      host.style.setProperty('display', display, 'important')
      host.style.setProperty('top', Math.max(0, r.top) + 8 + 'px', 'important')
      host.style.setProperty('right', Math.max(0, innerWidth - r.right) + 8 + 'px', 'important')
    }
    if (!document.querySelector('video')) {
      clearInterval(timer)
      timer = null
    }
    for (const [video, item] of items) {
      if (!visible.has(video)) { item.host.remove(); items.delete(video) }
    }
  }

  let timer, active
  function enable(enabled) {
    active = enabled
    clearInterval(timer)
    if (enabled) {
      timer = setInterval(sync, 350)
      sync()
    } else {
      for (const item of items.values()) item.host.remove()
      items.clear()
      timer = null
    }
  }
  document.addEventListener('pointermove', e => { pointer = e }, true)
  document.addEventListener('pointerleave', () => { pointer = null })
  document.addEventListener('playing', e => {
    if (!active || e.target.localName !== 'video') return
    if (!timer) timer = setInterval(sync, 350)
    const item = items.get(e.target)
    if (item) item.last = Date.now()
    sync()
  }, true)
  api.storage.local.get({ overlay: true }).then(({ overlay }) => enable(overlay))
  api.storage.onChanged.addListener((changes, area) => {
    if (area === 'local' && changes.overlay) enable(changes.overlay.newValue !== false)
  })
})()
