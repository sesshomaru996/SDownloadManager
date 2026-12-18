window.showServer = async function () {
  const d = document.createElement('dialog')
  d.setAttribute('aria-labelledby', 'shareTitle')
  d.innerHTML = `
    <div class="title"><h2 id="shareTitle">${t('Chia sẻ HTTP', 'HTTP sharing')}</h2>
      <div class="spacer"></div><button data-op="close">${t('Đóng', 'Close')}</button>
    </div>
    <div data-body></div>
    <p role="status" style="overflow-wrap:anywhere"></p>`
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
  }
  const renderFiles = (names) => {
    body.querySelector('[data-files]').textContent =
      names.join('\n') ||
      t('Chưa chia sẻ tệp nào. Chỉ nhận liên kết.', 'No shared files. Receive links only.')
  }
  function render(s) {
    const toggle = document.querySelector('[data-act="server"]')
    if (toggle) toggle.classList.toggle('sharing', !!s)
    if (s === null) {
      body.innerHTML = `
        <p style="margin-bottom:14px">${t('Chia sẻ các tệp đã chọn và nhận đề nghị tải xuống. Bạn duyệt từng liên kết trước khi tải.', 'Share selected files and receive download requests. You approve each link before downloading.')}</p>
        <button data-op="pick">${t('Chọn tệp', 'Choose files')}</button>
        <button data-op="clear">${t('Bỏ chọn', 'Clear')}</button>
        <pre data-files style="max-height:130px;overflow:auto;padding:12px;background:var(--bg);font:inherit;border-radius:9px;margin:12px 0"></pre>
        <label><input type="checkbox"> ${t('Cho phép thiết bị khác trong mạng LAN', 'Allow other devices on the LAN')}</label>
        <p style="color:var(--muted)">${t('Mặc định chỉ máy này truy cập được. HTTP không mã hóa. Chỉ dùng mạng tin cậy: ai có liên kết đều có thể tải tệp và gửi yêu cầu.', 'Local access only by default. HTTP is unencrypted. Use trusted networks only: anyone with the link can download files and send requests.')}</p>
        <div class="end"><button class="primary" data-op="start">${t('Bắt đầu chia sẻ', 'Start sharing')}</button></div>`
      renderFiles(files)
    } else {
      if (session?.url !== s.url) {
        body.innerHTML = `
          <strong style="color:var(--accent)">${s.lan ? t('Đang chia sẻ qua LAN', 'Sharing on LAN') : t('Đang chia sẻ trên máy này', 'Sharing on this computer')}</strong>
          <label>${t('Liên kết riêng tư', 'Private link')}
            <span class="inline"><input readonly><button data-op="copy">${t('Sao chép', 'Copy')}</button></span>
          </label>
          <pre data-files style="max-height:110px;overflow:auto"></pre>
          <p>${t('Đóng hộp thoại không dừng chia sẻ. Dừng chia sẻ hoặc thoát ứng dụng sẽ hủy liên kết và yêu cầu chưa duyệt.', 'Sharing continues when this dialog closes. Stopping or exiting revokes the link and clears pending requests.')}</p>
          <h3 style="margin-top:18px">${t('Yêu cầu tải xuống', 'Download requests')}</h3>
          <div data-inbox aria-live="polite"></div>
          <div class="end"><button data-op="stop" style="color:var(--danger)">${t('Dừng chia sẻ', 'Stop sharing')}</button></div>`
        body.querySelector('input').value = s.url
        renderFiles(s.files)
      }
      if (JSON.stringify(s.pending) !== JSON.stringify(session?.pending)) {
        body.querySelector('[data-inbox]').innerHTML =
          s.pending
            .map(
              (url, i) => `
          <div style="padding:10px 0;border-block-end:1px solid var(--line)">
            <div style="overflow-wrap:anywhere;user-select:text;margin-bottom:8px" dir="ltr">${esc(url)}</div>
            <button data-op="reject" data-index="${i}">${t('Từ chối', 'Reject')}</button>
            <button class="primary" data-op="approve" data-index="${i}">${t('Duyệt và tải', 'Approve and download')}</button>
          </div>`,
            )
            .join('') || t('Chưa có yêu cầu.', 'No requests yet.')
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
        if (op === 'approve') notice.textContent = t('Đã thêm vào hàng đợi.', 'Added to queue.')
      }
    } catch (e) {
      notice.textContent = String(e)
    } finally {
      busy = false
    }
  }
  d.onclick = (e) => {
    e.stopPropagation()
    const { op, index } = e.target.dataset
    if (op === 'close') d.close()
    else if (op) run(op, index)
  }
  await run('status')
  if (d.open)
    timer = setInterval(() => {
      if (session) run('status')
    }, 1700)
}
