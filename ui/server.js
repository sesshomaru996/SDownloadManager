let serverTimer, sharedSession

window.syncServerNav = function () {
  const toggle = $('#nav [data-act=server]')
  if (!toggle) return
  const count = sharedSession?.pending?.length || 0
  toggle.classList.toggle('sharing', !!sharedSession)
  if (count) toggle.dataset.count = count
  else delete toggle.dataset.count
  toggle.setAttribute('aria-label', labels.server + (count ? ' · ' + count : ''))
}

function updateServer(s = sharedSession) {
  sharedSession = s
  window.syncServerNav()
  clearTimeout(serverTimer)
  if (s && !$('#shareTitle')) {
    serverTimer = setTimeout(async () => {
      try {
        updateServer(await invoke('server', { op: 'status' }))
      } catch (e) {
        toast(e)
      }
    }, 2000)
  }
}

window.showServer = async function () {
  clearTimeout(serverTimer)
  const d = document.createElement('dialog')
  d.setAttribute('aria-labelledby', 'shareTitle')
  d.innerHTML = `
    <div class="title"><h2 id="shareTitle">${esc(labels.server)}</h2>
      <div class="spacer"></div><button type="button" data-op="close">${t('Đóng', 'Close')}</button>
    </div>
    <p role="status" style="overflow-wrap:anywhere"></p>
    <div data-body></div>`
  document.body.append(d)
  d.showModal()

  const body = d.querySelector('[data-body]')
  const notice = d.querySelector('[role=status]')
  let files = [],
    session,
    busy = false,
    timer

  d.onclose = () => {
    clearInterval(timer)
    d.remove()
    updateServer(session)
  }

  const renderFiles = (names) => {
    body.querySelector('[data-files]').textContent =
      names.join('\n') ||
      t('Chưa chia sẻ tệp nào. Chỉ nhận liên kết.', 'No shared files. Receive links only.')
  }

  function render(s) {
    updateServer(s)
    if (s === null) {
      body.innerHTML = `
        <p style="margin-bottom:14px">${t('Chia sẻ tệp trên máy này qua HTTP cho thiết bị khác trong mạng LAN', 'Share files on this computer over HTTP with other devices on the LAN')}</p>
        <button type="button" data-op="pick">${t('Chọn tệp', 'Choose files')}</button>
        <button type="button" data-op="clear">${t('Bỏ chọn', 'Clear')}</button>
        <pre data-files style="max-height:130px;overflow:auto;padding:12px;background:var(--bg);font:inherit;border-radius:9px;margin:12px 0"></pre>
        <label class="option"><input type="checkbox"> ${t('Cho phép thiết bị khác trong mạng LAN', 'Allow other devices on the LAN')}</label>
        <p style="color:var(--muted)">${t('Mặc định chỉ máy này truy cập được. HTTP không mã hóa. Chỉ dùng mạng tin cậy: ai có liên kết đều có thể tải tệp và gửi yêu cầu.', 'Local access only by default. HTTP is unencrypted. Use trusted networks only: anyone with the link can download files and send requests.')}</p>
        <div class="end"><button type="button" class="primary" data-op="start">${t('Bắt đầu chia sẻ', 'Start sharing')}</button></div>`
      renderFiles(files)
    } else {
      if (session?.url !== s.url) {
        body.innerHTML = `
          <strong style="color:var(--accent)">${s.lan ? t('Đang chia sẻ qua LAN', 'Sharing on LAN') : t('Đang chia sẻ trên máy này', 'Sharing on this computer')}</strong>
          <label>${t('Liên kết riêng tư', 'Private link')}
            <span class="inline"><input readonly><button type="button" data-op="copy">${t('Sao chép', 'Copy')}</button></span>
          </label>
          <pre data-files style="max-height:110px;overflow:auto"></pre>
          <p>${t('Đóng hộp thoại không dừng chia sẻ. Dừng chia sẻ hoặc thoát ứng dụng sẽ hủy liên kết và yêu cầu chưa duyệt.', 'Sharing continues when this dialog closes. Stopping or exiting revokes the link and clears pending requests.')}</p>
          <h3 style="margin-top:18px">${t('Yêu cầu tải xuống', 'Download requests')}</h3>
          <div data-inbox aria-live="polite"></div>
          <div class="end"><button type="button" data-op="stop" style="color:var(--danger)">${t('Dừng chia sẻ', 'Stop sharing')}</button></div>`
        body.querySelector('input').value = s.url
        if (s.lan) {
          const link = body.querySelector('label')
          invoke('share_qr', { url: s.url }).then(xml => {
            const svg = new DOMParser().parseFromString(xml, 'image/svg+xml').documentElement
            if (svg.localName !== 'svg') throw Error(t('Mã QR không hợp lệ', 'Invalid QR code'))
            svg.setAttribute('role', 'img')
            svg.setAttribute('aria-label', t('Quét để mở liên kết LAN', 'Scan to open LAN link'))
            svg.classList.add('share-qr')
            link.after(svg)
          }).catch(e => {
            if (link.isConnected) notice.textContent = String(e)
          })
        }
        renderFiles(s.files)
      }
      if (JSON.stringify(s.pending) !== JSON.stringify(session?.pending)) {
        body.querySelector('[data-inbox]').innerHTML = window.inboxRows(s)
      }
    }
    session = s
  }

  async function run(op, i) {
    if (busy || !d.open) return
    busy = true
    try {
      if (op !== 'status') notice.textContent = ''
      if (op === 'pick' || op === 'clear') {
        const picked = op === 'clear' ? [] : await invoke('pick', { kind: 'files' })
        if (op === 'clear' || picked.length) files = picked
        renderFiles(files)
      } else if (op === 'copy') {
        body.querySelector('input').select()
        await navigator.clipboard.writeText(session.url)
        notice.textContent = t('Đã sao chép.', 'Copied.')
      } else {
        const args = { op }
        if (op === 'start') Object.assign(args, { files, lan: body.querySelector('input').checked })
        if (i !== undefined) args.source = session.pending[i]
        render(await invoke('server', args))
      }
      if (op === 'approve') {
        notice.textContent = t('Đã thêm vào hàng đợi.', 'Added to queue.')
        await refresh()
      }
    } catch (e) {
      notice.textContent = String(e)
    } finally {
      busy = false
    }
  }

  d.onclick = (e) => {
    e.stopPropagation()
    const btn = e.target.closest('button[data-op]')
    if (!btn) return
    const { op, index } = btn.dataset
    if (op === 'close') d.close()
    else run(op, index)
  }

  await run('status')
  if (d.open) {
    timer = setInterval(() => {
      if (session) run('status')
    }, 1700)
  }
}
