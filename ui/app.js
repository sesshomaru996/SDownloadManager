const $ = (s) => document.querySelector(s),
  en = localStorage.lang === 'en'
const dictionary = JSON.parse(localStorage.translations || '{}'),
  phrases = new Map()
function t(vi, english) {
  const fallback = en ? english : vi
  phrases.set(english, fallback)
  const entry = dictionary[english]
  return typeof entry === 'string' && entry && !/[<>"&]/.test(entry) ? entry : fallback
}
const esc = (s) =>
  String(s ?? '').replace(
    /[&<>"']/g,
    (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c],
  )
const icon = (name) => '<svg aria-hidden="true"><use href="icons.svg#' + name + '"/></svg>'
const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args)
document.documentElement.lang = en ? 'en' : 'vi'
document.documentElement.classList.toggle('dark', localStorage.theme === 'dark')
let data = { jobs: [], dir: '', parallel: 3, prefs: { connections: 8, mode: 'auto', limit: 0 } },
  filter = 'all',
  speeds = [],
  pendingRefresh = false,
  busy = false
const modal = $('#modal'),
  statuses = {
    all: t('Tất cả', 'All transfers'),
    running: t('Đang tải', 'Active'),
    queued: t('Chờ tải', 'Queued'),
    paused: t('Tạm dừng', 'Paused'),
    done: t('Hoàn tất', 'Completed'),
    error: t('Có lỗi', 'Failed'),
    stopping: t('Đang dừng', 'Stopping'),
  }
const labels = {
  add: t('Thêm tải xuống', 'New download'),
  pause: t('Tạm dừng', 'Pause'),
  resume: t('Tiếp tục', 'Resume'),
  show: t('Mở thư mục', 'Show folder'),
  open: t('Mở tệp', 'Open file'),
  remove: t('Xóa khỏi danh sách', 'Remove from list'),
  settings: t('Cài đặt', 'Settings'),
  tools: t('Công cụ', 'Tools'),
  inbox: t('Từ trình duyệt', 'From browser'),
  remote: t('Máy chủ từ xa', 'Remote files'),
  server: t('Chia sẻ tệp', 'File sharing'),
  close: t('Đóng', 'Close'),
  save: t('Lưu', 'Save'),
  theme: t('Đổi giao diện', 'Toggle theme'),
  details: t('Chi tiết', 'Details'),
  edit: t('Chỉnh sửa', 'Edit'),
}
function button(action, i, label = labels[action], cls = '', id = '') {
  return (
    '<button type="button" data-act="' +
    action +
    '" data-id="' +
    id +
    '" class="' +
    cls +
    '" aria-label="' +
    esc(label) +
    '" title="' +
    esc(label) +
    '">' +
    icon(i) +
    (cls == 'icon' ? '' : '<span>' + esc(label) + '</span>') +
    '</button>'
  )
}
let toastTimer
function toast(msg) {
  const el = $('#toast')
  ;(document.querySelector('dialog[open]') || document.body).append(el)
  el.textContent = String(msg)
  el.hidden = false
  clearTimeout(toastTimer)
  toastTimer = setTimeout(() => {
    el.hidden = true
  }, 5000)
}
function dialog(title, html) {
  document.body.append($('#toast'))
  modal.innerHTML =
    '<div class="title"><h2 id="modal-title">' +
    esc(title) +
    '</h2><div class="spacer"></div>' +
    button('close', 'x', undefined, 'icon') +
    '</div>' +
    html
  if (!modal.open) modal.showModal()
}
function bytes(n) {
  let i = 0
  while (n >= 1024 && i < 4) {
    i++
    n /= 1024
  }
  return (i ? n.toFixed(1) : n) + ' ' + ['B', 'KiB', 'MiB', 'GiB', 'TiB'][i]
}
statuses.finishing = t('Đang lưu', 'Saving')
labels.finish = t('Kết thúc và lưu video', 'Finish and save video')
const types = {
  archive: 'zip rar 7z tar gz iso',
  video: 'mp4 mkv webm avi ts mov',
  music: 'mp3 ogg wav flac m4a',
  image: 'png jpg jpeg webp svg gif',
  text: 'txt doc docx xlsx pdf csv',
}
function fileIcon(name) {
  const ext = name.toLowerCase().split('.').pop()
  let key = Object.keys(types).find((k) => types[k].split(' ').includes(ext))
  return !key ? 'file' : key === 'image' ? key : 'file-' + key
}
function count(status) {
  return data.jobs.filter((j) => status === 'all' || j.status === status).length
}
function nav() {
  $('#nav').innerHTML =
    '<div class="caption">' +
    t('Thư viện', 'Library') +
    '</div>' +
    Object.entries({
      all: 'layout-grid',
      running: 'circle-arrow-down',
      queued: 'clock-3',
      paused: 'circle-pause',
      done: 'circle-check',
      error: 'circle-alert',
    })
      .map(([key, i]) =>
        button('filter', i, statuses[key], filter === key ? 'selected' : '', key).replace(
          '</button>',
          '<b>' + count(key) + '</b></button>',
        ),
      )
      .join('') +
    '<div class="caption">' +
    t('Tiện ích', 'Workspace') +
    '</div>' +
    button('inbox', 'globe') +
    button('remote', 'cloud') +
    button('server', 'server') +
    button('tools', 'wrench')
  window.syncInboxNav?.()
  window.syncServerNav?.()
}
$('#bottom').innerHTML = button('settings', 'settings-2')
$('#header').innerHTML =
  '<h1></h1><div class="spacer"></div>' +
  button('statistics', 'chart-no-axes-column', t('Thống kê', 'Statistics'), 'icon') +
  button('theme', 'moon', undefined, 'icon') +
  button('add', 'plus', undefined, 'primary')
$('#bar').innerHTML =
  '<div class="search">' +
  icon('search') +
  '<input type="search" id="search" aria-label="' +
  t('Tìm kiếm', 'Search') +
  '" placeholder="' +
  t('Tìm tên tệp, liên kết…', 'Search files and links…') +
  '"></div><select id="category" aria-label="' +
  t('Nhóm', 'Category') +
  '"></select><select id="queueFilter" aria-label="' +
  t('Hàng đợi', 'Queue') +
  '"></select><div class="spacer"></div>' +
  button('resumeAll', 'play', t('Tiếp tục tất cả', 'Resume all')) +
  button('pauseAll', 'pause', t('Dừng tất cả', 'Pause all'))
$('#search').oninput = render
$('#category').onchange = render
$('#queueFilter').onchange = render
initOrder()
const selectedIds = new Set()
const removable = j => ['done', 'paused', 'error', 'queued'].includes(j.status)
const completedDownload = j => j.status === 'done' && j.mode !== 'upload'
$('#bulk').innerHTML =
  '<label class="inline"><input type="checkbox" id="selectAll">' +
  t('Chọn tất cả', 'Select all') + '</label><div class="spacer"></div>' +
  button('removeSelected', 'trash-2', t('Xóa đã chọn', 'Remove selected')) +
  button('removeDone', 'trash-2', t('Xóa đã hoàn tất', 'Clear completed'))
function syncSelection(jobs) {
  const eligible = new Set(jobs.filter(removable).map(j => j.id))
  for (const id of selectedIds) if (!eligible.has(id)) selectedIds.delete(id)
  $('#bulk').hidden = !eligible.size
  const all = $('#selectAll')
  all.checked = eligible.size > 0 && selectedIds.size === eligible.size
  all.indeterminate = selectedIds.size > 0 && !all.checked
  const remove = $('[data-act=removeSelected]')
  remove.disabled = !selectedIds.size
  remove.querySelector('span').textContent = remove.title + ' (' + selectedIds.size + ')'
  $('[data-act=removeDone]').hidden = !jobs.some(completedDownload)
}
$('#selectAll').onchange = e => {
  for (const box of document.querySelectorAll('#list [data-select]:enabled')) {
    box.checked = e.target.checked
    if (box.checked) selectedIds.add(+box.dataset.select)
    else selectedIds.delete(+box.dataset.select)
  }
  syncSelection(Array.from(rows.values(), entry => entry.job))
}
$('#list').onchange = e => {
  const box = e.target.closest('[data-select]')
  if (!box) return
  if (box.checked) selectedIds.add(+box.dataset.select)
  else selectedIds.delete(+box.dataset.select)
  syncSelection(Array.from(rows.values(), entry => entry.job))
}
function row(j) {
  const pct = j.total ? Math.min(100, (j.bytes / j.total) * 100) : 0
  const running = ['queued', 'running', 'finishing'].includes(j.status)
  const action = (key, i) =>
    (key === 'pause' && j.mode === 'stream' && j.status === 'running'
      ? button('finish', 'check', undefined, 'icon', j.id)
      : '') + button(key, i, undefined, 'icon', j.id)
  const detail = [
    j.speed ? rate(j.speed) : '',
    j.speed && j.total > j.bytes ? duration((j.total - j.bytes) / j.speed) : '',
    j.queue,
    j.priority ? priorityLabel(j.priority) : '',
    j.category,
    j.mode.toUpperCase(),
    bytes(j.bytes) + (j.total && j.status !== 'done' ? ' / ' + bytes(j.total) : ''),
    j.message,
  ]
    .filter(Boolean)
    .join(' · ')
  return (
    '<div class="row" ' +
    (waiting(j) ? 'draggable="true" data-drag="' + j.id + '"' : '') +
    '><input type="checkbox" data-select="' + j.id + '" aria-label="' +
    esc(t('Chọn ', 'Select ') + j.name) + '"' +
    (removable(j) ? (selectedIds.has(j.id) ? ' checked' : '') : ' disabled') +
    '><div class="file">' +
    icon(fileIcon(j.name)) +
    '</div><div class="name"><button data-act="details" data-id="' +
    j.id +
    '" title="' +
    esc(j.name) +
    '">' +
    esc(j.name) +
    '</button><p title="' +
    esc(detail) +
    '">' +
    esc(detail) +
    '</p></div><div class="progress"><span class="status ' +
    j.status +
    '">' +
    stageName(j) +
    '</span> ' +
    (j.total && j.status !== 'done' ? pct.toFixed(1) + '%' : '') +
    (j.status !== 'done'
      ? '<progress aria-label="' +
        esc(j.name) +
        '" max="100" ' +
        (j.total || !running ? 'value="' + pct + '"' : '') +
        '></progress>'
      : '') +
    '</div><div class="actions">' +
    (running
      ? action('pause', 'pause')
      : j.status === 'done'
        ? action('open', 'file') + action('show', 'folder-open')
        : j.status === 'stopping'
          ? ''
          : action('resume', 'play')) +
    action('details', 'info') +
    (removable(j) ? action('remove', 'trash-2') : '') +
    '</div></div>'
  )
}
let rows = new Map()
function render() {
  if (dragged) return
  const queue = selectedQueue()
  const matchesQueue = j => queue === null || j.queue === queue
  $('[data-act=pauseAll]').disabled = !data.jobs.some(
    (j) => matchesQueue(j) && ['queued', 'running'].includes(j.status),
  )
  $('[data-act=resumeAll]').disabled = !data.jobs.some(
    (j) => matchesQueue(j) && ['paused', 'error'].includes(j.status),
  )
  const term = $('#search').value.toLowerCase(),
    cat = $('#category').value
  const jobs = data.jobs.filter(
    (j) =>
      (filter === 'all' || j.status === filter) &&
      matchesQueue(j) &&
      (!cat || cat === j.category) &&
      (!term || [j.name, j.source, j.category].join(' ').toLowerCase().includes(term)),
  )
  syncSelection(jobs)
  $('h1').textContent = filter === 'all' ? t('Tải xuống', 'Downloads') : statuses[filter]
  const list = $('#list'),
    focus = document.activeElement
  if (jobs.length) {
    const next = new Map()
    const sorted = ordered(jobs)
    if (!rows.size) {
      list.innerHTML = sorted.map(row).join('')
      let node = list.firstElementChild
      for (const job of sorted) {
        next.set(job.id, { job, node })
        node = node.nextElementSibling
      }
    } else {
      const visible = new Set(sorted.map(j => j.id))
      for (const [id, entry] of rows) if (!visible.has(id)) entry.node.remove()
      let cursor = list.firstElementChild
      const template = document.createElement('template')
      for (const job of sorted) {
        const old = rows.get(job.id)
        let node = old?.node
        // Unchanged jobs retain their object identity across deltas.
        if (old?.job !== job || job.retry_at) {
          template.innerHTML = row(job)
          node = template.content.firstElementChild
          if (old) {
            if (cursor === old.node) cursor = node
            old.node.replaceWith(node)
          }
        }
        if (node !== cursor) list.insertBefore(node, cursor)
        cursor = node.nextElementSibling
        next.set(job.id, { job, node })
      }
    }
    rows = next
    if (!focus.isConnected && focus.dataset.act)
      list.querySelector('[data-act="' + focus.dataset.act + '"][data-id="' + focus.dataset.id + '"]')
        ?.focus({ preventScroll: true })
    return
  }
  rows.clear()
  const html = '<div class="empty"><div class="art">' +
      icon(data.jobs.length ? 'search' : 'arrow-down-to-line') +
      '</div><h2>' +
      (data.jobs.length
        ? t('Không có tác vụ phù hợp', 'No matching transfers')
        : t('Chưa có tệp tải xuống', 'No downloads yet')) +
      '</h2><p>' +
      (data.jobs.length
        ? t('Thử thay đổi bộ lọc hoặc từ khóa.', 'Try another filter or keyword.')
        : t(
            'Thêm liên kết, Magnet hoặc tệp torrent để bắt đầu.',
            'Start with a URL, Magnet link or torrent file.',
          )) +
      '</p>' +
      button('add', 'plus', undefined, 'primary') +
      '</div>'
  if (list.innerHTML !== html) list.innerHTML = html
}
function update() {
  if (data.warning) toast(data.warning)
  nav()
  const category = $('#category')
  const options =
    '<option value="">' +
    t('Mọi nhóm', 'All categories') +
    '</option>' +
    [...new Set(data.jobs.map((j) => j.category).filter(Boolean))]
      .map((c) => '<option>' + esc(c) + '</option>')
      .join('')
  if (category.dataset.options !== options) {
    const chosen = category.value
    category.innerHTML = options
    category.dataset.options = options
    category.value = chosen
    if (category.selectedIndex < 0) category.selectedIndex = 0
  }
  queueFilter()
  const sum = (k) => data.jobs.reduce((a, j) => a + j[k], 0),
    speed = data.jobs.reduce((total, j) =>
      total + (j.status === 'running' && j.mode !== 'upload' ? j.speed : 0), 0)
  speeds.push(speed)
  speeds = speeds.slice(-24)
  const metric = (i, title, v, extra = '') =>
    '<div class="metric"><div class="inline">' +
    icon(i) +
    title +
    '</div><strong>' +
    v +
    '</strong>' +
    extra +
    '</div>'
  const line = speeds
    .map((v, i) => [100 - (speeds.length - 1 - i) * 4, 36 - (v / Math.max(...speeds, 1)) * 31].join(','))
    .join(' ')
  $('#metrics').innerHTML =
    metric(
      'arrow-down',
      t('Tốc độ tải xuống', 'Download speed'),
      bytes(speed) + '/s',
      '<svg class="spark" viewBox="0 0 102 40"><polyline points="' + line + '"/></svg>',
    ) +
    metric('hard-drive', t('Dung lượng đã tải', 'Transferred'), bytes(sum('bytes'))) +
    metric('circle-check', statuses.done, count('done') + ' / ' + data.jobs.length)
  $('#footer').innerHTML =
    icon('folder-open') +
    '<span title="' +
    esc(data.dir) +
    '">' +
    esc(data.dir) +
    '</span><div class="spacer"></div>' +
    t('Đang chạy', 'Active') +
    ': ' +
    count('running') +
    ' / ' +
    (data.parallel > 128 ? '∞' : data.parallel)
  render()
}
async function refresh() {
  if (document.hidden) return
  if (busy) {
    pendingRefresh = true
    return
  }
  busy = true
  try {
    const delta = await invoke('snapshot_since', { revision: data.revision || 0 })
    if (document.hidden) return
    if (delta.full || delta.revision !== data.revision) {
      data = mergeQueue(data, delta)
      update()
      sample()
      monitor()
    }
    updatePower()
  } catch (e) {
    toast(e)
  } finally {
    busy = false
    if (pendingRefresh) {
      pendingRefresh = false
      await refresh()
    }
  }
}
function updatePower() {
  const power = $('#power')
  if (data.shutdown_at) {
    $('#powerText').textContent = t('Tất cả đã xong. Windows sẽ tắt sau ', 'All jobs complete. Windows will shut down in ') + Math.max(0, Math.ceil((data.shutdown_at - Date.now()) / 1000)) + ' s'
    $('#cancelPower').textContent = t('Hủy tắt máy', 'Cancel shutdown')
    if (!power.open) power.showModal()
  } else if (power.open) power.close()
}
function field(id, label, value = '', type = 'text', attrs = '') {
  return (
    '<label>' +
    label +
    '<input id="' +
    id +
    '" type="' +
    type +
    '" value="' +
    esc(value) +
    '" ' +
    attrs +
    '></label>'
  )
}
const val = (id) => $('#' + id).value.trim()
const folder = (dir) =>
  '<label>' +
  t('Lưu vào', 'Destination') +
  '<div class="inline"><input id="dir" value="' +
  esc(dir) +
  '" required>' +
  button('browse', 'folder-open', labels.show, 'icon') +
  '</div></label>'
const end = (label) =>
  '<div class="end">' +
  button('close', 'x', t('Hủy', 'Cancel')) +
  '<button class="primary">' +
  label +
  '</button></div>'
function form(title, body, label, submit) {
  dialog(title, '<form>' + body + end(label) + '</form>')
  $('#modal form').onsubmit = async (e) => {
    e.preventDefault()
    const submitBtn = e.submitter
    submitBtn.disabled = true
    try {
      await submit()
      modal.close()
      await refresh()
    } catch (e) {
      toast(e)
    } finally {
      submitBtn.disabled = false
    }
  }
}
function addDialog(j) {
  const modes = {
    auto: t('Tự nhận diện', 'Automatic'),
    torrent: 'BitTorrent / Magnet',
    stream: 'HLS / DASH → MP4',
    metadata: 'Magnet → .torrent',
  }
  const httpEngines = {
    auto: t('Tự động', 'Automatic'),
    http: t('1 luồng', 'Single connection'),
    adaptive: t('Thích ứng', 'Adaptive') + ' × ' + data.prefs.connections,
  }
  const num = (k, label) => field(k, label, j?.[k] || 0, 'number', 'min="0" max="4294967295"')
  form(
    j ? labels.edit : labels.add,
    '<label>' +
      t('Liên kết · mỗi dòng một địa chỉ', 'URLs · one per line') +
      '<textarea id="urls" rows="3" required placeholder="https://…  ·  magnet:?…  ·  .m3u8  ·  .mpd" ' +
      (j && j.mode !== 'http' ? 'readonly' : '') +
      '>' +
      esc(j?.source) +
      '</textarea></label>' +
      (!j
        ? '<div id="batchBox" class="batch-box" hidden><div class="inline"><label class="option"><input type="checkbox" id="batchToggle" checked> ' +
          t('Mở rộng mẫu dải', 'Expand range pattern') +
          '</label><span class="spacer"></span><strong id="batchCount"></strong></div><pre id="batchPreview"></pre></div>' +
          '<div id="torrentList" class="chips" hidden></div>' +
          '<label for="mode">' +
          t('Giao thức', 'Protocol') +
          '</label><div class="inline">' +
          button('torrent', 'file', t('Chọn .torrent', 'Choose .torrent')) +
          '<select id="mode">' +
          Object.entries(modes)
            .map(([k, v]) => '<option value="' + k + '">' + v + '</option>')
            .join('') +
          '</select></div>' +
          folder(data.dir)
        : '') +
      '<div class="grid">' +
      field('name', t('Tên tệp (tùy chọn)', 'Filename (optional)'), j?.name, 'text', j ? 'readonly' : '') +
      field('cat', t('Nhóm', 'Category'), j?.category) +
      '</div>' +
      queueFields(j) +
      '<details><summary>' +
      t('Tùy chọn nâng cao', 'Advanced options') +
      '</summary><div class="grid">' +
      field(
        'limit',
        t('Giới hạn KB/s · 0 = không giới hạn', 'Limit KB/s · 0 = unlimited'),
        j?.limit ?? '',
        'number',
        'min="0" max="4294967295" placeholder="' +
          t('Theo quy tắc hoặc ', 'Site rule or ') +
          data.prefs.limit +
          '"',
      ) +
      field('proxy', 'Proxy · HTTP / SOCKS5', j?.proxy) +
      num('upload', 'BitTorrent ↑ KB/s') +
      num('seed', 'Seed · min') +
      '</div>' +
      field('trackers', 'Trackers · URL, URL', j?.trackers) +
      '<label>HTTP headers · ' +
      t('chỉ trong phiên, không chuyển hướng', 'session only, no redirects') +
      '<textarea id="headers" placeholder="User-Agent: …&#10;Referer: …&#10;Cookie: …"></textarea></label><label>HTTP mirrors<textarea id="mirrors">' +
      esc(j?.mirrors.join('\n')) +
      '</textarea></label></details>',
    j ? labels.save : labels.add,
    async () => {
      const raw = val('urls')
      let links = raw
        .split(/\r?\n/)
        .map((x) => x.trim())
        .filter(Boolean)
      let isJson = false
      if (/^[\[{]/.test(raw)) {
        try {
          const items = JSON.parse(raw)
          if (items && typeof items === 'object') {
            isJson = true
            links = [items].flat().map((x) => (typeof x === 'string' ? x : x.uri || x.url))
          }
        } catch {}
      }
      if (!j && !isJson && $('#batchToggle')?.checked && Batch.previewBatch(raw).hasPattern) {
        try {
          links = Batch.expandBatchLines(raw)
        } catch (err) {
          if (err?.code === 'limit') {
            throw t(
              'Số liên kết mở rộng vượt tối đa 10.000',
              'Expanded links exceed the 10,000 maximum',
            )
          }
          if (err?.code === 'step') {
            throw t('Bước nhảy trong mẫu không hợp lệ', 'Invalid step in batch pattern')
          }
          throw err
        }
      }
      if (!links.length || links.some((x) => !x) || ((j || val('name')) && links.length > 1))
        throw t(
          'Kiểm tra liên kết hoặc bỏ tên tệp khi tải nhiều mục',
          'Check URLs or clear filename for multiple links',
        )
      const selectedMode = j ? j.mode : val('mode') === 'auto' ? val('httpEngine') : val('mode')
      const jobs = links.map((source) => ({
        ...j,
        source,
        name: val('name'),
        category: val('cat'),
        queue: val('jobQueue'),
        priority: +val('priority'),
        mode: selectedMode,
        dir: j?.dir || val('dir'),
        limit: val('limit') ? +val('limit') : j ? data.prefs.limit : 0,
        explicit_limit: !!val('limit'),
        upload: +val('upload'),
        seed: +val('seed'),
        proxy: val('proxy'),
        proxy_mode: val('proxyMode'),
        trackers: val('trackers'),
        headers: val('headers'),
        mirrors: val('mirrors').split(/\r?\n/).filter(Boolean),
      }))
      if (j) await invoke('edit', { job: jobs[0] })
      else {
        await addWithDuplicates(jobs)
        filter = 'all'
        $('#search').value = ''
        $('#category').value = ''
        $('#queueFilter').selectedIndex = 0
      }
    },
  )
  $('#modal details summary').insertAdjacentHTML(
    'afterend',
    (!j
      ? '<label>' +
        t('Engine HTTP', 'HTTP engine') +
        '<select id="httpEngine">' +
        Object.entries(httpEngines)
          .map(([k, v]) => '<option value="' + k + '">' + v + '</option>')
          .join('') +
        '</select></label>'
      : '') +
      '<label>' +
      t('Proxy HTTP · phân cách bằng dấu ;', 'HTTP proxies · separate with ;') +
      '<select id="proxyMode"><option value="always">' +
      t('Luôn dùng proxy đã nhập', 'Always use specified proxy') +
      '</option><option value="available">' +
      t('Ưu tiên proxy, sau đó trực tiếp', 'Prefer proxy, then direct') +
      '</option><option value="backup">' +
      t('Trực tiếp, sau đó proxy dự phòng', 'Direct, then backup proxy') +
      '</option><option value="rotate">' +
      t('Luân phiên theo tác vụ', 'Round robin by task') +
      '</option></select></label>',
  )
  if (!j) {
    const urls = $('#urls'),
      mode = $('#mode'),
      httpEngine = $('#httpEngine'),
      chips = $('#torrentList'),
      batchBox = $('#batchBox'),
      batchToggle = $('#batchToggle'),
      batchCount = $('#batchCount'),
      batchPreview = $('#batchPreview'),
      picked = new Set()
    let autoTorrent = false
    const syncEngineState = () => {
      httpEngine.disabled = mode.value !== 'auto'
    }
    mode.value = modes[data.prefs.mode] ? data.prefs.mode : 'auto'
    httpEngine.value = httpEngines[data.prefs.mode] ? data.prefs.mode : 'auto'
    syncEngineState()
    mode.onchange = () => {
      autoTorrent = false
      syncEngineState()
    }
    const isTorrentFile = (s) => picked.has(s) || /\.torrent(?:$|[?#])/i.test(s)
    const isTorrentOrMagnet = (s) =>
      isTorrentFile(s) || /^magnet:/i.test(s) || /^[0-9a-f]{40}$/i.test(s)
    const baseName = (s) => {
      const clean = /^https?:/i.test(s) ? s.split(/[?#]/)[0] : s
      const part = clean.split(/[\\/]/).pop() || s
      if (!/^https?:/i.test(s)) return part
      try {
        return decodeURIComponent(part)
      } catch {
        return part
      }
    }
    const syncBatch = () => {
      const info = Batch.previewBatch(urls.value)
      batchBox.hidden = !info.hasPattern
      if (!info.hasPattern) return
      if (!batchToggle.checked) {
        batchCount.className = 'muted'
        batchCount.textContent = t('Đã tắt mở rộng', 'Expansion off')
        batchPreview.hidden = true
        return
      }
      if (info.error === 'step') {
        batchCount.className = 'error'
        batchCount.textContent = t('Bước nhảy phải ≥ 1', 'Step must be ≥ 1')
        batchPreview.hidden = true
        return
      }
      const over = info.error === 'limit'
      batchCount.className = over ? 'error' : ''
      batchCount.textContent = over
        ? t('Vượt tối đa 10.000 liên kết', 'Exceeds 10,000 links limit') +
          (Number.isFinite(info.total) ? ' (' + info.total.toLocaleString() + ')' : '')
        : info.total + ' ' + t('liên kết sẽ được thêm', 'links will be added')
      const sampleLines = info.tail.length ? [...info.head, '…', ...info.tail] : info.head
      batchPreview.textContent = sampleLines.join('\n')
      batchPreview.hidden = !sampleLines.length
    }
    const syncUrls = () => {
      syncBatch()
      const lines = urls.value.split(/\r?\n/)
      const items = []
      lines.forEach((raw, idx) => {
        const line = raw.trim()
        if (line && isTorrentFile(line)) items.push({ line, idx, name: baseName(line) })
      })
      chips.hidden = !items.length
      chips.innerHTML = items
        .map(
          (it) =>
            '<span class="chip" title="' +
            esc(it.line) +
            '">' +
            icon('file') +
            '<span>' +
            esc(it.name) +
            '</span><button type="button" data-rm="' +
            it.idx +
            '" aria-label="' +
            esc(t('Bỏ ', 'Remove ') + it.name) +
            '" title="' +
            esc(t('Bỏ tệp', 'Remove file')) +
            '">' +
            icon('x') +
            '</button></span>',
        )
        .join('')
      const active = lines.map((x) => x.trim()).filter(Boolean)
      const allTorrent = active.length > 0 && active.every(isTorrentOrMagnet)
      if (allTorrent && mode.value === 'auto') {
        mode.value = 'torrent'
        autoTorrent = true
        syncEngineState()
      } else if (!allTorrent && autoTorrent && mode.value === 'torrent') {
        mode.value = 'auto'
        autoTorrent = false
        syncEngineState()
      }
    }
    urls.addEventListener('input', syncUrls)
    batchToggle.addEventListener('change', syncBatch)
    urls._addTorrents = (paths) => {
      const existing = new Set(
        urls.value
          .split(/\r?\n/)
          .map((x) => x.trim())
          .filter(Boolean),
      )
      const added = paths.map((p) => p.trim()).filter((p) => p && !existing.has(p))
      paths.forEach((p) => picked.add(p.trim()))
      if (added.length) urls.value = [urls.value.trim(), ...added].filter(Boolean).join('\n')
      syncUrls()
    }
    chips.onclick = (e) => {
      const btn = e.target.closest('button[data-rm]')
      if (!btn) return
      const idx = +btn.dataset.rm
      const lines = urls.value.split(/\r?\n/)
      lines.splice(idx, 1)
      urls.value = lines.join('\n').trim()
      syncUrls()
    }
    syncUrls()
  }
  $('#proxyMode').value = j?.proxy_mode || 'always'
  $('#urls').focus()
}
function readRules(text) {
  return text
    .split(/\r?\n/)
    .filter((s) => s.trim())
    .map((line) => {
      const [host, category = '', limit = '0', proxy = ''] = line.split('|').map((x) => x.trim())
      if (!host || !Number.isInteger(+limit) || +limit < 0 || +limit > 4294967295) throw Error(line)
      if (proxy) new URL(proxy)
      return { host: host.toLowerCase(), category, limit: +limit, proxy }
    })
}
document.addEventListener('click', async (e) => {
  const b = e.target.closest('button[data-act]')
  if (!b) return
  const { act, id } = b.dataset,
    j = data.jobs.find((j) => j.id === +id)
  try {
    switch (act) {
      case 'statistics':
        statistics()
        break
      case 'completed':
        modal.close()
        $('#category').selectedIndex = $('#queueFilter').selectedIndex = 0
        $('#search').value = ''
        filter = 'done'
        nav()
        render()
        break
      case 'up':
      case 'down':
        await moveJob(+id, null, act === 'up' ? -1 : 1)
        break
      case 'filter':
        filter = id
        nav()
        render()
        break
      case 'add':
        addDialog()
        break
      case 'edit': {
        const headers = await invoke('headers', { id: j.id })
        addDialog(j)
        $('#headers').value = headers
        if (j.private_headers) $('#modal details').open = true
        break
      }
      case 'details':
        details(j)
        break
      case 'theme':
        localStorage.theme = document.documentElement.classList.toggle('dark') ? 'dark' : 'light'
        break
      case 'settings':
        await settings()
        break
      case 'close':
        modal.close()
        break
      case 'tools':
        showTools()
        break
      case 'inbox':
        await window.showInbox()
        break
      case 'remote':
        await window.showRemote()
        break
      case 'server':
        await window.showServer()
        break
      case 'browse':
      case 'torrent': {
        const paths = await invoke('pick', { kind: act === 'browse' ? 'folder' : 'files' })
        if (paths.length) {
          if (act === 'browse') $('#dir').value = paths[0]
          else if ($('#urls')._addTorrents) $('#urls')._addTorrents(paths)
          else $('#urls').value = [$('#urls').value, ...paths].filter(Boolean).join('\n')
        }
        break
      }
      case 'remove':
      case 'removeSelected':
      case 'removeDone':
        confirmRemoval(Array.from(rows.values(), entry => entry.job).filter(job =>
          act === 'removeDone' ? completedDownload(job) :
          act === 'removeSelected' ? selectedIds.has(job.id) : job.id === +id))
        break
      case 'finish':
      case 'pauseAll':
      case 'resumeAll':
      case 'pause':
      case 'resume':
      case 'open':
      case 'show': {
        const op = act.replace('All', '')
        const ids = id
          ? [+id]
          : data.jobs
              .filter(
                (j) =>
                  inQueue(j) &&
                  (op === 'pause' ? ['running', 'queued'] : ['paused', 'error']).includes(j.status),
              )
              .map((j) => j.id)
        await invoke('control', { ids, op })
        await refresh()
        break
      }
    }
  } catch (e) {
    toast(e)
  }
})
document.addEventListener('keydown', (e) => {
  if (e.ctrlKey && !document.querySelector('dialog[open]')) {
    if (e.key === ',') {
      e.preventDefault()
      settings().catch(toast)
    }
    if (e.key === 'n') {
      e.preventDefault()
      addDialog()
    }
    if (e.key === 'f') {
      e.preventDefault()
      $('#search').focus()
    }
  }
})
update()
refresh()
  .then(async () => {
    const startup = await invoke('startup')
    if (!startup) return
    const [job, headers] = startup
    addDialog()
    $('#urls').value = job.source
    $('#name').value = job.name
    $('#dir').value = job.dir || data.dir
    $('#headers').value = headers
    if (headers && $('#httpEngine')) $('#httpEngine').value = 'http'
    $('#proxy').value = job.proxy
    if (headers || job.proxy) $('#modal details').open = true
  })
  .catch(toast)
$('#power').oncancel = $('#cancelPower').onclick = async e => {
  e.preventDefault()
  try {
    await invoke('cancel_shutdown')
    if ($('#shutdown')) $('#shutdown').checked = false
    await refresh()
  } catch (error) {
    $('#powerText').textContent = String(error)
  }
}
// If the event channel is unavailable, fall back to the old 700 ms cadence so progress never freezes.
let pollMs = 5000
let pollTimer = setInterval(refresh, pollMs)
function pollEvery(ms) {
  if (ms === pollMs) return
  pollMs = ms
  clearInterval(pollTimer)
  pollTimer = setInterval(refresh, pollMs)
}
const listening = window.__TAURI__.event?.listen('queue-changed', ({ payload }) => {
  if (payload > (data.revision || 0)) refresh()
})
if (listening) listening.then(refresh, () => pollEvery(700))
else pollEvery(700)
document.addEventListener('visibilitychange', refresh)
setInterval(() => {
  if (document.hidden) return
  if (data.shutdown_at) updatePower()
  if (data.jobs.some(j => j.retry_at && j.status === 'queued')) render()
  sample()
  monitor()
}, 1000)
