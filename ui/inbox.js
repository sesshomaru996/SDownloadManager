let nativeInbox, nativeTimer

window.inboxRows = function (s) {
  return (
    (s?.pending || [])
      .map(
        (url, i) => `
    <div style="padding:10px 0;border-block-end:1px solid var(--line)">
      <div style="overflow-wrap:anywhere;user-select:text;margin-bottom:8px" dir="ltr">${esc(url)}</div>
      ${s.streams?.includes(url) ? '<strong>HLS / DASH · MP4 </strong>' : ''}
      <button type="button" data-op="reject" data-index="${i}">${t('Từ chối', 'Reject')}</button>
      <button type="button" class="primary" data-op="approve" data-index="${i}">${t('Duyệt và tải', 'Approve and download')}</button>
    </div>`,
      )
      .join('') || t('Chưa có yêu cầu.', 'No requests yet.')
  )
}

window.syncInboxNav = function () {
  const toggle = $('#nav [data-act=inbox]')
  if (!toggle) return
  const count = nativeInbox?.pending?.length || 0
  if (count) toggle.dataset.count = count
  else delete toggle.dataset.count
  toggle.setAttribute('aria-label', labels.inbox + (count ? ' · ' + count : ''))
}

window.updateNativeInbox = function (status) {
  nativeInbox = status
  window.syncInboxNav()
  clearTimeout(nativeTimer)
  if ((nativeInbox?.installed || nativeInbox?.pending?.length) && !$('#inboxTitle')) {
    nativeTimer = setTimeout(async () => {
      try {
        window.updateNativeInbox(await invoke('native_bridge', { op: 'status' }))
      } catch (e) {
        toast(e)
      }
    }, 2000)
  }
}

invoke('native_bridge', { op: 'status' }).then(window.updateNativeInbox).catch(toast)

window.showInbox = async function () {
  clearTimeout(nativeTimer)
  const d = document.createElement('dialog')
  d.setAttribute('aria-labelledby', 'inboxTitle')
  d.innerHTML = `
    <div class="title"><h2 id="inboxTitle">${esc(labels.inbox)}</h2>
      <div class="spacer"></div><button type="button" data-op="close">${t('Đóng', 'Close')}</button>
    </div>
    <p style="margin-bottom:10px">${t('Yêu cầu tải xuống gửi từ tiện ích trình duyệt.', 'Download requests sent from the browser extension.')}</p>
    <p role="status" style="overflow-wrap:anywhere"></p>
    <div data-inbox aria-live="polite" style="max-height:52vh;overflow:auto"></div>`
  document.body.append(d)
  d.showModal()

  const list = d.querySelector('[data-inbox]')
  const notice = d.querySelector('[role=status]')
  let current,
    busy = false,
    timer

  function renderNative(s) {
    if (JSON.stringify(s) === JSON.stringify(current)) return
    current = s
    window.updateNativeInbox(s)
    list.innerHTML = window.inboxRows(s)
    if (!s.installed && !s.pending.length && !notice.textContent) {
      notice.textContent = t(
        'Native Messaging chưa đăng ký. Bật trong Cài đặt → Kết nối.',
        'Native Messaging is not registered. Enable it in Settings → Integration.',
      )
    } else if (s.installed && notice.textContent.includes('Native Messaging')) {
      notice.textContent = ''
    }
  }

  d.onclose = () => {
    clearInterval(timer)
    d.remove()
    if (current) window.updateNativeInbox(current)
  }

  async function run(op, i) {
    if (busy || !d.open) return
    busy = true
    try {
      if (op !== 'status') notice.textContent = ''
      const args = { op }
      if (i !== undefined) args.source = current.pending[i]
      renderNative(await invoke('native_bridge', args))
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
      if (current?.installed || current?.pending?.length) run('status')
    }, 1700)
  }
}
