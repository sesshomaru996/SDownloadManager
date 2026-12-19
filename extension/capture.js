const api = globalThis.browser || chrome
const defaults = {
  auto: true,
  endpoint: 'native',
  types: 'zip rar 7z tar gz bz2 xz iso img exe msi msix apk dmg deb rpm mp4 mkv webm avi mov wmv flv m4v mp3 flac wav aac m4a ogg opus pdf epub torrent'.split(' '),
  excluded: [],
  min_size: 0,
}

function webURL(raw) {
  if (!raw || !URL.canParse(raw)) return
  const u = new URL(raw)
  if (!/^https?:$/.test(u.protocol) || u.username || u.password) return
  u.hash = ''
  if (u.href.length <= 4096) return u
}

function downloadSize(item) {
  return item.totalBytes > 0 ? item.totalBytes : item.fileSize > 0 ? item.fileSize : 0
}

function basename(item, target) {
  if (item.filename) return item.filename.split(/[\\/]/).pop()
  const name = target.pathname.split('/').pop()
  try {
    return decodeURIComponent(name).split(/[\\/]/).pop()
  } catch {
    return name
  }
}

function matchesDownload(item, rules) {
  if (!rules.auto || item.incognito || item.byExtensionId || item.state !== 'in_progress' || item.paused)
    return false
  const size = downloadSize(item)
  if (size && size < rules.min_size) return false
  const source = webURL(item.url)
  const target = webURL(item.finalUrl || item.url)
  if (!source || !target) return false
  const hosts = [source, target, webURL(item.referrer)].filter(Boolean)
  for (const domain of rules.excluded) {
    if (
      hosts.some(({ hostname }) => {
        const host = hostname.replace(/\.$/, '')
        return host === domain || host.endsWith('.' + domain)
      })
    )
      return false
  }
  const filename = basename(item, target).toLowerCase()
  return !rules.types.length || rules.types.some((type) => filename.endsWith('.' + type))
}

async function savedRules() {
  const { rules } = await api.storage.session.get('rules')
  return rules ?? (await api.storage.local.get('rules')).rules ?? defaults
}

function decision(reply) {
  if (reply?.ok !== true) return 'error'
  return reply.bypass ? 'bypass' : 'cancel'
}

function buildHeaders(cookies, referrer, ua) {
  const cookie = cookies.map(({ name, value }) => name + '=' + value).join('; ')
  const lines = [cookie && 'Cookie: ' + cookie, referrer && 'Referer: ' + referrer, ua && 'User-Agent: ' + ua]
  const headers = lines.filter((line) => line && !/[\r\n\0]/.test(line)).join('\n')
  if (headers.length > 32768) throw Error('Headers too large')
  return headers
}

async function nativeMessage(target, { item, stream, pageUrl, stream_video_id, stream_audio_id }) {
  const url = target.href
  const page = webURL(item?.referrer || pageUrl)
  const referrer = page?.href
  let cookies = []
  try {
    cookies = await api.cookies.getAll({ url })
    if (page) {
      const partition = await api.cookies.getAll({ url, partitionKey: { topLevelSite: page.origin } })
      cookies = cookies.concat(partition.filter((cookie) => cookie.partitionKey))
    }
  } catch {
    // Partition keys or cookie access may be unavailable.
  }
  const headers = buildHeaders(cookies, referrer, navigator.userAgent)
  const message = { url, stream: !!stream, capture: !!item, referrer, headers }
  if (stream) {
    if (stream_video_id != null) message.stream_video_id = stream_video_id
    if (stream_audio_id != null) message.stream_audio_id = stream_audio_id
  }
  if (item) {
    message.filename = basename(item, target).replace(/[\x00-\x1f]/g, '').slice(0, 255)
    message.size = downloadSize(item)
    message.mime = item.mime?.slice(0, 255)
  }
  if (new TextEncoder().encode(JSON.stringify(message)).length > 65536) throw Error('Message too large')
  return message
}

async function request(endpoint, url, metadata = {}) {
  const target = webURL(url)
  if (url !== undefined && !target) throw Error('HTTP(S) only')
  if (endpoint === 'native') {
    const message = target ? await nativeMessage(target, metadata) : { ping: true }
    const reply = await api.runtime.sendNativeMessage('app.fluxdown.desktop', message)
    if (decision(reply) === 'error') throw Error('S Download Manager inbox')
    return reply
  }
  if (metadata.stream && (metadata.stream_video_id != null || metadata.stream_audio_id != null || !/\.(m3u8|mpd)$/i.test(target?.pathname))) throw Error('Use native mode')
  if (!/^http:\/\/127\.0\.0\.1:\d{1,5}\/[a-f0-9]{48}\/$/.test(endpoint) || !URL.canParse(endpoint))
    throw Error('S Download Manager URL')
  const options = { redirect: 'error', credentials: 'omit', signal: AbortSignal.timeout(5000) }
  if (url !== undefined) {
    options.method = 'POST'
    options.body = new URLSearchParams({ url: target.href })
  }
  const r = await fetch(endpoint, options)
  if (r.status !== (url === undefined ? 200 : 202)) throw Error('HTTP ' + r.status)
  return { ok: true, bypass: false }
}
