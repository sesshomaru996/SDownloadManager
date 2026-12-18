const api = globalThis.browser || chrome
const defaults = {
  types: 'zip, rar, 7z, iso, exe, msi, apk, mp4, mkv, webm, mp3, flac, torrent',
  excluded: '',
}

function webURL(raw) {
  if (!raw || !URL.canParse(raw)) return
  const u = new URL(raw)
  if (!/^https?:$/.test(u.protocol) || u.username || u.password) return
  u.hash = ''
  if (u.href.length <= 4096) return u
}

function matchesDownload(item, rules) {
  if (!rules.auto || item.incognito || item.byExtensionId || item.state !== 'in_progress' || item.paused)
    return false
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
  const filename = (item.filename || target.pathname).toLowerCase()
  return !rules.types.length || rules.types.some((type) => filename.endsWith('.' + type))
}

async function savedRules() {
  const { rules } = await api.storage.session.get('rules')
  return rules || (await api.storage.local.get('rules')).rules
}

async function request(endpoint, url, stream = false) {
  const target = webURL(url)
  if (url !== undefined && !target) throw Error('HTTP(S) only')
  if (endpoint === 'native') {
    const message = target ? { url: target.href, stream } : { ping: true }
    const reply = await api.runtime.sendNativeMessage('app.fluxdown.desktop', message)
    if (!reply?.ok) throw Error('S Download Manager inbox')
    return reply.types
  }
  if (stream && !/\.(m3u8|mpd)$/i.test(target?.pathname)) throw Error('Use native mode')
  if (!/^http:\/\/127\.0\.0\.1:\d{1,5}\/[a-f0-9]{48}\/$/.test(endpoint) || !URL.canParse(endpoint))
    throw Error('S Download Manager URL')
  const options = { redirect: 'error', credentials: 'omit', signal: AbortSignal.timeout(5000) }
  if (url !== undefined) {
    options.method = 'POST'
    options.body = new URLSearchParams({ url: target.href })
  }
  const r = await fetch(endpoint, options)
  if (r.status !== (url === undefined ? 200 : 202)) throw Error('HTTP ' + r.status)
}
