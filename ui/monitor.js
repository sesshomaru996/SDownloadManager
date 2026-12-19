const traces = new Map()
const rate = (n) => bytes(n || 0) + '/s'
const stamp = (n) => (n ? new Date(n).toLocaleString(en ? 'en-GB' : 'vi-VN') : '—')
const queueLabel = (name) => name || t('Mặc định', 'Default')
const priorityLabel = (n) => [t('Thấp', 'Low'), t('Thường', 'Normal'), t('Cao', 'High')][n + 1]
function duration(seconds) {
  const s = Math.ceil(seconds)
  return [Math.floor(s / 3600), Math.floor(s / 60) % 60, s % 60]
    .map((n) => String(n).padStart(2, '0'))
    .join(':')
}
function queueOptions(selected = '') {
  return [...new Set(['', ...(data.prefs.queues || []).map((q) => q.name)])]
    .map(
      (name) =>
        `<option value="${esc(name)}" ${name === selected ? 'selected' : ''}>${esc(queueLabel(name))}</option>`,
    )
    .join('')
}
function queueFields(j) {
  return `<div class="grid">
    <label>${t('Hàng đợi', 'Queue')}<select id="jobQueue">${queueOptions(j?.queue ?? selectedQueue() ?? '')}</select></label>
    <label>${t('Ưu tiên', 'Priority')}<select id="priority">${[1, 0, -1]
      .map(
        (n) =>
          `<option value="${n}" ${n === (j?.priority || 0) ? 'selected' : ''}>${priorityLabel(n)}</option>`,
      )
      .join('')}</select></label>
  </div>`
}
function selectedQueue() {
  return $('#queueFilter').selectedIndex > 0 ? $('#queueFilter').value : null
}
function queueFilter() {
  const select = $('#queueFilter'),
    prior = selectedQueue()
  const html = `<option>${t('Mọi hàng đợi', 'All queues')}</option>` + queueOptions(prior)
  if (select.dataset.options !== html) {
    select.innerHTML = html
    select.dataset.options = html
  }
}
function inQueue(j) {
  return selectedQueue() === null || j.queue === selectedQueue()
}
function waiting(j) {
  return ['queued', 'paused'].includes(j.status)
}
function ordered(jobs) {
  const group = (j) => (['running', 'finishing', 'stopping'].includes(j.status) ? 0 : waiting(j) ? 1 : 2)
  return jobs.sort(
    (a, b) => group(a) - group(b) || (waiting(a) ? b.priority - a.priority || a.position - b.position : 0),
  )
}
function neighbors(j) {
  return ordered(data.jobs.filter((x) => waiting(x) && x.queue === j.queue && x.priority === j.priority))
}
let dragged
async function moveJob(id, target, step) {
  const j = data.jobs.find((x) => x.id === id)
  if (!j || !waiting(j)) return
  const ids = neighbors(j).map((x) => x.id)
  const from = ids.indexOf(id),
    to = step ? from + step : ids.indexOf(target)
  if (to < 0 || to >= ids.length) {
    toast(t('Chỉ sắp xếp trong cùng hàng đợi và mức ưu tiên.', 'Move within the same queue and priority.'))
    return
  }
  if (from === to) return
  ids.splice(from, 1)
  ids.splice(to, 0, id)
  await invoke('reorder', { ids })
  await refresh()
}
function initOrder() {
  const list = $('#list')
  list.ondragstart = (e) => {
    const item = e.target.closest('[data-drag]')
    if (!item) return
    dragged = Number(item.dataset.drag)
    e.dataTransfer.effectAllowed = 'move'
    e.dataTransfer.setData('text/plain', String(dragged))
  }
  list.ondragover = (e) => {
    const item = e.target.closest('[data-drag]')
    if (!dragged || !item) return
    e.preventDefault()
    item.classList.add('drop')
  }
  list.ondragleave = (e) => e.target.closest('[data-drag]')?.classList.remove('drop')
  list.ondragend = () => {
    dragged = null
    render()
  }
  list.ondrop = (e) => {
    e.preventDefault()
    const target = e.target.closest('[data-drag]')
    if (dragged && target) moveJob(dragged, Number(target.dataset.drag)).catch(toast)
  }
}
function sample() {
  const now = Date.now()
  const ids = new Set()
  for (const j of data.jobs) {
    ids.add(j.id)
    if (j.status !== 'running' && j.status !== 'finishing') continue
    const series = traces.get(j.id) || []
    series.push([now, j.speed, j.mode === 'http' ? j.write_speed : j.io_write_speed])
    while (series.length > 1 && now - series[0][0] > 60000) series.shift()
    traces.set(j.id, series)
  }
  for (const id of traces.keys()) if (!ids.has(id)) traces.delete(id)
}
function graph(j) {
  const series = traces.get(j.id) || []
  if (!series.length)
    return `<p class="no-data">${t('Chưa có mẫu tốc độ trong phiên này.', 'No speed samples this session.')}</p>`
  const peak = Math.max(1, ...series.flatMap((s) => s.slice(1)))
  const end = series.at(-1)[0]
  const line = (column) =>
    series.map((s) => `${600 - (end - s[0]) / 100},${94 - (88 * s[column]) / peak}`).join(' ')
  return `<svg viewBox="0 0 600 100" preserveAspectRatio="none" role="img" aria-label="${t('Tốc độ trong 60 giây', 'Speed over 60 seconds')}">
    <path d="M0 6H600M0 50H600M0 94H600" stroke="var(--line)" stroke-width="1"/>
    <polyline points="${line(1)}" stroke="var(--accent)"/>
    <polyline points="${line(2)}" stroke="var(--write)" stroke-dasharray="5 4"/>
  </svg><div class="time-axis"><span>−60 s</span><span>−30 s</span><span>${rate(peak)} ${t('đỉnh', 'peak')}</span></div>`
}
function stageName(j) {
  if (j.status === 'queued' && j.retry_at > Date.now())
    return t('Thử lại sau ', 'Retry in ') + duration((j.retry_at - Date.now()) / 1000)
  if (j.status !== 'running') return statuses[j.status]
  return (
    {
      connecting: t('Đang kết nối', 'Connecting'),
      downloading: t('Đang truyền', 'Transferring'),
      writing: t('Đang ghi tệp', 'Writing file'),
      syncing: t('Đồng bộ xuống đĩa', 'Syncing to disk'),
      saving: t('Đang lưu', 'Saving'),
      throttled: t('Giới hạn tốc độ', 'Throttled'),
    }[j.stage] || statuses[j.status]
  )
}
function panelValues(items) {
  return items.map(([key, value]) => `<div><dt>${key}</dt><dd>${esc(value)}</dd></div>`).join('')
}
async function torrentFiles(j, panel) {
  if (panel.childElementCount) return
  panel.textContent = t('Đang đọc…', 'Loading…')
  try {
    const files = await invoke('torrent_files', { id: j.id })
    if (!files.length) {
      panel.textContent = t('Đang chờ metadata. Hãy chạy tác vụ để lấy danh sách tệp.', 'Waiting for metadata. Start the job to load the file list.')
      setTimeout(() => {
        if (panel.isConnected && modal.open && !panel.hidden) torrentFiles(j, panel)
      }, 2000)
      return
    }
    const selected = new Set(j.files_selected)
    panel.innerHTML = '<div style="max-height:36vh;overflow:auto">' + files.map(f =>
      `<label class="inline"><input type="checkbox" value="${f.index}" ${!selected.size || selected.has(f.index) ? 'checked' : ''}>
      <span style="overflow-wrap:anywhere">${esc(f.path)}</span><span class="spacer"></span><small>${bytes(f.length)}</small></label>`
    ).join('') + `</div><button type="button">${labels.save}</button>`
    const save = panel.querySelector('button')
    save.onclick = async () => {
      const indexes = Array.from(panel.querySelectorAll('input:checked'), el => Number(el.value))
      if (!indexes.length) return toast(t('Chọn ít nhất một tệp', 'Select at least one file'))
      save.disabled = true
      try {
        await invoke('torrent_select', { id: j.id, indexes: indexes.length === files.length ? [] : indexes })
        toast(t('Đã lưu', 'Saved'))
      } catch (e) {
        toast(String(e))
      } finally {
        save.disabled = false
      }
    }
  } catch (e) {
    panel.textContent = String(e)
  }
}
function details(j) {
  const http = j.mode === 'http'
  const lane = data.prefs.queues.find((q) => q.name === j.queue)
  const days = Array.from({ length: 7 }, (_, i) => (i + 1) % 7)
    .filter((i) => lane?.days & (1 << i))
    .map((i) => new Date(2024, 0, 7 + i).toLocaleDateString(en ? 'en-GB' : 'vi-VN', { weekday: 'short' }))
  const engine = {
    http: 'Rust · ureq',
    multi: 'aria2',
    torrent: 'aria2',
    metadata: 'aria2',
    stream: 'FFmpeg',
    remote: 'rclone',
    upload: 'rclone',
    ftp: 'curl',
  }
  dialog(
    labels.details,
    `<div class="monitor" data-job="${j.id}">
    <div class="inline file-head"><div class="file">${icon(fileIcon(j.name))}</div>
      <div><strong>${esc(j.name)}</strong><p>${esc(j.mode.toUpperCase())} · ${esc(queueLabel(j.queue))} · ${priorityLabel(j.priority)}</p></div>
    </div>
    <div id="liveProgress"></div>
    <div class="switcher">
      ${j.mode === 'torrent' && j.status !== 'done' ? `<button type="button" aria-pressed="false" aria-controls="torrentFiles">${t('Chọn tệp', 'Select files')}</button>` : ''}
      <button type="button" aria-pressed="true" aria-controls="activity">${icon('chart-no-axes-column')}${t('Hoạt động', 'Activity')}</button>
      ${http ? `<button type="button" aria-pressed="false" aria-controls="blocks">${icon('network')}${t('Khối tải', 'Blocks')}</button>` : ''}
      <button type="button" aria-pressed="false" aria-controls="properties">${icon('info')}${t('Thông tin tệp', 'File information')}</button>
    </div>
    <section id="activity">
      <div class="trace">
        <div class="trace-legend"><span>${http ? t('Tải xuống', 'Download') : t('Tiến độ', 'Progress')} <b id="readRate"></b></span>
        <span>${http ? t('Ghi tệp', 'File writes') : t('Ghi I/O', 'I/O writes')} <b id="writeRate"></b></span></div>
        <div id="chart"></div>
      </div>
      <dl class="measurements"></dl>
      <small>${
        http
          ? t(
              'Số byte nhận và ghi tính từ lần kết nối này. Ghi tệp không đồng nghĩa với đã đồng bộ xuống đĩa.',
              'Received and written counts cover this connection. File writes do not guarantee a disk flush.',
            )
          : t(
              'Tiến độ dựa trên engine hoặc kích thước tệp. I/O của tiến trình có thể bao gồm ghi ngoài ổ đĩa.',
              'Progress is based on engine or file size. Process I/O may include non-disk writes.',
            )
      }</small>
    </section>
    <section id="torrentFiles" hidden></section>
    <section id="blocks" hidden></section>
    <section id="properties" hidden>
      <div class="inline">${field('checksum', 'Checksum', data.prefs.checksums?.[j.token]?.checksum || '', 'text', 'placeholder="sha256:… / sha1:… / md5:…"')}
      <button type="button" id="saveChecksum">${labels.save}</button><output id="checksumResult"></output></div>
      <dl>${panelValues([
        [t('Nguồn', 'Source'), j.source],
        [t('Thư mục / đường dẫn', 'Folder / path'), j.dir],
        [t('Nhóm', 'Category'), j.category || '—'],
        ['Engine', engine[j.mode] || j.mode],
        [
          t('Lịch bắt đầu', 'Start schedule'),
          days.length ? days.join(', ') + ' · ' + lane.start + ' – ' + lane.end : t('Mọi lúc', 'Any time'),
        ],
        [t('Tạo lúc', 'Added'), stamp(j.created_at)],
        [t('Máy chủ thay thế', 'Mirrors'), j.mirrors.join('\n') || '—'],
        [
          t('Header riêng', 'Private headers'),
          j.private_headers ? t('Có · không hiển thị', 'Yes · hidden') : t('Không', 'No'),
        ],
        ['Proxy', j.proxy ? t('Đã cấu hình', 'Configured') : '—'],
      ])}</dl>
      <dl id="liveMeta"></dl>
    </section>
    <p class="error" role="status"></p>
    <div id="jobActions" class="end"></div>
  </div>`,
  )
  for (const btn of modal.querySelectorAll('.switcher button'))
    btn.onclick = () => {
      if (btn.getAttribute('aria-controls') === 'torrentFiles') torrentFiles(j, $('#torrentFiles'))
      for (const b of modal.querySelectorAll('.switcher button')) {
        b.setAttribute('aria-pressed', b === btn)
        document.getElementById(b.getAttribute('aria-controls')).hidden = b !== btn
      }
    }
  monitor()
}
function monitor() {
  if (!modal.open) return
  if ($('#history')) return historyChart()
  const panel = $('.monitor')
  if (!panel) return
  const j = data.jobs.find((job) => job.id === Number(panel.dataset.job))
  if (!j) return modal.close()
  const http = j.mode === 'http'
  const check = data.prefs.checksums?.[j.token]
  const input = $('#checksum')
  if (input.value === input.defaultValue && check) input.value = input.defaultValue = check.checksum
  $('#checksumResult').textContent = check?.checksum_ok == null ? '' : check.checksum_ok ? '✓' : '✗'
  $('#saveChecksum').onclick = async () => {
    try {
      await invoke('set_checksum', { id: j.id, checksum: val('checksum') })
      toast(t('Đã lưu', 'Saved'))
    } catch (e) { toast(String(e)) }
  }
  const pct = j.status === 'done' ? 100 : j.total ? Math.min(100, (100 * j.bytes) / j.total) : null
  const left = Math.max(0, j.total - j.bytes)
  const capped = !['stream', 'upload'].includes(j.mode)
  const na = t('Không áp dụng', 'Not applicable')
  $('#liveProgress').innerHTML = `<div class="inline"><b class="status ${j.status}">${stageName(j)}</b>
    <span class="spacer"></span>${bytes(j.bytes)} ${j.total ? '/ ' + bytes(j.total) : ''} <strong>${pct === null ? '—' : pct.toFixed(1) + '%'}</strong></div>
    <progress max="100" aria-label="${labels.details}" ${pct === null && j.status === 'running' ? '' : `value="${pct || 0}"`}></progress>`
  if (http) {
    const notes = {
      retry: t('Thử lại bằng một kết nối.', 'Retrying with one connection.'),
      prefix: t('Chỉ giữ phần liên tục từ đầu tệp để tiếp tục an toàn.', 'Only the contiguous prefix is kept for safe resume.'),
      limited: t('Không mở thêm được luồng hợp lệ. Tiếp tục với các luồng đã nhận.', 'Extra range unavailable. Continuing with accepted streams.'),
      size: t('Tệp nhỏ hoặc chưa rõ kích thước.', 'Small file or unknown size.'),
      single: t('Đã chọn một kết nối.', 'Single connection selected.'),
      unsupported: t('Không đủ điều kiện chia an toàn: Range, ETag, mã hóa hoặc header riêng.', 'Cannot safely split: Range, ETag, encoding or custom headers.'),
    }
    const rows = (j.blocks || []).map((b, i) => {
      const state = ['done', 'error'].includes(b.stage) ? statuses[b.stage] : stageName({ ...j, stage: b.stage })
      const span = b.end ? (b.end - 1).toLocaleString() : '…'
      return `<div class="blockRow"><strong>#${i+1}</strong>
        <div><span>${b.start.toLocaleString()} – ${span} B</span>
        <progress aria-label="Block ${i+1}" max="${b.end - b.start || 1}" ${b.end ? `value="${b.written}"` : ''}></progress></div>
        <span>${bytes(b.received)}</span><span>${bytes(b.written)}</span><span>${esc(state)}</span></div>`
    })
    $('#blocks').innerHTML = `<h3>${t('Kết nối đang truyền', 'Active transfers')}: ${j.connections} / ${j.ceiling || (j.adaptive ? data.prefs.connections : 1)}</h3>
      <p>${notes[j.split_note] || ''}</p>
      <div class="blockRow"><b>#</b><b>${t('Vùng byte', 'Byte range')}</b><b>${t('Đã đọc', 'Read')}</b><b>${t('Đã ghi', 'Written')}</b><b>${t('Trạng thái', 'State')}</b></div>
      ${rows.join('') || stageName(j)}`
  }
  $('#readRate').textContent = rate(j.speed)
  $('#writeRate').textContent = rate(http ? j.write_speed : j.io_write_speed)
  $('#chart').innerHTML = graph(j)
  $('.measurements').innerHTML = panelValues([
    [t('Còn lại', 'Remaining'), j.total ? bytes(left) : '—'],
    [t('Thời gian còn lại', 'ETA'), j.speed && left ? duration(left / j.speed) : '—'],
    [
      t('Thời gian chạy', 'Active time'),
      duration(
        (j.elapsed_ms +
          (j.started_at && ['running', 'stopping', 'finishing'].includes(j.status)
            ? Math.max(0, Date.now() - j.started_at)
            : 0)) /
          1000,
      ),
    ],
    [t('Tốc độ đỉnh', 'Peak speed'), rate(j.peak_speed)],
    [http ? t('Đã nhận', 'Received') : t('Đã xử lý', 'Processed'), bytes(http ? j.received : j.bytes)],
    [
      http ? t('Đã ghi tệp', 'Written to file') : t('Đã ghi I/O', 'I/O written'),
      bytes(http ? j.written : j.io_written),
    ],
    [t('Kết nối', 'Connections'), http ? j.connections : j.connections || '—'],
    [t('Lần thử lại', 'Retries'), j.retries + ' / ' + data.prefs.retries],
  ])
  $('#liveMeta').innerHTML = panelValues([
    [t('Số byte hiện tại', 'Current bytes'), j.bytes.toLocaleString(en ? 'en-GB' : 'vi-VN') + ' B'],
    ...(http ? [[t('Đang chờ ghi', 'Pending write'), bytes(Math.max(0, j.received - j.written))]] : []),
    [t('Lần chạy gần nhất', 'Last started'), stamp(j.started_at)],
    [t('Kết thúc', 'Ended'), stamp(j.finished_at)],
    [t('Giới hạn tác vụ', 'Job limit'), j.mode === 'stream' ? na : j.limit ? rate(j.limit * 1024) : '∞'],
    [
      t('Giới hạn tổng', 'Overall limit'),
      !capped ? na : data.prefs.global_limit ? rate(data.prefs.global_limit * 1024) : '∞',
    ],
    [
      t('Hạn mức engine', 'Engine allocation'),
      j.status === 'running' && j.effective_limit ? rate(j.effective_limit * 1024) : '—',
    ],
    [t('Vị trí tiếp tục', 'Resume offset'), http ? bytes(j.offset) : '—'],
    [t('Lần thử tiếp theo', 'Next retry'), stamp(j.retry_at)],
  ])
  const error = $('.monitor .error')
  if (error.textContent !== j.message) error.textContent = j.message
  const actions = $('#jobActions')
  const peers = waiting(j) ? neighbors(j) : []
  const index = peers.indexOf(j)
  const key = [j.status, j.position, index, peers.length].join('/')
  if (actions.dataset.key === key) return
  actions.dataset.key = key
  const action = (act, glyph, label = labels[act], style = '') => button(act, glyph, label, style, j.id)
  actions.innerHTML =
    (waiting(j)
      ? action('up', 'arrow-up', t('Đưa lên', 'Move up'), 'icon') +
        action('down', 'arrow-down', t('Đưa xuống', 'Move down'), 'icon')
      : '') +
    (j.status === 'done' ? action('open', 'file') : '') +
    action('show', 'folder-open') +
    (['paused', 'error'].includes(j.status)
      ? (j.mode === 'http'
          ? action('refresh-address', 'link', t('Cập nhật địa chỉ tải', 'Refresh address'))
          : '') +
        action('edit', 'pencil') +
        action('resume', 'play', labels.resume, 'primary')
      : ['queued', 'running'].includes(j.status)
        ? (j.mode === 'stream' && j.status === 'running' ? action('finish', 'check') : '') +
          action('pause', 'pause', labels.pause, 'primary')
        : '')
  const address = actions.querySelector('[data-act=refresh-address]')
  if (address) {
    address.onclick = async (event) => {
      event.stopPropagation()
      const source = (await askText({ title: t('Cập nhật địa chỉ tải', 'Refresh address'), label: t('Liên kết mới của cùng tệp', 'New link for the same file'), value: j.source, ok: t('Cập nhật', 'Update') })).value
      if (!source || source === j.source) return
      try {
        let headers = await invoke('headers', { id: j.id })
        const oldUrl = new URL(j.source)
        const next = new URL(source)
        if (oldUrl.hostname !== next.hostname || (oldUrl.protocol === 'https:' && next.protocol === 'http:'))
          headers = headers.split('\n').filter((line) => !/^\s*(cookie|authorization)\s*:/i.test(line)).join('\n')
        await invoke('edit', { job: { ...j, source, headers } })
        await refresh()
        const updated = data.jobs.find((item) => item.id === j.id)
        if (updated && address.isConnected && modal.open) details(updated)
      } catch (error) {
        toast(String(error))
      }
    }
  }
  if (waiting(j)) {
    actions.querySelector('[data-act=up]').disabled = index <= 0
    actions.querySelector('[data-act=down]').disabled = index >= peers.length - 1
  }
}
function historyChart() {
  const days = Array.from({ length: 7 }, (_, i) => {
    const date = new Date()
    date.setHours(0, 0, 0, 0)
    date.setDate(date.getDate() - 6 + i)
    const end = new Date(date)
    end.setDate(date.getDate() + 1)
    const jobs = data.jobs.filter(
      (j) => j.status === 'done' && j.mode !== 'upload' && j.finished_at >= date && j.finished_at < end,
    )
    const key = date.getFullYear() * 10000 + (date.getMonth() + 1) * 100 + date.getDate()
    const { http, external } = data.traffic?.[key] || { http: 0, external: 0 }
    return {
      http,
      external,
      label: date.toLocaleDateString(en ? 'en-GB' : 'vi-VN', { day: '2-digit', month: '2-digit' }),
      count: jobs.length,
      total: http + external,
    }
  })
  const max = Math.max(1, ...days.map((d) => d.total))
  const sum = (key) => days.reduce((s, d) => s + d[key], 0)
  $('#history').innerHTML =
    `<h3>${bytes(sum('total'))} · ${sum('count')} ${t('lượt hoàn tất', 'completed')}</h3>
    <p>HTTP · ${bytes(sum('http'))} &nbsp; / &nbsp; ${t('Engine khác', 'Other engines')} ≈ ${bytes(sum('external'))}</p>` +
    days
      .map(
        (d) =>
          `<div class="inline">${d.label}<progress value="${d.total}" max="${max}" aria-label="${d.label}"></progress><span>${bytes(d.total)} · ${d.count}</span></div>`,
      )
      .join('')
}
function statistics() {
  dialog(
    t('Thống kê · 7 ngày', 'Statistics · 7 days'),
    `<div id="history"></div>
    <p>${t('Theo ngày: dữ liệu tải và số lượt hoàn tất còn trong danh sách. HTTP tính cả dữ liệu nhận lại; engine khác ước tính theo tiến độ, không phải lưu lượng mạng thực tế.', 'Daily volume and completed downloads still listed. HTTP counts repeated bytes; other engines estimate from progress, not actual wire traffic.')}</p>
    <div class="end">${button('completed', 'history', t('Lịch sử tải xuống', 'Download history'))}</div>`,
  )
  historyChart()
}
