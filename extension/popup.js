const $ = (s) => document.querySelector(s)
const en = (localStorage.lang || navigator.language).startsWith('en')
const t = (vi, english) => (en ? english : vi)
const labels = {
  all: t('Tất cả', 'All types'),
  stream: 'HLS / DASH',
  media: t('Video / Âm thanh', 'Video / Audio'),
  torrent: 'Torrent / Magnet',
  link: t('Liên kết khác', 'Other links'),
}
const search = $('#query'),
  filter = $('#filter'),
  list = $('main')
const all = $('#all'),
  copy = $('#copy'),
  scan = $('#scan'),
  statusText = $('[role=status]')
const selected = new Set()
const send = $('#send')
const form = $('#connection')
const settings = $('#settings')
const auto = $('#auto')
const panel = $('#mediaPanel')
const matches = ['http://*/*', 'https://*/*']
const ids = ['fluxdown-media']
const retry = $('#retry')
const health = $('#health')
retry.textContent = t('Kiểm tra lại', 'Retry')
async function checkConnection() {
  retry.disabled = true
  const bar = health.parentElement
  bar.dataset.state = 'checking'
  health.textContent = t('Đang kiểm tra…', 'Checking…')
  let timer
  try {
    await Promise.race([
      request('native'),
      new Promise((_, reject) => {
        timer = setTimeout(() => reject(Error('Timeout')), 5000)
      }),
    ])
    bar.dataset.state = 'connected'
    health.textContent = t('Đã kết nối với S Download Manager', 'Connected to S Download Manager')
  } catch (e) {
    const missing = /not found|no such native application|not registered|forbidden|not installed/i.test(e.message)
    bar.dataset.state = missing ? 'missing' : 'timeout'
    health.textContent = missing
      ? t('Chưa kết nối: app chưa cài/đăng ký native host. Mở app một lần để tự đăng ký.',
          'Not connected: app not installed or native host not registered. Open the app once to register it.')
      : t('App không phản hồi', 'App not responding')
  } finally {
    clearTimeout(timer)
    retry.disabled = false
  }
}
retry.onclick = checkConnection
checkConnection()
$('#mediaLabel').textContent = t('Hiện nút tải trên video', 'Show download controls on videos')
$('#mediaHint').textContent = t(
  'Cần quyền đọc trang HTTP(S). Tải lại trang video sau khi bật.',
  'Requires HTTP(S) site access. Reload video pages after enabling.',
)
async function setPanel(enabled) {
  const current = await api.scripting.getRegisteredContentScripts({ ids })
  if (enabled && !current.length)
    await api.scripting.registerContentScripts([{ id: ids[0], matches, js: ['media.js'], runAt: 'document_idle' }])
  if (!enabled && current.length) {
    await api.scripting.unregisterContentScripts({ ids })
    for (const tab of await api.tabs.query({}))
      api.tabs.sendMessage(tab.id, { op: 'media-disable' }).catch(() => {})
  }
}
$('#autoLabel').textContent = t('Tự động bắt tải', 'Automatically capture downloads')
$('#typesLabel').textContent = t('Đuôi tệp · để trống để nhận tất cả', 'File extensions · blank for all')
$('#excludedLabel').textContent = t('Bỏ qua tên miền và miền con', 'Skip domains and subdomains')
$('#minimumLabel').textContent = t('Bỏ qua tệp nhỏ hơn (KB)', 'Skip files smaller than (KB)')
$('#warning').textContent = t(
  'App nhận thì bản gốc bị hủy. Native gửi cả cookie, trang giới thiệu và User-Agent.',
  'Acceptance cancels the original. Native also sends cookies, referrer and User-Agent.',
)
const suspend = $('#suspend')
function showSuspension(until) {
  suspend.textContent = until > Date.now()
    ? t('Tiếp tục bắt tải', 'Resume capture')
    : t('Tạm dừng bắt tải 10 phút', 'Pause capture for 10 minutes')
  suspend.disabled = false
}
suspend.onclick = async () => {
  const { suspendedUntil } = await api.storage.session.get('suspendedUntil')
  const until = suspendedUntil > Date.now() ? 0 : Date.now() + 600000
  await api.storage.session.set({ suspendedUntil: until })
  showSuspension(until)
}
auto.onchange = () => {
  $('fieldset').hidden = !auto.checked
}
function showSetup(open) {
  form.hidden = !open
  $('#results').hidden = scan.disabled = open
  settings.setAttribute('aria-expanded', String(open))
  settings.textContent = open ? t('Quay lại', 'Back') : t('Cài đặt', 'Settings')
  statusText.textContent = ''
  if (open) panel.focus()
  else search.focus()
}
settings.onclick = () => showSetup(form.hidden)
const youtube = $('#youtube')
const ytEnabled = $('#ytEnabled')
const ytFilters = $('#ytFilters')
const ytDefaults = { enabled: false, blocked: ['vp8', 'vp9', 'av1'] }
$('#ytTitle').textContent = t('Lọc codec khi phát YouTube', 'YouTube playback filters')
$('#ytVideo').textContent = t('Chặn codec video', 'Block video codecs')
$('#ytAudio').textContent = t('Chặn codec âm thanh', 'Block audio codecs')
$('#ytFps').textContent = t('Chặn 60 FPS trở lên', 'Block 60 FPS and above')
$('#ytReset').textContent = t('Khôi phục mặc định', 'Reset defaults')
$('#ytHint').textContent = t(
  'Tải lại YouTube để áp dụng. Chỉ dùng H.264 có thể mất 1440p và 4K.',
  'Reload YouTube to apply. H.264 alone may remove 1440p and 4K.',
)
let ytSaved
function showYoutube({ enabled, blocked }) {
  ytEnabled.checked = enabled
  ytFilters.disabled = !enabled
  for (const input of ytFilters.querySelectorAll('input')) input.checked = blocked.includes(input.value)
}
async function saveYoutube() {
  const blocked = Array.from(ytFilters.querySelectorAll('input:checked'), input => input.value)
  if ((blocked.includes('opus') && blocked.includes('aac')) ||
      ['h264', 'vp8', 'vp9', 'av1'].every(codec => blocked.includes(codec))) {
    showYoutube(ytSaved)
    statusText.textContent = t('Giữ lại ít nhất một codec cho mỗi nhóm.', 'Allow at least one codec per group.')
    return
  }
  const next = { enabled: ytEnabled.checked, blocked }
  const focused = document.activeElement
  youtube.inert = true
  try {
    await api.storage.local.set({ youtube: next })
    ytSaved = next
    statusText.textContent = t('Đã lưu. Tải lại YouTube.', 'Saved. Reload YouTube.')
  } catch (error) {
    statusText.textContent = error.message
  } finally {
    showYoutube(ytSaved)
    youtube.inert = false
    if (youtube.contains(focused)) focused.focus()
  }
}
youtube.onchange = event => {
  event.stopPropagation()
  saveYoutube()
}
$('#ytReset').onclick = () => {
  showYoutube(ytDefaults)
  saveYoutube()
}
const tokens = (id) =>
  $(id)
    .value.toLowerCase()
    .split(/[,;\s]+/)
    .filter(Boolean)
form.onsubmit = (e) => e.preventDefault()
form.onchange = async (e) => {
  if (e.target === panel) {
    panel.disabled = true
    try {
      await setPanel(panel.checked)
    } catch (error) {
      panel.checked = !panel.checked
      statusText.textContent = error.message
      return
    } finally {
      panel.disabled = false
    }
    statusText.textContent = t('Đã lưu.', 'Saved.')
    return
  }
  if (auto.checked && !form.reportValidity()) return
  const rules = {
    endpoint: 'native',
    auto: auto.checked,
    min_size: Number($('#minimum').value) * 1024,
    types: tokens('#types').map((x) => x.replace(/^\./, '')),
    excluded: tokens('#excluded').map((x) => x.replace(/^\*\./, '')),
  }
  if (
    rules.auto &&
    (rules.types.some((x) => !/^[a-z0-9_-]+(?:\.[a-z0-9_-]+)*$/.test(x)) ||
      rules.excluded.some((x) => !/^[a-z0-9-]+(?:\.[a-z0-9-]+)*$/.test(x)))
  ) {
    statusText.textContent = t(
      'Kiểm tra đuôi tệp và tên miền, ví dụ: zip và example.org.',
      'Check file types and domains, e.g. zip and example.org.',
    )
    return
  }
  try {
    await api.storage.local.set({ lang: t('vi', 'en'), rules })
    statusText.textContent = t('Đã lưu.', 'Saved.')
  } catch (e) {
    statusText.textContent = t('Chưa lưu. ', 'Not saved. ') + e.message
  }
}
send.textContent = t('Gửi để duyệt', 'Request download')
send.onclick = async () => {
  const urls = [...selected].filter(webURL)
  send.disabled = true
  let n = 0
  try {
    if (!urls.length) throw Error('HTTP(S) only')
    for (const url of urls) {
      await request('native', url, { pageUrl })
      n++
    }
    statusText.textContent = t('Chờ duyệt: ', 'Awaiting approval: ') + n + '/' + selected.size
  } catch (e) {
    statusText.textContent = n + '/' + selected.size + ' · ' + e.message
  } finally {
    send.disabled = !selected.size
  }
}
let pageUrl,
  rows = [],
  visible = [],
  error = false

document.documentElement.lang = t('vi', 'en')
$('#lang').textContent = t('EN', 'VI')
$('#lang').title = t('English', 'Tiếng Việt')
$('#lang').onclick = async () => {
  localStorage.lang = t('en', 'vi')
  await api.storage.local.set({ lang: localStorage.lang })
  location.reload()
}
scan.title = t('Quét lại', 'Rescan')
scan.setAttribute('aria-label', scan.title)
search.placeholder = t('Tìm theo địa chỉ…', 'Search URLs…')
search.setAttribute('aria-label', search.placeholder)
filter.setAttribute('aria-label', t('Loại', 'Type'))
for (const [type, name] of Object.entries(labels)) filter.add(new Option(name, type))

function update() {
  const n = visible.filter((r) => selected.has(r.url)).length
  all.disabled = !visible.length
  all.checked = !!n && n === visible.length
  all.indeterminate = !!n && !all.checked
  $('#count').textContent = t('Chọn mục đang hiển thị', 'Select visible') + ' · ' + n + '/' + visible.length
  copy.disabled = !selected.size
  send.disabled = !selected.size
  copy.textContent = t('Sao chép', 'Copy') + ' (' + selected.size + ')'
  const hidden = selected.size - n
  statusText.textContent = hidden
    ? t('Đã chọn ngoài bộ lọc: ', 'Selected outside filter: ') + hidden
    : t('Dán danh sách vào S Download Manager.', 'Paste the list into S Download Manager.')
}

function render() {
  const query = search.value.trim().toLowerCase()
  visible = rows.filter(
    (r) => (filter.value === 'all' || r.type === filter.value) && r.url.toLowerCase().includes(query),
  )
  list.replaceChildren()
  if (!visible.length) {
    const p = document.createElement('p')
    p.textContent = error
      ? t(
          'Không thể đọc trang này. Thử mở một trang web thông thường.',
          'Cannot read this page. Try a regular website.',
        )
      : rows.length
        ? t('Không có kết quả phù hợp.', 'No matches.')
        : t(
            'Chưa tìm thấy liên kết. Hãy phát video rồi quét lại.',
            'No links yet. Play the video and rescan.',
          )
    list.append(p)
  }
  for (const { url, type } of visible) {
    const u = new URL(url)
    const label = document.createElement('label')
    const checkbox = document.createElement('input')
    checkbox.type = 'checkbox'
    checkbox.checked = selected.has(url)
    checkbox.onchange = () => {
      if (checkbox.checked) selected.add(url)
      else selected.delete(url)
      update()
    }
    const text = document.createElement('span'),
      name = document.createElement('b')
    const detail = document.createElement('small'),
      tag = document.createElement('em')
    name.textContent =
      u.protocol === 'magnet:'
        ? u.searchParams.get('dn') || u.searchParams.get('xt') || 'Magnet'
        : u.pathname.split('/').pop() || u.host
    detail.textContent = label.title = url
    tag.textContent =
      type === 'link'
        ? u.protocol.slice(0, -1).toUpperCase()
        : type === 'torrent'
          ? u.protocol === 'magnet:'
            ? 'Magnet'
            : 'Torrent'
          : labels[type]
    text.append(name, detail)
    label.append(checkbox, text, tag)
    list.append(label)
  }
  update()
}

search.oninput = filter.onchange = render
all.onchange = () => {
  for (const { url } of visible) {
    if (all.checked) selected.add(url)
    else selected.delete(url)
  }
  render()
}
copy.onclick = async () => {
  try {
    await navigator.clipboard.writeText(Array.from(selected).join('\n'))
    statusText.textContent = t('Đã sao chép. Dán vào S Download Manager.', 'Copied. Paste into S Download Manager.')
  } catch {
    statusText.textContent = t('Không thể ghi vào bộ nhớ tạm.', 'Clipboard access denied.')
  }
}
scan.onclick = async () => {
  scan.disabled = copy.disabled = true
  statusText.textContent = t('Đang quét…', 'Scanning…')
  try {
    const [tab] = await api.tabs.query({ active: true, currentWindow: true })
    const [frame] = await api.scripting.executeScript({ target: { tabId: tab.id }, func: collect })
    if (!Array.isArray(frame.result)) throw Error('No results')
    pageUrl = tab.url
    rows = frame.result
    const current = new Set(rows.map((r) => r.url))
    for (const url of selected) if (!current.has(url)) selected.delete(url)
    error = false
  } catch {
    error = true
    rows = []
    selected.clear()
  }
  scan.disabled = false
  render()
}
async function init() {
  settings.disabled = true
  const [rules, badge, scripts, playback] = await Promise.all([
    savedRules(),
    api.action.getBadgeText({}),
    api.scripting.getRegisteredContentScripts({ ids }),
    api.storage.local.get('youtube'),
  ])
  ytSaved = playback.youtube ?? ytDefaults
  showYoutube(ytSaved)
  panel.checked = !!scripts.length
  auto.checked = !!rules?.auto
  $('#minimum').value = (rules.min_size || 0) / 1024
  showSuspension((await api.storage.session.get('suspendedUntil')).suspendedUntil)
  $('#types').value = rules?.types?.join(', ') ?? defaults.types.join(', ')
  $('#excluded').value = rules?.excluded?.join(', ') ?? ''
  auto.onchange()
  showSetup(false)
  await scan.onclick()
  settings.disabled = false
  if (badge === '!') {
    statusText.textContent = t(
      'Gửi thất bại. Kiểm tra kết nối và liên kết.',
      'Could not send. Check the connection and URL.',
    )
  } else if (badge === 'OK')
    statusText.textContent = t('Đang chờ duyệt trong S Download Manager.', 'Awaiting approval in S Download Manager.')
  if (badge) await api.action.setBadgeText({ text: '' })
}
init()
