const { invoke } = window.__TAURI__.core
const $ = id => document.getElementById(id)
const en = localStorage.lang === 'en'
const t = (vi, english) => en ? english : vi
document.documentElement.lang = en ? 'en' : 'vi'
document.documentElement.classList.toggle('dark', localStorage.theme === 'dark')
if (en) {
  document.querySelectorAll('[data-en]').forEach(el => el.textContent = el.dataset.en)
  document.querySelectorAll('[data-en-aria]').forEach(el => el.setAttribute('aria-label', el.dataset.enAria))
}

const form = document.querySelector('form')
const id = new URLSearchParams(location.search).get('id')
const checking = t('Đang kiểm tra…', 'Checking…')
const unknown = t('Không rõ', 'Unknown')
const copyLabel = t('Sao chép URL', 'Copy URL')
const copiedLabel = t('Đã chép', 'Copied')
let info, busy = false, customDir = false, revision = 0, copyTimer

$('copy').title = copyLabel
$('copy').setAttribute('aria-label', copyLabel)

function setNotice(msg, isError = false) {
  $('notice').classList.toggle('error', isError)
  $('notice').textContent = msg
}

function displaySize(bytes, pending = false) {
  const size = $('size')
  if (bytes == null || bytes < 0) {
    size.textContent = pending ? checking : t('Chưa xác định', 'Unknown')
    size.title = ''
    return
  }
  const lang = document.documentElement.lang
  const unit = Math.min(4, Math.floor(Math.log2(bytes || 1) / 10))
  size.textContent = (bytes / 1024 ** unit).toLocaleString(lang, { maximumFractionDigits: 2 }) + ' ' + ['B','KB','MB','GB','TB'][unit]
  size.title = bytes.toLocaleString(lang) + ' B'
}

function showDestination(result) {
  if (!customDir) {
    $('dir').value = result.dir
    $('folders').replaceChildren(new Option(result.suggestion))
  }
  setNotice(
    result.duplicate
      ? t('Tên tệp đã tồn tại. Sẽ tự động đổi tên.', 'File already exists. It will be renamed automatically.')
      : '',
    false,
  )
  $('type').textContent = $('name').value.match(/\.([a-z0-9]{1,5})$/i)?.[1].toUpperCase() || '↓'
}

async function refresh() {
  const current = ++revision
  try {
    const result = await invoke('capture_info', { id, name: $('name').value, dir: customDir ? $('dir').value : null })
    if (revision === current && !busy) showDestination(result)
  } catch (error) {
    if (revision === current) setNotice(error, true)
  }
}

function videoOptions({ formats, ffmpeg = true }) {
  // yt-dlp lists formats from worst to best.
  const sorted = [...formats].reverse()
  const audio = sorted.filter(f => f.has_audio && !f.has_video)
  const choices = []
  function add(f, track) {
    const mp4 = /^(avc|h264|hev|hvc|av01)/i.test(f.vcodec) && /^(mp4a|aac)/i.test(track?.acodec)
    const ext = track ? (mp4 ? 'mp4' : 'mkv') : f.ext
    const size = track ? (f.size && track.size ? f.size + track.size : 0) : f.size
    const resolution = f.height ? f.height + 'p' + (f.fps > 30 ? Math.round(f.fps) : '') : f.resolution || 'Video'
    const sound = track ? t('có tiếng (ghép)', 'with audio (merged)') :
      f.has_audio ? (f.acodec ? t('có tiếng', 'with audio') : t('chưa rõ tiếng', 'audio unknown')) : t('chỉ hình', 'video only')
    const text = [f.has_video ? resolution : t('Chỉ âm thanh', 'Audio only'), ext.toUpperCase(),
      size && '~' + (size / 1048576).toFixed(1) + ' MB', f.has_video ? sound : f.tbr && Math.round(f.tbr) + ' kb/s']
    choices.push({ id: track ? f.id + '+' + track.id : f.id, ext, size, text: text.filter(Boolean).join(' · '),
      combined: !!(f.has_video && (f.has_audio || track)) })
  }
  for (const f of sorted) {
    if (ffmpeg && audio.length && f.has_video && !f.has_audio) {
      add(f, (f.ext === 'mp4' && audio.find(a => a.ext === 'm4a')) || audio[0])
    }
    add(f)
  }
  const best = choices.find(c => c.combined)
  if (best) best.text = t('Tốt nhất', 'Best') + ' · ' + best.text
  return choices.sort((a, b) => Number(b.combined) - Number(a.combined))
}

let videoRevision = 0
async function analyze(install = false) {
  const current = ++videoRevision
  const status = $('videoStatus')
  $('video').hidden = false
  $('qualities').hidden = $('install').hidden = true
  $('quality').replaceChildren()
  form.querySelectorAll('[value=now], [value=later]').forEach(button => button.disabled = true)
  status.classList.add('loading')
  const downloading = t('Đang tải yt-dlp', 'Downloading yt-dlp')
  const probing = t('Đang phân tích video…', 'Analyzing video…')
  status.textContent = install ? downloading : probing
  try {
    if (install) {
      const progress = new window.__TAURI__.core.Channel()
      progress.onmessage = percent => { status.textContent = downloading + ' · ' + percent + '%' }
      await invoke('install_ytdlp', { progress })
      status.textContent = probing
    }
    const data = await invoke('probe_video', { id, url: info.url })
    if (current !== videoRevision) return
    const choices = videoOptions(data)
    const title = data.title || info.name
    const seconds = Math.floor(data.duration || 0)
    const duration = seconds ? Math.floor(seconds / 60) + ':' + String(seconds % 60).padStart(2, '0') + ' · ' : ''
    $('videoTitle').textContent = $('videoTitle').title = duration + title
    $('qualities').hidden = false
    form.querySelectorAll('[value=now], [value=later]').forEach(button => button.disabled = false)
    status.textContent = data.ffmpeg === false && data.formats.some(f => !f.has_audio)
      ? t('Cần FFmpeg để ghép hình và tiếng.', 'FFmpeg is required to merge video and audio.') : ''
    for (const c of choices) $('quality').add(new Option(c.text, c.id))
    $('name').value = title.replace(/[\x00-\x1f<>:"/\\|?*]/g, '_').slice(0, 180).replace(/[. ]+$/, '') || 'Video'
    let suffix = ''
    $('quality').onchange = () => {
      const choice = choices[$('quality').selectedIndex]
      const name = $('name').value
      const stem = suffix && name.endsWith(suffix) ? name.slice(0, -suffix.length) : name
      suffix = '.' + choice.ext
      $('name').value = stem + suffix
      $('name').dataset.suffix = suffix
      $('name').setCustomValidity('')
      displaySize(choice.size || null)
      refresh()
    }
    $('quality').onchange()
  } catch (error) {
    if (current !== videoRevision) return
    $('install').hidden = !install && !String(error).includes('YTDLP_MISSING')
    status.textContent = $('install').hidden || install ? String(error) : t('Chưa có yt-dlp. Tải từ GitHub để phân tích video.', 'Install yt-dlp from GitHub to analyze video.')
  } finally {
    if (current === videoRevision) status.classList.remove('loading')
  }
}

$('install').onclick = () => analyze(true)
$('mode').onchange = () => {
  $('name').setCustomValidity('')
  if ($('mode').value === 'ytdlp') return analyze()
  form.querySelectorAll('[value=now], [value=later]').forEach(button => button.disabled = false)
  videoRevision++
  $('video').hidden = true
  $('name').value = info.name
  displaySize(info.size)
  refresh()
}

async function init() {
  info = await invoke('capture_info', { id })
  // Browser downloads use zero for unknown size; an explicit HTTP length of zero is valid.
  if (!info.size) info.size = null
  for (const key of ['url', 'referrer']) $(key).textContent = $(key).title = info[key]
  $('origin').hidden = !info.referrer
  $('mime').textContent = $('mime').title = info.mime || ''
  $('mime').hidden = $('mimeSep').hidden = !info.mime
  $('type').title = info.mime
  $('name').value = info.name
  $('mode').value = info.private && info.mode === 'stream' ? 'adaptive' : info.mode
  if (info.private) {
    for (const option of $('mode').options) option.disabled = ['multi', 'stream', 'torrent'].includes(option.value)
  }
  for (const queue of new Set(info.queues)) {
    // The default queue is already the first entry; blank names would render as empty rows.
    if (queue.trim() && queue !== $('queue').options[0].textContent) $('queue').add(new Option(queue, queue))
  }
  showDestination(info)
  displaySize(info.size, true)
  $('mode').disabled = !!info.site_video
  if (info.site_video || info.mode === 'ytdlp') {
    $('mode').value = 'ytdlp'
    $('resume').textContent = unknown
    document.querySelector('.option').hidden = true
    if (info.referrer === info.url) $('origin').hidden = true
    displaySize(info.size)
    return analyze()
  }
  $('resume').textContent = checking
  $('name').focus()
  $('name').setSelectionRange(0, $('name').value.lastIndexOf('.') > 0 ? $('name').value.lastIndexOf('.') : $('name').value.length)
  try {
    const meta = await invoke('probe', { id })
    if ($('mode').value === 'ytdlp') return
    displaySize(info.size ?? meta.size)
    $('resume').textContent = meta.resume ? t('Có', 'Yes') : t('Không', 'No')
    if (meta.name && !info.suggested && $('name').value === info.name && !busy) {
      $('name').value = meta.name
      refresh()
    }
  } catch {
    if ($('mode').value === 'ytdlp') return
    displaySize(info.size)
    $('resume').textContent = unknown
  }
}

$('name').oninput = () => { $('name').setCustomValidity(''); refresh() }
$('dir').oninput = () => { customDir = true; refresh() }
$('browse').onclick = async () => {
  const [folder] = await invoke('pick', { kind: 'folder' })
  if (folder) {
    $('dir').value = folder
    $('dir').oninput()
  }
}
$('copy').onclick = async () => {
  try {
    await navigator.clipboard.writeText(info.url)
  } catch {
    window.getSelection().selectAllChildren($('url'))
    document.execCommand('copy')
  }
  $('copy').classList.add('copied')
  $('copy').title = copiedLabel
  $('copy').setAttribute('aria-label', copiedLabel)
  clearTimeout(copyTimer)
  copyTimer = setTimeout(() => {
    $('copy').classList.remove('copied')
    $('copy').title = copyLabel
    $('copy').setAttribute('aria-label', copyLabel)
  }, 1500)
}
form.onsubmit = async event => {
  event.preventDefault()
  if (!info || busy) return
  const action = event.submitter?.value || 'now'
  const approve = action === 'now' || action === 'later'
  const video = $('mode').value === 'ytdlp'
  if (approve && video && !$('quality').value) return
  if (approve && video && !$('name').value.endsWith($('name').dataset.suffix)) {
    $('name').setCustomValidity(t('Giữ phần mở rộng ', 'Keep the file extension ') + $('name').dataset.suffix)
    $('name').reportValidity()
    return
  }
  busy = true
  form.querySelectorAll('button').forEach(button => button.disabled = true)
  try {
    await invoke('native_bridge', {
      op: approve ? 'approve' : action, source: info.url,
      name: $('name').value, dir: $('dir').value, mode: $('mode').value,
      ytdlpFormat: video ? $('quality').value : null,
      queue: $('queue').value, paused: action === 'later', auto: $('auto').checked || null,
    })
  } catch (error) {
    busy = false
    setNotice(error, true)
    form.querySelectorAll('button').forEach(button => button.disabled = false)
  }
}
document.onkeydown = event => {
  if (event.key === 'Enter' && event.target.matches('button, select')) return
  if (event.isComposing || !['Escape', 'Enter'].includes(event.key)) return
  event.preventDefault()
  form.requestSubmit(form.querySelector(event.key === 'Escape' ? '[value=reject]' : '.primary'))
}
init().catch(error => setNotice(error, true))
