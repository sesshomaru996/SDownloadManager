function desktopExtras(p, toggle) {
  const pages = {
    extras: ['layout-grid', t('Tiện ích', 'Desktop extras')],
    logins: ['globe', t('Đăng nhập trang', 'Site logins')],
    categories: ['list-filter', t('Phân loại', 'Categories')],
  }
  const checks = {
    clipboard_watch: t('Bắt liên kết từ clipboard', 'Watch clipboard for links'),
    silent: t('Yên lặng · tự nhận tải, không thông báo', 'Silent · accept downloads without notifications'),
    notify_errors: t('Thông báo lỗi tải', 'Notify on download errors'),
    toast_popup: t('Hiện cửa sổ thông báo khi tải xong/lỗi', 'Show popup on completion or error'),
    auto_extract: t('Tự giải nén', 'Extract archives automatically'),
    extract_delete: t('Xóa bản gốc sau khi giải nén thành công', 'Delete archive after successful extraction'),
  }
  const remove = '<button type="button">' + t('Xóa', 'Remove') + '</button>'
  function category(c = { name: '', extensions: [], dir: '' }) {
    const row = document.createElement('fieldset')
    row.innerHTML = `<label>${t('Tên', 'Name')}<input value="${esc(c.name)}"></label>
      <label>${t('Thư mục', 'Folder')}<input value="${esc(c.dir)}"></label>
      <label>${t('Đuôi tệp', 'Extensions')}<input value="${esc(c.extensions.join(', '))}"></label>
      <button type="button" class="icon" aria-label="${t('Xóa nhóm', 'Remove category')}">${icon('trash-2')}</button>`
    row.querySelector('button').onclick = () => row.remove()
    $('#groups').append(row)
  }
  async function logins(args = {}) {
    const list = $('#loginList')
    try {
      const hosts = await invoke('site_logins', args)
      list.replaceChildren()
      for (const host of hosts) {
        const row = document.createElement('div')
        row.className = 'inline'
        row.innerHTML = `<strong>${esc(host)}</strong>${remove}`
        row.querySelector('button').onclick = () => logins({ remove: host })
        list.append(row)
      }
      if (args.entry) for (const id of ['siteHost','siteUser','sitePassword','siteHeaders']) $('#' + id).value = ''
    } catch (e) { toast(String(e)) }
  }
  return {
    pages,
    html: `<section id="extras"><h3>${pages.extras[1]}</h3>
      ${Object.entries(checks).map(([key,label]) => toggle(key,label)).join('')}
      <p>${t('Tự yên lặng khi trình chiếu hoặc chơi toàn màn hình.', 'Silent during presentations or full-screen games.')}</p>
      <label>${t('Mật khẩu giải nén · mỗi dòng một mật khẩu', 'Archive passwords · one per line')}
      <textarea id="extractPasswords" autocomplete="off"></textarea></label>
      <label class="option"><input type="checkbox" id="clearPasswords">${t('Xóa mật khẩu đã lưu','Clear saved passwords')} (${p.extract_passwords?.length || 0})</label></section>
      <section id="logins"><h3>${pages.logins[1]}</h3>
      <p>${t('Lưu ngay bằng Windows DPAPI. Chỉ dùng cho đúng tên miền.', 'Saved immediately with Windows DPAPI. Exact host only.')}</p>
      ${field('siteHost','Host','','text','placeholder="example.org"')}
      ${field('siteUser',t('Tài khoản','Username'))}
      ${field('sitePassword',t('Mật khẩu','Password'),'','password','autocomplete="new-password"')}
      <label>${t('Hoặc','Or')} Cookie / Authorization<textarea id="siteHeaders" autocomplete="off"></textarea></label>
      <button type="button" id="saveLogin">${t('Lưu đăng nhập','Save login')}</button><div id="loginList"></div></section>
      <section id="categories"><h3>${pages.categories[1]}</h3>
      <p>${t('Bật phân loại trong cài đặt chung. Dùng đường dẫn tuyệt đối hoặc tương đối với thư mục tải.', 'Enable sorting in General. Use absolute paths or paths relative to Downloads.')}</p>
      <div id="groups"></div><button type="button" id="addGroup">${t('Thêm nhóm','Add category')}</button></section>`,
    mount() {
      ;(p.categories || []).forEach(category)
      $('#addGroup').onclick = () => category()
      $('#saveLogin').onclick = () => logins({ entry: { host: val('siteHost'), username: val('siteUser'),
        password: $('#sitePassword').value, headers: val('siteHeaders') } })
      logins()
    },
    read() {
      return {
        ...Object.fromEntries(Object.keys(checks).map(key => [key, $('#' + key).checked])),
        extract_passwords: [...($('#clearPasswords').checked ? [] : p.extract_passwords || []),
          ...$('#extractPasswords').value.split('\n').filter(Boolean)],
        categories: Array.from($('#groups').children, row => {
          const [name, dir, types] = Array.from(row.querySelectorAll('input'), el => el.value.trim())
          const extensions = types.split(/[\s,;]+/).map(x => x.replace(/^\./, '')).filter(Boolean)
          if (!name || !extensions.length || !dir) throw Error(t('Thiếu thông tin nhóm', 'Incomplete category'))
          return { name, extensions, dir }
        }),
      }
    },
  }
}
