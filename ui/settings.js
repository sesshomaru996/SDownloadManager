async function settings() {
  const desktop = await invoke('desktop_settings')
  if (document.querySelector('dialog[open]')) return
  const p = data.prefs
  const pages = {
    general: ['settings-2', t('Chung', 'General')],
    queue: ['sliders-horizontal', t('Hàng đợi', 'Queue')],
    schedule: ['clock-3', t('Lịch tải', 'Scheduler')],
    network: ['network', t('Băng thông', 'Bandwidth')],
    windows: ['layout-grid', 'Windows'],
    rules: ['list-filter', t('Quy tắc theo trang', 'Site rules')],
    integration: ['globe', t('Kết nối', 'Integration')],
  }
  const number = (key, label, value, max, min = 0) =>
    field(key, label, value, 'number', `required min="${min}" max="${max}"`)
  const toggle = (key, label) =>
    `<label class="option"><input type="checkbox" id="${key}" ${(p[key] ?? desktop[key]) ? 'checked' : ''}>${label}</label>`
  const extras = desktopExtras(p, toggle)
  Object.assign(pages, extras.pages)
  const nav = Object.entries(pages)
    .map(
      ([id, [glyph, label]]) =>
        `<button type="button" data-page="${id}" aria-controls="${id}">${icon(glyph)}${label}</button>`,
    )
    .join('')
  form(
    labels.settings,
    `
    <div class="preferences">
      <nav aria-label="${labels.settings}">${nav}</nav>
      <div class="panels">
        ${extras.html}
        <section id="general">
          <h3>${t('Thư mục tải xuống', 'Download folder')}</h3>
          ${folder(data.dir)}
          <p>${t('Thay đổi chỉ áp dụng cho tác vụ mới.', 'Only applies to new tasks.')}</p>
          ${toggle('organize', t('Tự tạo thư mục con theo loại tệp', 'Organize downloads into subfolders by type'))}
          <p>Video · Music · Archives · Documents · Images</p>
          <h3>${t('Giao diện', 'Appearance')}</h3>
          <div class="grid">
            <label>${t('Ngôn ngữ', 'Language')}<select id="lang"><option value="vi">Tiếng Việt</option><option value="en">English</option></select></label>
            <label>${t('Chủ đề', 'Theme')}<select id="theme"><option value="light">${t('Sáng', 'Light')}</option><option value="dark">${t('Tối', 'Dark')}</option></select></label>
          </div>
          <p>Ctrl + N · ${labels.add} &nbsp; / &nbsp; Ctrl + F · ${t('Tìm kiếm', 'Search')} &nbsp; / &nbsp; Ctrl + , · ${labels.settings}</p>
        </section>
        <section id="queue" hidden>
          <h3>${t('Tải đồng thời', 'Concurrent downloads')}</h3>
          <div class="grid">
            ${number('parallel', t('Tổng số tác vụ', 'Total jobs'), data.parallel > 128 ? 0 : data.parallel, 128)}
            ${number('per_host', t('Mỗi máy chủ HTTP(S)', 'Per HTTP(S) host'), p.per_host, 128)}
          </div>
          <p>${t('0 = không giới hạn. Không dừng các tác vụ đang chạy.', '0 = unlimited. Running jobs are not stopped.')}</p>
          <h3>${t('Mặc định tải xuống', 'Download defaults')}</h3>
          <label>${t('Chế độ', 'Mode')}<select id="defaultMode">
            <option value="auto">${t('Tự nhận diện', 'Automatic')}</option>
            <option value="http">HTTP / FTP · ${t('1 luồng', 'single')}</option>
            <option value="adaptive">${t('HTTP đa luồng thích ứng', 'Adaptive HTTP')}</option>
            <option value="multi">${t('HTTP phân đoạn', 'Segmented HTTP')} · aria2</option>
          </select></label>
          <div class="grid">
            ${number('connections', t('Tối đa kết nối / tệp', 'Max connections / file'), p.connections, 16, 1)}
            ${number('rate', t('KB/s mỗi tác vụ · 0 = ∞', 'KB/s per job · 0 = ∞'), p.limit, 4294967295)}
          </div>
          ${toggle('paused', t('Tạm dừng ngay khi thêm tải xuống', 'Start new downloads paused'))}
          ${toggle('resume', t('Khi mở lại, tiếp tục tải các mục đang chạy hoặc chờ', 'Resume active and queued downloads on launch'))}
          ${toggle('dedupe', t('Bỏ qua URL trùng trong cùng thư mục nếu chưa tải xong', 'Skip unfinished duplicates with the same URL and folder'))}
        </section>
        <section id="network" hidden>
          <h3>${t('Giới hạn băng thông', 'Bandwidth limit')}</h3>
          ${number('global_limit', t('Tổng KB/s · 0 = không giới hạn', 'Combined KB/s · 0 = unlimited'), p.global_limit, 4294967295)}
          <p>${t('HTTP chia sẻ băng thông còn lại. aria2, FTP và rclone nhận hạn mức khi bắt đầu; hãy tạm dừng các tác vụ này trước khi đổi tổng. Không giới hạn FFmpeg và tải lên.', 'HTTP shares the remaining budget. Pause aria2, FTP and rclone downloads before changing the cap; their share is set at launch. Excludes FFmpeg and uploads.')}</p>
          <h3>${t('Tự động thử lại', 'Automatic retries')}</h3>
          <div class="grid">
            ${number('retries', t('Số lần · 0 = tắt', 'Attempts · 0 = off'), p.retries, 10)}
            ${number('retry_delay', t('Chờ ban đầu (giây)', 'Initial delay (seconds)'), p.retry_delay, 3600, 1)}
          </div>
          <p>${t('Khi gặp lỗi tạm thời, mỗi lần thử sẽ tăng gấp đôi thời gian chờ, tối đa một giờ.', 'For transient errors the delay doubles after each retry, up to one hour.')}</p>
        </section>
        <section id="schedule" hidden>
          <h3>${t('Hàng đợi và lịch tải', 'Queues and schedules')}</h3>
          <p>${t('Chọn ngày cho phép bắt đầu tải theo giờ máy tính. Không chọn ngày = luôn chạy. Giờ bắt đầu bằng giờ kết thúc = cả ngày. Không dừng tác vụ đang chạy.', 'Select permitted start days in local time. No days = always. Equal times = all day. Existing transfers continue.')}</p>
          <div id="lanes"></div>
          <button type="button" id="newQueue">${icon('plus')}${t('Thêm hàng đợi', 'Add queue')}</button>
        </section>
        <section id="windows" hidden>
          <h3>${t('Khởi động và khay hệ thống', 'Startup and system tray')}</h3>
          ${toggle('startup', t('Mở S Download Manager khi đăng nhập Windows', 'Launch S Download Manager at sign-in'))}
          ${toggle('minimize', t('Ẩn vào khay khi thu nhỏ', 'Minimize to tray'))}
          ${toggle('close', t('Tiếp tục chạy trong khay khi đóng cửa sổ', 'Keep running in tray when closing the window'))}
          <h3>${t('Sau khi hoàn tất', 'On completion')}</h3>
          ${toggle('notify', t('Hiện thông báo bật lên của Windows', 'Show Windows notification popup'))}
          ${toggle('auto_open', t('Tự mở tệp theo đuôi bên dưới', 'Automatically open the following file types'))}
          ${field('open_types', t('Đuôi tệp được mở', 'Open extensions'), p.open_types)}
          <p>${t('Chỉ thêm loại tệp tin cậy. EXE có thể chạy chương trình. Không áp dụng cho thư mục, torrent và tải lên.', 'Use trusted types only. EXE can run programs. Excludes folders, torrents and uploads.')}</p>
          ${toggle('shutdown', t('Tắt máy khi tất cả tác vụ thành công (chỉ phiên này)', 'Shut down after all jobs succeed (this session only)'))}
          <p>${t('Có 60 giây để hủy. Tác vụ lỗi hoặc tạm dừng sẽ ngăn tắt máy.', 'You have 60 seconds to cancel. Failed or paused jobs prevent shutdown.')}</p>
          <p>${t('Thoát hoàn toàn bằng menu biểu tượng S Download Manager trong khay hệ thống. Lịch tải chỉ hoạt động khi ứng dụng đang chạy.', 'Exit from the S Download Manager tray menu. Schedules only work while the app is running.')}</p>
        </section>
        <section id="rules" hidden>
          <h3>${pages.rules[1]}</h3>
          <p>${t('Khi thêm thủ công, dùng quy tắc khớp đầu tiên. Đặt * cuối danh sách để áp dụng cho các trang còn lại. Không lưu mật khẩu ở đây.', 'Manual downloads use the first match. Use * last for remaining sites. Do not store passwords here.')}</p>
          <div id="ruleRows"></div>
          <button type="button" id="newRule">${icon('plus')}${t('Thêm quy tắc', 'Add rule')}</button>
        </section>
        <section id="integration" hidden>
          <h3>Google Chrome</h3>
          ${number('capture_min_size', t('Kích thước tối thiểu (KB)', 'Minimum capture size (KB)'), p.capture_min_size, Number.MAX_SAFE_INTEGER)}
          ${toggle('capture_auto_start', t('Luôn tải ngay, không hỏi lại', 'Always download without asking'))}
          ${field('capture_types', t('Đuôi tự bắt tải · ví dụ zip, rar, mp4', 'Capture extensions · e.g. zip, rar, mp4'), p.capture_types)}
          <p>${t('Bật bắt tải trong tiện ích Chrome ở chế độ Native. Để trống để dùng danh sách của tiện ích.', 'Enable automatic capture in Chrome Native mode. Leave blank to use the extension list.')}</p>
          <p>${t('Mở chrome://extensions, bật Chế độ dành cho nhà phát triển, chọn Tải tiện ích đã giải nén và chọn thư mục extension.', 'Open chrome://extensions, enable Developer mode, select Load unpacked and choose the extension folder.')}</p>
          <button type="button" id="openExtension">${icon('folder-open')}${t('Mở thư mục tiện ích', 'Open extension folder')}</button>
          <p>${t('Đăng ký Native Messaging cho tài khoản Windows này để Chrome gửi liên kết trực tiếp. Không cần bật chia sẻ HTTP. Đăng ký có hiệu lực ngay.', 'Register Native Messaging for this Windows user to send links directly without HTTP sharing. Changes take effect immediately.')}</p>
          <p role="status" id="bridgeStatus"></p>
          <div class="inline"><button type="button" id="bridge" disabled>Native Messaging</button>
          ${button('server', 'server', t('Duyệt yêu cầu', 'Review requests'))}</div>
          <h3>${labels.remote}</h3>
          <p>FTP · FTPS · SFTP · WebDAV</p>
          ${button('remote', 'cloud', t('Quản lý máy chủ', 'Manage servers'))}
        </section>
      </div>
    </div>`,
    labels.save,
    async () => {
      const rules = Array.from(modal.querySelectorAll('.siteRule'), (row) =>
        Array.from(row.querySelectorAll('input'), (input) => input.value.trim()).join(' | '),
      ).join('\n')
      readRules(rules)
      const extensions = id => val(id).toLowerCase().split(/[\s,;]+/).map(x => x.replace(/^\./, '')).filter(Boolean).join(',')
      const prefs = {
        ...extras.read(),
        capture_min_size: +val('capture_min_size'),
        capture_auto_start: $('#capture_auto_start').checked,
        capture_types: extensions('capture_types'),
        open_types: extensions('open_types'),
        auto_open: $('#auto_open').checked,
        shutdown: $('#shutdown').checked,
        mode: val('defaultMode'),
        limit: +val('rate'),
        connections: +val('connections'),
        per_host: +val('per_host'),
        paused: $('#paused').checked,
        resume: $('#resume').checked,
        dedupe: $('#dedupe').checked,
        organize: $('#organize').checked,
        retries: +val('retries'),
        retry_delay: +val('retry_delay'),
        global_limit: +val('global_limit'),
        queues: Array.from(modal.querySelectorAll('#lanes fieldset'), readLane),
      }
      await invoke('configure', { dir: val('dir'), parallel: +val('parallel'), prefs })
      const next = { english: val('lang') === 'en' }
      for (const key of ['startup', 'minimize', 'close', 'notify']) next[key] = $('#' + key).checked
      if (Object.keys(next).some((key) => desktop[key] !== next[key])) {
        await invoke('desktop_settings', { settings: next })
      }
      localStorage.rules = rules
      localStorage.theme = val('theme')
      document.documentElement.classList.toggle('dark', val('theme') === 'dark')
      localStorage.lang = val('lang')
      if (en !== (val('lang') === 'en')) location.reload()
    },
  )
  extras.mount()
  $('#lang').value = en ? 'en' : 'vi'
  $('#theme').value = localStorage.theme || 'light'
  $('#defaultMode').value = p.mode
  const show = (id) => {
    for (const item of modal.querySelectorAll('[data-page]')) {
      const active = item.dataset.page === id
      item.setAttribute('aria-pressed', active)
      $('#' + item.dataset.page).hidden = !active
    }
    $('.panels').scrollTop = 0
  }
  for (const item of modal.querySelectorAll('[data-page]')) item.onclick = () => show(item.dataset.page)
  show('general')
  addLane(p.queues.find((q) => !q.name) || { name: '' })
  p.queues.filter((q) => q.name).forEach(addLane)
  $('#newQueue').onclick = () => addLane().querySelector('input').focus()
  const bridge = $('#bridge'),
    note = $('#bridgeStatus')
  async function register(op) {
    bridge.disabled = true
    try {
      const status = await invoke('native_bridge', { op })
      window.updateNativeInbox(status)
      note.textContent = status.installed
        ? t('Đã đăng ký', 'Registered')
        : t('Chưa đăng ký', 'Not registered')
      bridge.textContent = status.installed ? t('Gỡ đăng ký', 'Unregister') : t('Đăng ký', 'Register')
      bridge.onclick = () => register(status.installed ? 'uninstall' : 'install')
      bridge.disabled = false
    } catch (e) {
      note.textContent = String(e)
      bridge.disabled = false
      bridge.textContent = t('Thử lại', 'Retry')
      bridge.onclick = () => register('status')
    }
  }
  register('status')
  modal.querySelector('form').addEventListener(
    'invalid',
    (e) => {
      const section = e.target.closest('section')
      if (section.hidden) show(section.id)
    },
    true,
  )
  $('#openExtension').onclick = () => invoke('open_extension').catch(toast)
  function addRule(rule = {}) {
    const row = document.createElement('div')
    row.className = 'siteRule'
    row.innerHTML = `
      <label>${t('Tên miền', 'Hostname')}<input required pattern="[^\\s\\/\\|:]+" placeholder="example.org" value="${esc(rule.host)}"></label>
      <label>${t('Nhóm', 'Category')}<input pattern="[^\\|]*" value="${esc(rule.category)}"></label>
      <label>KB/s<input type="number" required min="0" max="4294967295" value="${rule.limit || 0}"></label>
      <label>Proxy<input type="url" pattern="[^\\|]*" placeholder="socks5://localhost:1080" value="${esc(rule.proxy)}"></label>
      <button type="button" class="icon" aria-label="${t('Xóa quy tắc', 'Remove rule')}">${icon('trash-2')}</button>`
    row.querySelector('button').onclick = () => row.remove()
    $('#ruleRows').append(row)
    return row
  }
  readRules(localStorage.rules || '').forEach(addRule)
  $('#newRule').onclick = () => addRule().querySelector('input').focus()
}

function addLane(lane = {}) {
  const fixed = lane.name === ''
  const row = document.createElement('fieldset')
  const days = en ? ['Mo', 'Tu', 'We', 'Th', 'Fr', 'Sa', 'Su'] : ['T2', 'T3', 'T4', 'T5', 'T6', 'T7', 'CN']
  row.innerHTML = `
    <div class="inline">
      <label>${t('Hàng đợi', 'Queue')}<input name="lane" maxlength="64" ${fixed ? 'readonly' : 'required pattern=".*\\S.*"'} value="${esc(fixed ? queueLabel('') : lane.name)}"></label>
      <label>${t('Đồng thời · 0 = ∞', 'Concurrent · 0 = ∞')}<input name="parallel" type="number" min="0" max="128" required value="${lane.parallel || 0}"></label>
      ${fixed ? '' : `<button type="button" class="icon" aria-label="${t('Xóa hàng đợi', 'Delete queue')}">${icon('trash-2')}</button>`}
    </div>
    <div class="week">${days
      .map((day, index) => {
        const bit = 1 << ((index + 1) % 7)
        return `<label>${day}<input type="checkbox" value="${bit}" ${lane.days & bit ? 'checked' : ''}></label>`
      })
      .join('')}</div>
    <div class="grid">
      <label>${t('Bắt đầu', 'Start')}<input name="start" required type="time" value="${esc(lane.start || '00:00')}"></label>
      <label>${t('Kết thúc', 'End')}<input name="end" required type="time" value="${esc(lane.end || '00:00')}"></label>
    </div>`
  if (!fixed) row.querySelector('button').onclick = () => row.remove()
  $('#lanes').append(row)
  return row
}
function readLane(row) {
  const { lane, parallel, start, end } = row.elements
  return {
    name: lane.readOnly ? '' : lane.value.trim(),
    parallel: +parallel.value,
    start: start.value,
    end: end.value,
    days: Array.from(row.querySelectorAll(':checked')).reduce((mask, day) => mask | Number(day.value), 0),
  }
}
