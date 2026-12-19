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
  const unit = Math.min(4, Math.floor(Math.log2(bytes || 1) / 10))
  $('size').textContent = bytes
    ? (bytes / 1024 ** unit).toLocaleString(document.documentElement.lang, { maximumFractionDigits: 2 }) + ' ' + ['B','KB','MB','GB','TB'][unit]
    : (pending ? checking : unknown)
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

async function init() {
  info = await invoke('capture_info', { id })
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
  $('resume').textContent = checking
  $('name').focus()
  $('name').setSelectionRange(0, $('name').value.lastIndexOf('.') > 0 ? $('name').value.lastIndexOf('.') : $('name').value.length)
  try {
    const meta = await invoke('probe', { id })
    displaySize(meta.size || info.size)
    $('resume').textContent = meta.resume ? t('Có', 'Yes') : t('Không', 'No')
    if (meta.name && !info.suggested && $('name').value === info.name && !busy) {
      $('name').value = meta.name
      refresh()
    }
  } catch {
    displaySize(info.size)
    $('resume').textContent = unknown
  }
}

$('name').oninput = refresh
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
  busy = true
  form.querySelectorAll('button').forEach(button => button.disabled = true)
  try {
    await invoke('native_bridge', {
      op: approve ? 'approve' : action, source: info.url,
      name: $('name').value, dir: $('dir').value, mode: $('mode').value,
      queue: $('queue').value, paused: action === 'later', auto: $('auto').checked || null,
    })
  } catch (error) {
    busy = false
    setNotice(error, true)
    form.querySelectorAll('button').forEach(button => button.disabled = false)
  }
}
document.onkeydown = event => {
  if (event.isComposing || !['Escape', 'Enter'].includes(event.key)) return
  event.preventDefault()
  form.requestSubmit(form.querySelector(event.key === 'Escape' ? '[value=reject]' : '.primary'))
}
init().catch(error => setNotice(error, true))
