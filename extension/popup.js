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
const disconnect = $('#disconnect')
const method = $('#method')
const panel = $('#mediaPanel')
const matches = ['http://*/*', 'https://*/*']
const ids = ['fluxdown-media']
let endpoint = ''
const setup = t('Kết nối', 'Connect')
settings.textContent = setup
$('#endpointLabel').textContent = t('Liên kết riêng tư · Chia sẻ HTTP', 'Private link · HTTP sharing')
$('#methodLabel').textContent = t('Kết nối', 'Connection')
$('#mediaLabel').textContent = t('Hiện nút tải trên video', 'Show download controls on videos')
$('#mediaHint').textContent = t(
  'Cần quyền đọc trang HTTP(S). Tải lại trang video sau khi bật.',
  'Requires HTTP(S) site access. Reload video pages after enabling.',
)
method.onchange = () => {
  const manual = method.value === 'http'
  $('#manual').hidden = !manual
  $('#endpoint').required = manual
  $('#hint').textContent = manual
    ? t('Dán liên kết chia sẻ cục bộ. Chỉ lưu trong phiên này.', 'Paste the local sharing link. This session only.')
    : t('Bật Chrome trong S Download Manager → Cài đặt → Kết nối. Duyệt yêu cầu trong Chia sẻ tệp.',
        'Enable Chrome in S Download Manager → Settings → Integration. Review requests in File sharing.')
}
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
disconnect.textContent = t('Ngắt kết nối', 'Disconnect')
$('#save').textContent = t('Kiểm tra và lưu', 'Test and save')
auto.onchange = () => {
  $('fieldset').hidden = !auto.checked
}
function showSetup(open) {
  form.hidden = !open
  $('#results').hidden = scan.disabled = open
  settings.setAttribute('aria-expanded', String(open))
  settings.textContent = open ? t('Quay lại', 'Back') : endpoint ? t('Cài đặt', 'Settings') : setup
  statusText.textContent = ''
  if (open) method.focus()
  else search.focus()
}
settings.onclick = () => showSetup(form.hidden)
const tokens = (id) =>
  $(id)
    .value.toLowerCase()
    .split(/[,;\s]+/)
    .filter(Boolean)
form.onsubmit = async (e) => {
  e.preventDefault()
  const rules = {
    endpoint: method.value === 'native' ? 'native' : $('#endpoint').value.trim(),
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
  $('#save').disabled = disconnect.disabled = settings.disabled = true
  statusText.textContent = t('Đang kết nối…', 'Connecting…')
  try {
    const native = rules.endpoint === 'native'
    const media = panel.checked
    await request(rules.endpoint)
    await setPanel(media)
    await api.storage.local.set({ lang: t('vi', 'en'), rules: native ? rules : { endpoint: '' } })
    if (native) await api.storage.session.remove('rules')
    else await api.storage.session.set({ rules })
    endpoint = rules.endpoint
    await api.action.setBadgeText({ text: '' })
    showSetup(false)
    statusText.textContent = rules.auto
      ? t('Đã bật tự bắt tải.', 'Auto forwarding enabled.')
      : t('Đã kết nối.', 'Connected.')
  } catch (e) {
    statusText.textContent = t('Chưa lưu. ', 'Not saved. ') + e.message
  } finally {
    $('#save').disabled = settings.disabled = false
    disconnect.disabled = !endpoint
  }
}
disconnect.onclick = async () => {
  await api.storage.session.remove('rules')
  await api.storage.local.set({ rules: { endpoint: '' } })
  endpoint = $('#endpoint').value = ''
  auto.checked = panel.checked = false
  await setPanel(false)
  auto.onchange()
  disconnect.disabled = true
  await api.action.setBadgeText({ text: '' })
  statusText.textContent = t('Đã ngắt kết nối.', 'Disconnected.')
}
send.textContent = t('Gửi để duyệt', 'Request download')
send.onclick = async () => {
  if (!endpoint) return showSetup(true)
  const urls = [...selected].filter(webURL)
  send.disabled = true
  let n = 0
  try {
    if (!urls.length) throw Error('HTTP(S) only')
    for (const url of urls) {
      await request(endpoint, url, { pageUrl })
      n++
    }
    statusText.textContent = t('Chờ duyệt: ', 'Awaiting approval: ') + n + '/' + selected.size
  } catch (e) {
    if (endpoint === 'native' && !n) showSetup(true)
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
  const [rules, badge, scripts] = await Promise.all([
    savedRules(),
    api.action.getBadgeText({}),
    api.scripting.getRegisteredContentScripts({ ids }),
  ])
  endpoint = rules?.endpoint ?? 'native'
  method.value = endpoint && endpoint !== 'native' ? 'http' : 'native'
  $('#endpoint').value = method.value === 'http' ? endpoint : ''
  method.onchange()
  panel.checked = !!scripts.length
  disconnect.disabled = !endpoint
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
    showSetup(true)
    statusText.textContent = t(
      'Gửi thất bại. Kiểm tra kết nối và liên kết.',
      'Could not send. Check the connection and URL.',
    )
  } else if (badge === 'OK')
    statusText.textContent = t('Đang chờ duyệt trong S Download Manager.', 'Awaiting approval in S Download Manager.')
  if (badge) await api.action.setBadgeText({ text: '' })
}
init()
