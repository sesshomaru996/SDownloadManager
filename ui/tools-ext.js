const installingTools = new Map()

function bindExternalTools(paths) {
  const page = $('#externalTools')
  const names = { ytdlp: 'yt-dlp', ffmpeg: 'FFmpeg' }
  const sources = {
    tools: t('Đã cài trong ứng dụng', 'Installed in app'),
    prefs: t('Đường dẫn tự chọn', 'Custom path'),
    path: t('Tìm thấy trên PATH', 'Found on PATH'),
  }
  const original = { ...paths }
  let status
  function render() {
    const runtime = [status.node && 'Node', status.deno && 'Deno'].filter(Boolean).join(', ')
    page.innerHTML = Object.entries(names).map(([tool, name]) => {
      const info = status[tool], key = tool + '_path', busy = installingTools.has(tool)
      const version = info ? info.version || t('Không đọc được phiên bản', 'Version unavailable') : t('Chưa cài', 'Not installed')
      const pending = paths[key] !== original[key]
      return `<article data-tool="${tool}">
        <h3>${name}</h3>
        <p>${esc(version)}
          ${info ? `<small>${sources[info.source]} · ${esc(info.path)}</small>` : ''}
          ${pending ? `<small>${t('Sau khi lưu', 'After saving')}: ${esc(paths[key] || t('Tự động', 'Automatic'))}</small>` : ''}
        </p>
        ${busy ? `<progress aria-label="${name}"></progress><p role="status"></p>` : ''}
        <div>${busy ? `<button type="button" data-action="cancel">${t('Hủy tải', 'Cancel download')}</button>` :
          `<button type="button" class="primary" data-action="install">${icon('download')}${info ? t('Cập nhật', 'Update') : t('Cài', 'Install')}</button>
           <button type="button" data-action="pick">${icon('folder-open')}${t('Chọn đường dẫn…', 'Choose path…')}</button>
           ${paths[key] ? `<button type="button" data-action="auto">${t('Tự động', 'Automatic')}</button>` : ''}`}
        </div>
      </article>`
    }).join('') + `<p>${t('Runtime JavaScript', 'JavaScript runtime')} (Node/Deno): <b>${runtime || t('Không có', 'Not found')}</b> · ${t('Cần cho YouTube', 'Required for YouTube')}</p>
      <p>${t('Cài và cập nhật chỉ ghi vào thư mục tools của ứng dụng. Đường dẫn tự chọn được ưu tiên sau khi lưu.', 'Install and update only write to the app’s tools folder. Custom paths take priority after saving.')}</p>`
    for (const [tool, progress] of installingTools) updateProgress(tool, progress)
  }
  function updateProgress(tool, { done, total }) {
    const card = page.querySelector(`[data-tool="${tool}"]`)
    const bar = card?.querySelector('progress')
    if (!bar) return
    if (total) bar.value = done / total
    card.querySelector('[role=status]').textContent = total ? bytes(done) + ' / ' + bytes(total) : t('Đang kết nối…', 'Connecting…')
  }
  async function refreshTools() {
    if (status) render()
    try {
      status = await invoke('tool_status')
      render()
    } catch (error) {
      page.textContent = String(error)
    }
  }
  page.innerHTML = `<p role="status">${t('Đang kiểm tra…', 'Checking…')}</p>`
  page.addEventListener('tools-changed', refreshTools)
  page.addEventListener('tool-progress', e => updateProgress(e.detail.tool, e.detail))
  page.onclick = async e => {
    const button = e.target.closest('[data-action]')
    if (!button) return
    const tool = button.closest('article').dataset.tool, key = tool + '_path'
    const action = button.dataset.action
    try {
      if (action === 'cancel') {
        await invoke('cancel_tool', { tool })
        button.textContent = t('Đang hủy…', 'Cancelling…')
        button.disabled = true
        return
      }
      if (action === 'install') {
        installingTools.set(tool, {})
        render()
        let unlisten
        try {
          unlisten = await window.__TAURI__.event.listen('tool-progress', ({ payload }) => {
            if (payload.tool !== tool || !installingTools.has(tool)) return
            installingTools.set(tool, payload)
            $('#externalTools')?.dispatchEvent(new CustomEvent('tool-progress', { detail: payload }))
          })
          const args = tool === 'ytdlp' ? { progress: new window.__TAURI__.core.Channel() } : {}
          await invoke('install_' + tool, args)
          toast(names[tool] + ' · ' + t('Đã cài trong ứng dụng', 'Installed in app'))
        } finally {
          unlisten?.()
          installingTools.delete(tool)
          $('#externalTools')?.dispatchEvent(new Event('tools-changed'))
        }
      } else {
        if (action === 'pick') {
          const [path] = await invoke('pick', { kind: 'files' })
          if (!path) return
          if (!/\.exe$/i.test(path)) throw Error(t('Hãy chọn tệp .exe', 'Choose an .exe file'))
          paths[key] = path
        } else paths[key] = ''
        render()
      }
    } catch (error) {
      if (String(error) !== 'Cancelled') toast(error)
    }
  }
  refreshTools()
}
