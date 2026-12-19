function fluxDownMediaURL(raw, base) {
  if (!raw?.trim() || !URL.canParse(raw, base)) return
  const url = new URL(raw, base)
  if (!/^https?:$/.test(url.protocol) || url.username || url.password) return
  url.hash = ''
  if (url.href.length <= 4096) return url
}

function fluxDownVariants(text, base) {
  const tracks = new Map()
  function add(raw, audio, quality, bitrate, playlist = false) {
    const url = fluxDownMediaURL(raw, base)
    if (!url || tracks.has(url.href) || tracks.size >= 128) return
    const rate = Number(bitrate)
    const label = [quality, rate > 0 ? Math.round(rate / 1000) + ' kb/s' : ''].filter(Boolean).join(' · ')
    tracks.set(url.href, { url, audio, label, playlist })
  }
  if (text.trimStart().startsWith('#EXTM3U')) {
    let stream, videoIndex = 0, audioIndex = 0
    const groups = new Map()
    for (const line of text.split(/\r?\n/).map((s) => s.trim())) {
      if (line.startsWith('#EXT-X-KEY:') || line.startsWith('#EXT-X-SESSION-KEY:')) {
        if (!line.includes('METHOD=NONE')) return null
      }
      if (line.startsWith('#EXT-X-MEDIA:') || line.startsWith('#EXT-X-STREAM-INF:')) {
        const attrs = {}
        for (const [, key, quoted, bare] of line.matchAll(/(?:[:,])([A-Z0-9-]+)=(?:"([^"]*)"|([^,]*))/g))
          attrs[key] = quoted ?? bare
        if (line.startsWith('#EXT-X-STREAM-INF:')) stream = attrs
        else if (attrs.TYPE === 'AUDIO' && attrs.URI) {
          if (!groups.has(attrs['GROUP-ID']) || attrs.DEFAULT === 'YES') groups.set(attrs['GROUP-ID'], audioIndex)
          audioIndex++
          add(attrs.URI, true, attrs.NAME || attrs.LANGUAGE, 0, true)
        }
      } else if (stream && line && !line.startsWith('#')) {
        const height = stream.RESOLUTION?.split('x')[1]
        const audio = !height && /^(?:mp4a|opus|ac-3|ec-3)/i.test(stream.CODECS || '') && !stream.CODECS.includes(',')
        add(line, audio, height ? height + 'p' : stream.NAME, stream.BANDWIDTH, true)
        if (!audio) {
          const track = tracks.get(fluxDownMediaURL(line, base)?.href)
          if (track && stream.AUDIO) {
            track.stream_video_id = videoIndex
            track.group = stream.AUDIO
          }
          videoIndex++
        }
        stream = null
      }
    }
    for (const track of tracks.values()) {
      if (track.group) {
        track.url = base
        track.stream_audio_id = groups.get(track.group)
      }
    }
  } else {
    if (/<!DOCTYPE/i.test(text)) throw Error()
    const xml = new DOMParser().parseFromString(text, 'application/xml')
    if (xml.documentElement.localName !== 'MPD') throw Error()
    if (xml.getElementsByTagNameNS('*', 'ContentProtection').length) return null
    // FFmpeg indexes streams by media type, not by the MPD's arbitrary @id.
    const representations = xml.getElementsByTagNameNS('*', 'Representation')
    if (representations.length > 512) throw Error()
    const indices = { video: 0, audio: 0 }
    let bestAudio
    for (const rep of representations) {
      const attr = (key) => rep.getAttribute(key) || rep.parentElement.getAttribute(key)
      const kind = (attr('contentType') || attr('mimeType') || '').split('/')[0]
      if (kind !== 'video' && kind !== 'audio') continue
      const audio = kind === 'audio'
      const index = indices[kind]++
      const width = attr('width'), height = attr('height')
      const resolution = width && height ? width + '×' + height : height && height + 'p'
      const bandwidth = Number(attr('bandwidth')) || 0
      const codec = attr('codecs')
      const label = [resolution || attr('lang'), bandwidth && Math.round(bandwidth / 1000) + ' kb/s', codec]
        .filter(Boolean).join(' · ')
      const track = { url: base, audio, label, playlist: true, bandwidth, codec, resolution }
      track[audio ? 'stream_audio_id' : 'stream_video_id'] = index
      if (audio && (!bestAudio || bandwidth > bestAudio.bandwidth)) bestAudio = track
      tracks.set(kind + index, track)
    }
    for (const track of tracks.values()) {
      if (!track.audio && bestAudio) track.stream_audio_id = bestAudio.stream_audio_id
    }
  }
  return [...tracks.values()]
}

async function fluxDownManifest(url) {
  const response = await fetch(url, {
    credentials: 'include', redirect: 'error', referrerPolicy: 'strict-origin-when-cross-origin', signal: AbortSignal.timeout(6000),
  })
  if (!response.ok || !response.body) throw Error()
  const reader = response.body.getReader()
  const decoder = new TextDecoder()
  let text = '', size = 0
  while (true) {
    const { value, done } = await reader.read()
    if (done) return fluxDownVariants(text + decoder.decode(), url)
    size += value.length
    if (size > 1024 * 1024) {
      await reader.cancel()
      throw Error()
    }
    text += decoder.decode(value, { stream: true })
  }
}

async function fluxDownPanel() {
  const api = globalThis.browser || chrome
  if (api.extension.inIncognitoContext || globalThis.fluxDownMounted) return
  globalThis.fluxDownMounted = true
  const { lang } = await api.storage.local.get('lang')
  const vi = (lang || api.i18n.getUILanguage()).startsWith('vi')
  const t = (a, b) => vi ? a : b
  const host = document.createElement('div')
  const root = host.attachShadow({ mode: 'closed' })
  function make(tag, parent, text) {
    const el = document.createElement(tag)
    parent.append(el)
    if (text) el.textContent = text
    return el
  }
  make('style', root, `
    :host{all:initial!important;position:fixed!important;inset:auto 16px 16px auto!important;
      z-index:2147483647!important;color-scheme:light dark!important;font:14px/1.45 "Segoe UI",system-ui,sans-serif!important;
      color:light-dark(#15283a,#edf5fa)!important}
    section{padding:12px;width:min(322px,100vw - 60px);max-height:calc(100vh - 112px);overflow:auto;
      background:light-dark(white,#19232e);border:1px solid light-dark(#dfe7ec,#303f4d);
      box-shadow:0 10px 32px #00162340;border-radius:14px;margin-bottom:8px}
    div{display:flex;gap:8px;justify-content:flex-end;align-items:center}
    button,select{cursor:pointer;font:inherit;border-radius:9px;border:1px solid light-dark(#dfe7ec,#415569);
      color:inherit;background:light-dark(#fff,#19232e);min-height:42px;padding:8px 12px}
    button{font-weight:600}
    button:hover,select:hover{background:light-dark(#dcf5ee,#153d3a)}
    button.primary{background:#087568;color:white;border:none;box-shadow:0 2px 8px #00162330}
    button.primary:hover{background:#065e54}
    button:disabled{opacity:.55;cursor:default}
    :focus-visible{outline:3px solid #14a69a;outline-offset:2px}
    select{width:100%;display:block;margin:4px 0 10px}
    label{font-weight:600}
    p{font-size:13px;margin:10px 0 0;color:light-dark(#465d65,#b4c8cc);overflow-wrap:anywhere}
  `)
  const panel = make('section', root)
  panel.id = 'panel'
  panel.hidden = true
  const source = make('select', make('label', panel, t('Nguồn phát', 'Media source')))
  const qualityLabel = make('label', panel, t('Chất lượng / Âm thanh', 'Quality / Audio'))
  const quality = make('select', qualityLabel)
  const actions = make('div', panel)
  const inspect = make('button', actions, t('Đọc chất lượng', 'List tracks'))
  const send = make('button', actions, t('Gửi để duyệt', 'Send for approval'))
  send.className = 'primary'
  const status = make('p', panel)
  status.setAttribute('role', 'status')
  const bar = make('div', root)
  const toggle = make('button', bar, '↓ S Download Manager')
  toggle.className = 'primary'
  toggle.setAttribute('aria-expanded', 'false')
  toggle.setAttribute('aria-controls', panel.id)
  const close = make('button', bar, '×')
  close.setAttribute('aria-label', t('Ẩn trên trang này', 'Dismiss on this page'))

  const video = 'Video', audio = t('Âm thanh', 'Audio')
  let sources, tracks
  const blocked = new WeakSet()
  function collect() {
    const list = new Map()
    function add(raw, label, type = '') {
      const url = fluxDownMediaURL(raw)
      if (!url || list.has(url.href) || list.size >= 80) return
      const hls = /\.m3u8$/i.test(url.pathname) || /mpegurl/i.test(type)
      const dash = /\.mpd$/i.test(url.pathname) || /dash\+xml/i.test(type)
      const format = hls ? 'HLS' : dash ? 'DASH' : label
      if (!format) return
      const file = url.pathname.split('/').pop()
      list.set(url.href, { url, playlist: hls || dash, label: `${format} · ${url.host}/${file}` })
    }
    let protectedMedia = false
    for (const element of document.querySelectorAll('video,audio')) {
      if (element.mediaKeys || blocked.has(element)) {
        protectedMedia = true
        continue
      }
      const kind = element.localName === 'audio' ? audio : video
      const height = element.videoHeight
      for (const child of element.querySelectorAll('source[src]')) {
        const quality = child.getAttribute('label') || child.getAttribute('size')
        add(child.src, quality ? `${kind} ${quality}` : kind, child.type)
      }
      add(element.currentSrc || element.src, height ? `${kind} ${height}p` : kind)
    }
    if (!protectedMedia) {
      for (const entry of performance.getEntriesByType('resource').reverse())
        add(entry.name, '', entry.contentType)
    }
    return [...list.values()]
  }
  function reset() {
    tracks = []
    qualityLabel.hidden = true
    inspect.hidden = !sources[source.selectedIndex]?.playlist
    inspect.disabled = false
    send.disabled = !sources.length
    status.textContent = sources.length
      ? t('Chế độ native gửi cả cookie và trang giới thiệu.', 'Native mode also sends cookies and referrer.')
      : t('Không thấy nguồn công khai. Thử phát rồi mở lại.', 'No public source. Play media and reopen.')
  }
  source.onchange = reset
  inspect.onclick = async (event) => {
    if (!event.isTrusted) return
    const selected = sources[source.selectedIndex]
    if (!selected) return
    inspect.disabled = send.disabled = true
    status.textContent = t('Đang đọc…', 'Reading…')
    try {
      const found = await fluxDownManifest(selected.url)
      if (selected !== sources[source.selectedIndex]) return
      if (!found) {
        status.textContent = t('Không hỗ trợ nội dung mã hóa.', 'Encrypted media is not supported.')
        return
      }
      tracks = found
      quality.replaceChildren(new Option(t('Tự động', 'Automatic')))
      for (const track of tracks)
        quality.add(new Option([track.audio ? audio : video, track.label || track.url.pathname.split('/').pop()].join(' · ')))
      qualityLabel.hidden = !tracks.length
      status.textContent = tracks.length
        ? t('Chọn video để ghép tiếng nếu có hoặc chỉ tải âm thanh.', 'Choose video with available audio or download audio only.')
        : t('Không có luồng riêng. Dùng nguồn gốc.', 'No standalone tracks. Using original source.')
    } catch {
      if (selected !== sources[source.selectedIndex]) return
      status.textContent = t('Không đọc được danh sách. Có thể gửi URL gốc.', 'Cannot read playlist. You can send the original URL.')
      inspect.disabled = false
    }
    send.disabled = false
  }
  send.onclick = async (event) => {
    if (!event.isTrusted) return
    const track = tracks[quality.selectedIndex - 1] || sources[source.selectedIndex]
    if (!track) return
    send.disabled = true
    status.textContent = t('Đang gửi…', 'Sending…')
    try {
      const reply = await api.runtime.sendMessage({ op: 'media', url: track.url.href, stream: track.playlist,
        stream_video_id: track.stream_video_id, stream_audio_id: track.stream_audio_id })
      if (!reply?.ok) throw Error()
      status.textContent = t('Đã gửi. Hãy duyệt trong S Download Manager.', 'Sent. Review in S Download Manager.')
    } catch {
      status.textContent = t('Chưa gửi được. Kiểm tra kết nối trong tiện ích.', 'Not sent. Check the extension connection.')
    }
    send.disabled = false
  }
  function collapse() {
    panel.hidden = true
    toggle.setAttribute('aria-expanded', 'false')
    toggle.focus()
  }
  toggle.onclick = () => {
    if (!panel.hidden) return collapse()
    sources = collect()
    source.replaceChildren(...sources.map((s) => new Option(s.label)))
    reset()
    panel.hidden = false
    toggle.setAttribute('aria-expanded', 'true')
    source.focus()
  }
  function escape(event) {
    if (event.key === 'Escape' && !panel.hidden) collapse()
  }
  document.addEventListener('keydown', escape)
  function encrypted(event) {
    blocked.add(event.target)
    if (!panel.hidden) collapse()
  }
  document.addEventListener('encrypted', encrypted, true)
  const observer = new MutationObserver((records) => {
    if (records.some((r) => r.addedNodes.length)) mount()
  })
  function mount() {
    if (document.querySelector('video,audio')) {
      observer.disconnect()
      document.documentElement.append(host)
    }
  }
  observer.observe(document.documentElement, { subtree: true, childList: true })
  mount()
  function disable() {
    observer.disconnect()
    host.remove()
    document.removeEventListener('keydown', escape)
    document.removeEventListener('encrypted', encrypted, true)
    api.runtime.onMessage.removeListener(message)
    globalThis.fluxDownMounted = false
  }
  function message(m) {
    if (m?.op === 'media-disable') disable()
  }
  api.runtime.onMessage.addListener(message)
  close.onclick = disable
}

if (typeof document !== 'undefined') fluxDownPanel()
