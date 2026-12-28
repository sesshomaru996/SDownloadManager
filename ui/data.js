async function migrateRules() {
  if (localStorage.rules == null) return
  const rules = readRules(localStorage.rules)
  await invoke('migrate_rules', { rules })
  localStorage.removeItem('rules')
  await refresh()
}
migrateRules().catch(toast)

function dataPage() {
  const action = (cmd, label, kind = '') =>
    `<button type="button" data-command="${cmd}" data-kind="${kind}">${label}</button>`
  return `<section id="dataPage" hidden>
    <h3>${t('Danh sách tải', 'Download list')}</h3>
    <p>${t('Xuất liên kết theo định dạng bên dưới. EF2 có thể chứa cookie và thông tin phiên. Chỉ chia sẻ với người tin cậy.', 'Export links in the formats below. EF2 may include cookies and session details. Only share with trusted recipients.')}</p>
    <div class="inline">${['txt', 'json', 'ef2'].map(kind => action('export_list', t('Xuất ', 'Export ') + kind.toUpperCase(), kind)).join('')}</div>
    <p>${t('Nhập vào thư mục tải hiện tại theo cài đặt hàng đợi đã lưu.', 'Import into the current download folder using saved queue settings.')}</p>
    ${action('import_list', t('Nhập danh sách', 'Import list') + ' · TXT, JSON, EF2')}
    <h3>${t('Cấu hình', 'Settings')}</h3>
    <p>${t('Gồm tùy chọn tải đã lưu, lịch, quy tắc trang và cài đặt Windows nếu có. Bản sao có thể chứa thông tin proxy.', 'Includes saved preferences, schedules, site rules and available Windows settings. Backups may contain proxy details.')}</p>
    <div class="inline">${action('export_settings', t('Sao lưu JSON', 'Back up JSON'))}${action('import_settings', t('Khôi phục…', 'Restore…'))}</div>
  </section>`
}

function bindDataPage() {
  for (const button of modal.querySelectorAll('[data-command]')) {
    button.onclick = async () => {
      const { command, kind } = button.dataset
      button.disabled = true
      try {
        const saving = command.startsWith('export')
        const paths = await invoke('pick', { kind: saving ? 'save' : 'files' })
        if (!paths.length) return
        if (command === 'import_settings') {
          if (paths.length !== 1) throw t('Chọn một bản sao.', 'Choose one backup.')
          if (!(await askConfirm({ title: t('Khôi phục cài đặt', 'Restore settings'), message: t('Chỉ dùng bản sao tin cậy. Thay cài đặt, kể cả khởi động Windows và tự mở tệp, bỏ thay đổi chưa lưu?', 'Use only trusted backups. Replace settings, including Windows startup and auto-open, and discard unsaved changes?'), ok: t('Khôi phục', 'Restore'), danger: true })).ok) return
        }
        let added = 0, skipped = 0
        for (const path of paths) {
          const result = await invoke(command, { path, kind })
          if (command === 'import_list') {
            added += result.added
            if (data.prefs.dedupe) skipped += result.duplicates.length
          }
        }
        if (!saving) await refresh()
        if (command === 'import_settings') {
          const desktop = await invoke('desktop_settings')
          modal.close()
          if (desktop.english !== en) {
            localStorage.lang = desktop.english ? 'en' : 'vi'
            location.reload()
          }
        }
        toast(command === 'import_list'
          ? t(`Đã thêm ${added} · bỏ qua ${skipped}`, `Added ${added} · skipped ${skipped}`)
          : t('Đã hoàn tất', 'Complete'))
      } catch (error) {
        toast(error)
      } finally {
        button.disabled = false
      }
    }
  }
}

async function addWithDuplicates(jobs) {
  const { duplicates } = await invoke('add_checked', { jobs, onDuplicate: 'ask' })
  for (const item of duplicates) {
    const prompt = document.createElement('dialog')
    prompt.setAttribute('aria-labelledby', 'duplicateTitle')
    prompt.innerHTML = `<form method="dialog">
      <h2 id="duplicateTitle">${t('Liên kết hoặc tệp đã có', 'Duplicate link or file')}</h2>
      <p style="overflow-wrap:anywhere">${esc(item.path)}</p>
      <div class="grid" style="row-gap:10px;margin-top:16px">
        <button value="open" ${item.exists_on_disk ? '' : 'disabled'}>${t('Mở tệp đã có', 'Open existing file')}</button>
        <button value="overwrite" ${['done','disk'].includes(item.status) ? '' : 'disabled'}>${t('Tải lại (ghi đè)', 'Download again (overwrite)')}</button>
        <button value="rename">${t('Lưu bản sao đánh số', 'Save numbered copy')}</button>
        <button value="skip" autofocus>${t('Bỏ qua', 'Skip')}</button>
      </div></form>`
    document.body.append(prompt)
    prompt.showModal()
    await new Promise(resolve => { prompt.onclose = resolve })
    const choice = prompt.returnValue
    prompt.remove()
    if (choice && choice !== 'skip') {
      await invoke('add_checked', { jobs: [{ ...jobs[0], source: item.source, duplicate_path: item.path }], onDuplicate: choice })
    }
  }
}

function confirmRemoval(jobs) {
  if (!jobs.length) return
  const ids = jobs.map(j => j.id)
  const completed = jobs.filter(completedDownload).map(j => j.id)
  const checkbox = !completed.length ? '' :
    `<label class="option"><input type="checkbox" id="removeFiles">${t('Xóa cả tệp đã hoàn tất trên ổ đĩa', 'Also delete completed files from disk')} (${completed.length})</label>
     <p>${t('Dùng Thùng rác nếu có thể. Tệp có thể bị xóa vĩnh viễn.', 'Uses the Recycle Bin when possible. Files may be permanently deleted.')}</p>`
  const names = jobs.slice(0, 5).map(j => esc(j.name)).join('<br>')
  const partial = jobs.some(j => j.status !== 'done' && j.mode !== 'upload')
  form(t('Xóa khỏi danh sách?', 'Remove from list?') + ' (' + ids.length + ')',
    `<p style="overflow-wrap:anywhere">${names}${jobs.length > 5 ? '<br>…' : ''}</p>
     ${partial ? '<p>' + t('Các phần tải dở sẽ bị xóa.', 'Partial downloads will be deleted.') + '</p>' : ''}${checkbox}`,
    t('Xóa', 'Remove'), async () => {
      try {
        await invoke('remove_downloads', { ids, files: $('#removeFiles')?.checked ? completed : [] })
      } catch (error) {
        modal.close()
        await refresh()
        throw error
      }
    })
}
