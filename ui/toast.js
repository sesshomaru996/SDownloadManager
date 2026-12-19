const { invoke } = window.__TAURI__.core
const $ = id => document.getElementById(id)
const en = localStorage.lang === 'en'
const t = (vi, english) => en ? english : vi
document.documentElement.lang = en ? 'en' : 'vi'
document.documentElement.classList.toggle('dark', localStorage.theme === 'dark')
const id = Number(new URLSearchParams(location.search).get('id'))

let remaining = 8000, started, timer, busy = false
function pause() {
  if (!timer) return
  clearTimeout(timer)
  timer = null
  remaining -= performance.now() - started
}
function resume() {
  if (timer || busy || document.body.matches(':hover')) return
  started = performance.now()
  timer = setTimeout(() => act('close'), remaining)
}
document.body.addEventListener('mouseenter', pause)
document.body.addEventListener('mouseleave', resume)

async function act(action) {
  if (busy) return
  busy = true
  pause()
  try {
    await invoke('toast_action', { id, action })
  } catch (error) {
    $('detail').textContent = $('detail').title = String(error)
    busy = false
    remaining = 8000
    resume()
  }
}

function size(bytes) {
  const units = ['B', 'KB', 'MB', 'GB', 'TB']
  let i = 0
  while (bytes >= 1024 && i < units.length - 1) {
    bytes /= 1024
    i++
  }
  return Number(bytes.toFixed(2)) + ' ' + units[i]
}

$('close').textContent = t('Đóng', 'Close')
$('open').textContent = t('Mở tệp', 'Open file')
$('folder').textContent = t('Mở thư mục', 'Open folder')
$('retry').textContent = t('Thử lại', 'Retry')
document.querySelectorAll('button').forEach(button => {
  button.onclick = () => act(button.id)
})
invoke('toast_info', { id }).then(info => {
  const failed = info.kind === 'error'
  document.body.classList.toggle('error', failed)
  $('icon').textContent = failed ? '!' : '✓'
  $('title').textContent = failed ? t('Tải thất bại', 'Download failed') : t('Đã tải xong', 'Download complete')
  $('name').textContent = $('name').title = info.name
  $('detail').textContent = $('detail').title = failed ? info.message : size(info.size)
  $('open').hidden = $('folder').hidden = failed
  $('retry').hidden = !failed
  resume()
}, () => act('close'))
