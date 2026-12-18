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
send.textContent = t('Gửi để duyệt', 'Request download')
send.onclick = async () => {
  const endpoint = $('#endpoint').value.trim()
  if (!/^http:\/\/127\.0\.0\.1:\d+\/[a-f0-9]{48}\/$/.test(endpoint)) {
    statusText.textContent = t('Dán liên kết Chia sẻ HTTP cục bộ.', 'Paste local HTTP sharing link.')
    return
  }
  const urls = [...selected].filter((x) => /^https?:\/\//i.test(x))
  send.disabled = true
  let n = 0
  try {
    if (!urls.length) throw Error('HTTP(S) only')
    const api = globalThis.browser || chrome
    if (!(await api.permissions.request({ origins: ['http://127.0.0.1/*'] })))
      throw Error('Permission denied')
    for (const url of urls) {
      const r = await fetch(endpoint, {
        method: 'POST',
        body: new URLSearchParams({ url }),
        redirect: 'error',
        credentials: 'omit',
        signal: AbortSignal.timeout(5000),
      })
      if (r.status !== 202) throw Error('HTTP ' + r.status)
      n++
    }
    statusText.textContent = t('Chờ duyệt: ', 'Awaiting approval: ') + n + '/' + selected.size
  } catch (e) {
    statusText.textContent = n + '/' + selected.size + ' · ' + e.message
  } finally {
    send.disabled = !selected.size
  }
}
let rows = [],
  visible = [],
  error = false

document.documentElement.lang = t('vi', 'en')
$('#lang').textContent = t('EN', 'VI')
$('#lang').title = t('English', 'Tiếng Việt')
$('#lang').onclick = () => {
  localStorage.lang = t('en', 'vi')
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
    : t('Dán danh sách vào FluxDown.', 'Paste the list into FluxDown.')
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
    statusText.textContent = t('Đã sao chép. Dán vào FluxDown.', 'Copied. Paste into FluxDown.')
  } catch {
    statusText.textContent = t('Không thể ghi vào bộ nhớ tạm.', 'Clipboard access denied.')
  }
}
scan.onclick = async () => {
  scan.disabled = copy.disabled = true
  statusText.textContent = t('Đang quét…', 'Scanning…')
  try {
    const api = globalThis.browser || chrome
    const [tab] = await api.tabs.query({ active: true, currentWindow: true })
    const [frame] = await api.scripting.executeScript({ target: { tabId: tab.id }, func: collect })
    if (!Array.isArray(frame.result)) throw Error('No results')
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
scan.click()
