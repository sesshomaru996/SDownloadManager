if (typeof importScripts === 'function') importScripts('capture.js')

api.runtime.onInstalled.addListener(async () => {
  api.contextMenus.create({
    id: 'fluxdown',
    title: api.i18n.getUILanguage().startsWith('vi') ? 'Gửi tới S Download Manager' : 'Send to S Download Manager',
    contexts: ['link', 'video', 'audio', 'image'],
    targetUrlPatterns: ['http://*/*', 'https://*/*'],
  })
  api.contextMenus.create({
    id: 'toggle-auto',
    title: api.i18n.getUILanguage().startsWith('vi') ? 'Tắt/Bật bắt tải tự động' : 'Toggle automatic capture',
    contexts: ['action'],
  })
  if (!(await api.storage.local.get('rules')).rules) await api.storage.local.set({ rules: defaults })
})

// Hide the browser's download bubble while a capture is being decided. Restored shortly after,
// unless the browser keeps the download (bypass or app unreachable), so normal downloads stay visible.
function hideDownloadUi() {
  const set = (enabled) => {
    try {
      return Promise.resolve(api.downloads.setUiOptions({ enabled })).catch(() => {})
    } catch {
      return Promise.resolve()
    }
  }
  if (typeof api.downloads?.setUiOptions !== 'function') return () => {}
  set(false)
  return (captured) => {
    setTimeout(() => set(true), captured ? 1500 : 0)
  }
}

async function forward(info, item) {
  let text = '!'
  try {
    const rules = await savedRules()
    const url = item ? item.finalUrl || item.url : info.linkUrl || info.srcUrl
    if (!url) throw Error('Missing URL')
    if (item) {
      if (!matchesDownload(item, { ...rules, types: [] })) return
      const key = 'bypass:' + webURL(url).href
      // Hold the browser copy and hide its download UI right away, before any other await,
      // so the browser never shows a second download next to the app's confirmation window.
      const quiet = hideDownloadUi()
      const held = await Promise.resolve()
        .then(() => api.downloads.pause(item.id))
        .then(() => true, () => false)
      let handled = false
      try {
        const session = await api.storage.session.get(null)
        if (session.suspendedUntil > Date.now() || session[key] > Date.now()) return
        const expired = Object.keys(session).filter((k) => k.startsWith('bypass:') && session[k] <= Date.now())
        if (expired.length) await api.storage.session.remove(expired)
        const prefs = rules.endpoint === 'native' ? await request('native') : {}
        const types = prefs.types ? prefs.types.toLowerCase().split(/[,\s]+/).filter(Boolean) : rules.types
        const min_size = Math.max(rules.min_size || 0, prefs.min_size || 0)
        if (!matchesDownload(item, { ...rules, types, min_size })) return
        // A stale or unreachable custom endpoint must not block capture: fall back to native messaging.
        const reply = await request(rules.endpoint, url, { item }).catch((e) => {
          if (rules.endpoint === 'native') throw e
          return request('native', url, { item })
        })
        if (decision(reply) === 'bypass') {
          await api.storage.session.set({ [key]: Date.now() + 120000 })
          return
        }
        await api.downloads.cancel(item.id)
        await api.downloads.erase({ id: item.id })
        handled = true
        taken.add(item.id)
      } finally {
        if (held && !handled) await api.downloads.resume(item.id).catch(() => {})
        quiet(handled)
      }
    } else {
      await request(rules.endpoint, url, { stream: info.stream, stream_video_id: info.stream_video_id,
        stream_audio_id: info.stream_audio_id, pageUrl: info.frameUrl || info.pageUrl })
    }
    text = 'OK'
  } catch {
    // Report the failure without exposing signed URLs or the session link.
    text = '!'
  }
  await api.action.setBadgeText({ text })
  return text !== '!'
}

api.runtime.onMessage.addListener((message, sender, reply) => {
  if (sender.id !== api.runtime.id || !sender.tab) return
  if (message?.op === 'video') {
    forwardVideo(message, sender).then(ok => reply({ ok, error: ok ? '' : 'Unsupported page' }), e => reply({ ok: false, error: String(e?.message || e).slice(0, 120) }))
    return true
  }
  if (message?.op !== 'media') return
  forward({ linkUrl: message.url, stream: message.stream, stream_video_id: message.stream_video_id,
    stream_audio_id: message.stream_audio_id, pageUrl: sender.url || sender.tab.url })
    .then((ok) => reply({ ok }), () => reply({ ok: false }))
  return true
})

api.contextMenus.onClicked.addListener(async (info) => {
  if (info.menuItemId === 'fluxdown') return forward(info)
  if (info.menuItemId === 'toggle-auto') {
    const rules = await savedRules()
    const storage = rules.endpoint && rules.endpoint !== 'native' ? api.storage.session : api.storage.local
    await storage.set({ rules: rules.endpoint ? { ...rules, auto: !rules.auto } : defaults })
    await api.storage.session.remove('suspendedUntil')
  }
})

// Items the app has taken over. onDeterminingFilename runs before the browser's "Save as" dialog,
// so holding it until the app has decided keeps that dialog from appearing for captured downloads.
const taken = new Set()
const pending = new Map()

function onDownload(item) {
  if (!pending.has(item.id)) {
    const job = forward(null, item).finally(() => pending.delete(item.id))
    pending.set(item.id, job)
  }
  return pending.get(item.id)
}
api.downloads.onCreated.addListener(onDownload)
api.downloads.onDeterminingFilename?.addListener((item, suggest) => {
  if (taken.has(item.id)) return
  onDownload(item).then(
    () => taken.has(item.id) || suggest(),
    () => suggest(),
  )
  return true
})

function detectedMedia({ url, responseHeaders = [], statusCode }) {
  const target = webURL(url)
  if (!target || statusCode < 200 || statusCode >= 300) return false
  const headers = Object.fromEntries(responseHeaders.map(h => [h.name.toLowerCase(), h.value]))
  const type = (headers['content-type'] || '').split(';')[0].trim().toLowerCase()
  const path = target.pathname
  if (/\.(m3u8|mpd)$/i.test(path) || /^application\/(vnd\.apple\.mpegurl|x-mpegurl|dash\+xml)$/.test(type)) return true
  if (/\.(ts|m4s)$/i.test(path) || type === 'video/mp2t') return false
  const range = headers['content-range']?.match(/bytes (\d+)-(\d+)/i)
  const length = Number(headers['content-length'] ?? (range ? range[2] - range[1] + 1 : NaN))
  if ((statusCode === 206 || range) && length < 1048576) return false
  return /^(video|audio)\//.test(type) || /\.(mp4|webm)$/i.test(path)
}

async function forwardVideo(message, sender) {
  const tabPage = webURL(sender.url || sender.tab.url)
  const claimed = webURL(message.pageUrl)
  // The content script may point at the video's own page, but only on the same site.
  const page = claimed && tabPage && claimed.hostname === tabPage.hostname ? claimed : tabPage
  if (!page) return false
  const special = /(^|\.)(youtube\.com|youtube-nocookie\.com|youtu\.be|vimeo\.com|facebook\.com|instagram\.com|tiktok\.com|twitch\.tv|dailymotion\.com|x\.com|twitter\.com|bilibili\.com)$/i
  if (special.test(page.hostname) && page.pathname === '/') return false
  const target = special.test(page.hostname) ? page : webURL(message.src) || page
  const payload = await nativeMessage(target, { pageUrl: page.href })
  payload.site_video = true
  const result = await api.runtime.sendNativeMessage('app.fluxdown.desktop', payload)
  return decision(result) !== 'error'
}

// Serialize read-modify-write so a navigation also clears in-flight responses.
const mediaWrites = new Map()
function tabMedia(tabId, url, closed = false) {
  const key = 'media:' + tabId
  const task = (mediaWrites.get(tabId) || Promise.resolve()).then(async () => {
    const session = api.storage.session
    let list = []
    if (url) {
      list = [url, ...((await session.get(key))[key] || []).filter(item => item !== url)].slice(0, 30)
      await session.set({ [key]: list })
    } else await session.remove(key)
    if (!closed) await api.action.setBadgeText({ tabId, text: list.length ? String(list.length) : '' })
  }).catch(() => {}).finally(() => {
    if (mediaWrites.get(tabId) === task) mediaWrites.delete(tabId)
  })
  mediaWrites.set(tabId, task)
  return task
}

api.webRequest?.onHeadersReceived.addListener(details => {
  if (details.tabId >= 0 && detectedMedia(details)) tabMedia(details.tabId, details.url)
}, { urls: ['http://*/*', 'https://*/*'] }, ['responseHeaders'])
api.tabs?.onRemoved.addListener(id => tabMedia(id, null, true))
api.tabs?.onUpdated.addListener((id, change) => {
  if (change.status === 'loading' || change.url) tabMedia(id)
})
