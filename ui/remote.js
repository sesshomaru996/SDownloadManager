window.showRemote = function () {
  const d = document.createElement('dialog')
  d.id = 'remote-browser'
  d.setAttribute('aria-labelledby', 'remote-heading')
  const glyph = (name) => `<svg aria-hidden="true"><use href="icons.svg#${name}"></use></svg>`
  const actions = {
    mkdir: t('Thư mục mới', 'New folder'),
    rename: t('Đổi tên', 'Rename'),
    copy: t('Tạo bản sao', 'Duplicate'),
    download: t('Tải xuống', 'Download'),
    files: t('Tải tệp lên', 'Upload files'),
    folder: t('Tải thư mục lên', 'Upload folder'),
    close: t('Đóng', 'Close'),
    refresh: t('Làm mới', 'Refresh'),
    up: t('Thư mục cha', 'Parent folder'),
  }
  const button = (key, icon, showText = false) =>
    `<button data-op="${key}" title="${actions[key]}" aria-label="${actions[key]}" class="${showText ? '' : 'icon'}">${glyph(icon)}${showText ? actions[key] : ''}</button>`
  const searchHint = t('Tìm trong thư mục', 'Search folder')
  d.innerHTML = `<style>
    #remote-browser{width:min(920px,96vw)}
    #remote-browser .rf{display:flex;align-items:center;gap:8px;flex-wrap:wrap;margin-bottom:10px}
    #remote-browser fieldset{border:none;padding:0;min-width:0;margin:0}
    #remote-browser select,#remote-browser input{margin:0;flex:1}
    #remote-browser h2{margin:0 auto 0 0}
    #remote-browser .rf-list{height:min(41vh,390px);overflow:auto;border:1px solid var(--line);border-radius:12px}
    #remote-browser .rf-entry{display:flex;align-items:center;gap:4px;padding:4px 8px;border-bottom:1px solid var(--line)}
    #remote-browser .rf-entry:last-child{border:0}
    #remote-browser .rf-name{flex:1;min-width:0;display:flex;align-items:center;justify-content:start;gap:10px;padding:8px;border:0}
    #remote-browser .rf-name span{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
    #remote-browser .rf-name svg,#remote-browser .rf-path{color:var(--accent)}
    #remote-browser .rf-path{flex:1;overflow-wrap:anywhere;font-weight:600}
    #remote-browser .rf-note{color:var(--muted);font-size:13px;overflow-wrap:anywhere}
    #remote-browser [role=status]{margin:12px 0 0;white-space:pre-line;max-height:110px;overflow:auto}
    #remote-browser .rf-note.failure{color:var(--danger)}
  </style>
  <div class="rf"><h2 id="remote-heading">${t('Tệp từ xa', 'Remote files')}</h2>${button('refresh', 'refresh-cw')}${button('close', 'x')}</div>
  <fieldset disabled>
    <div class="rf"><select aria-label="Remote"></select><input type="search" placeholder="${searchHint}" aria-label="${searchHint}"></div>
    <div class="rf">${button('up', 'arrow-up')}<span class="rf-path"></span>${button('mkdir', 'plus', true)}${button('files', 'file', true)}${button('folder', 'folder-open', true)}</div>
    <div class="rf-list"></div>
  </fieldset>
  <p class="rf-note" role="status"></p>`
  document.body.append(d)
  d.onclose = () => d.remove()
  d.showModal()
  const find = (s) => d.querySelector(s)
  const select = find('select'),
    search = find('input'),
    list = find('.rf-list'),
    status = find('[role=status]')
  const tool = (op, input = '') => invoke('tool', { op, input, out: '', files: [] })
  let path = [],
    entries = [],
    busy = false
  const location = () => select.value + path.join('/')
  function child(name) {
    if (!name || name.trim() !== name || name === '.' || name === '..' || /[\\/:\x00-\x1f]/.test(name)) {
      throw Error(t('Tên không được hỗ trợ', 'Unsupported name'))
    }
    return location() + (path.length ? '/' : '') + name
  }
  const cacheKey = 'flux.remote.recent'
  let cache = []
  try {
    cache = JSON.parse(localStorage.getItem(cacheKey) || '[]').filter((x) => Date.now() - x.time < 86400000)
    localStorage.setItem(cacheKey, JSON.stringify(cache))
  } catch {}
  function remember() {
    cache = cache.filter((c) => c.dir !== location()).slice(0, 9)
    if (entries.length <= 500) cache.unshift({ dir: location(), time: Date.now(), entries })
    try {
      localStorage.setItem(cacheKey, JSON.stringify(cache))
    } catch {}
  }
  function message(text, error = false) {
    status.classList.toggle('failure', error)
    status.textContent = text
  }
  async function perform(fn) {
    if (busy) return
    busy = true
    find('fieldset').disabled = find('[data-op=refresh]').disabled = true
    message(t('Đang xử lý…', 'Working…'))
    try {
      await fn()
    } catch (e) {
      message(String(e), true)
    } finally {
      busy = false
      find('fieldset').disabled = !select.value
      find('[data-op=refresh]').disabled = false
    }
  }
  function render() {
    const query = search.value.toLowerCase()
    list.innerHTML =
      entries
        .map(({ Name, Size, IsDir }, i) => {
          if (!Name.toLowerCase().includes(query)) return ''
          const tag = IsDir ? 'button' : 'div'
          const size = IsDir || Size < 0 ? '' : Size.toLocaleString() + ' B'
          return `<div class="rf-entry" data-index="${i}">
        <${tag} class="rf-name" ${IsDir ? 'data-op="open"' : ''}>${glyph(IsDir ? 'folder-open' : 'file')}<span>${esc(Name)}</span></${tag}>
        <span class="rf-note">${size}</span>
        ${button('download', 'download')}${button('rename', 'pencil')}${button('copy', 'files')}
      </div>`
        })
        .join('') || `<p class="rf-note" style="text-align:center">${t('Không có mục nào', 'No items')}</p>`
    list.scrollTop = 0
  }
  async function load() {
    search.value = ''
    find('.rf-path').textContent = location()
    find('[data-op=up]').disabled = !path.length
    const cached = cache.find((c) => c.dir === location())
    entries = cached?.entries || []
    render()
    if (cached) message(t('Đang làm mới bản lưu…', 'Refreshing cached listing…'))
    try {
      entries = JSON.parse(await tool('list', location()))
        .map(({ Name, Size, IsDir }) => ({ Name, Size, IsDir }))
        .sort((a, b) => Number(b.IsDir) - Number(a.IsDir) || a.Name.localeCompare(b.Name))
      remember()
      render()
      message(
        entries.length +
          t(
            ' mục · Có thể dùng lại danh sách cục bộ trong 24 giờ.',
            ' items · Local listings can be reused for 24 hours.',
          ),
      )
    } catch (e) {
      message((cached ? t('Đang dùng bản lưu. ', 'Using cached listing. ') : '') + String(e), true)
    }
  }
  async function refresh() {
    const previous = select.value
    const remotes = (await tool('remotes')).split(/\r?\n/).filter(Boolean)
    select.replaceChildren(...remotes.map((name) => new Option(name, name)))
    if (remotes.includes(previous)) select.value = previous
    else path = []
    if (!select.value) {
      list.textContent = find('.rf-path').textContent = ''
      message(
        t(
          'Chưa có kết nối. Tại thư mục FluxDown, chạy .\\rclone.exe config để thêm FTP, FTPS, WebDAV hoặc SFTP, rồi bấm Làm mới.',
          'No connections. In the FluxDown folder, run .\\rclone.exe config to add FTP, FTPS, WebDAV or SFTP, then refresh.',
        ),
      )
    } else await load()
  }
  function ask(op, name) {
    const form = document.createElement('dialog')
    form.innerHTML = `<form method="dialog"><label>${actions[op]}<input required autofocus></label><div class="end"><button value="cancel" formnovalidate type="button">${t('Hủy', 'Cancel')}</button><button class="primary" value="yes">${actions[op]}</button></div></form>`
    const input = form.querySelector('input')
    input.value = op === 'copy' ? 'Copy - ' + name : name
    form.querySelector('button').onclick = () => form.close()
    document.body.append(form)
    return new Promise((resolve) => {
      form.onclose = () => {
        form.remove()
        resolve(form.returnValue === 'yes' ? input.value : '')
      }
      form.showModal()
      input.select()
    })
  }
  async function queue(op, name) {
    const download = op === 'download'
    if (download)
      message(
        t(
          'Chọn thư mục chứa. Mỗi tác vụ tạo một thư mục con.',
          'Select a destination. Each task creates a subfolder.',
        ),
      )
    const paths = await invoke('pick', { kind: op === 'files' ? 'files' : 'folder' })
    if (!paths.length || !d.open) return message('')
    const jobs = paths.map((dir) => {
      const local = dir.split(/[\\/]/).pop()
      if (!download && !local) throw Error(t('Không tải lên cả ổ đĩa', 'Cannot upload a whole drive'))
      return {
        dir,
        mode: download ? 'remote' : 'upload',
        category: 'Remote',
        name: download ? name : local,
        source: download ? child(name) : op === 'folder' ? child(local) : location(),
      }
    })
    await invoke('add', { jobs })
    message(
      t('Đã thêm vào hàng đợi. Làm mới sau khi truyền xong.', 'Queued. Refresh after transfer completes.'),
    )
  }
  search.oninput = render
  select.onchange = () =>
    perform(async () => {
      path = []
      await load()
    })
  d.onclick = (e) => {
    const op = e.target.closest('[data-op]')?.dataset.op
    if (!op) return
    if (op === 'close') return d.close()
    const name = entries[e.target.closest('[data-index]')?.dataset.index]?.Name || ''
    perform(async () => {
      if (op === 'refresh') return refresh()
      if (op === 'open') {
        child(name)
        path.push(name)
      } else if (op === 'up') path.pop()
      else if (['files', 'folder', 'download'].includes(op)) return queue(op, name)
      else {
        const target = await ask(op, name)
        if (!target || !d.open) return message('')
        await invoke('remote_action', { op, dir: location(), source: name, name: target })
      }
      await load()
    })
  }
  perform(refresh)
}
