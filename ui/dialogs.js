// In-app replacements for confirm()/prompt(): the browser versions show "tauri.localhost" as the title.
function appDialog({ title, message = '', label = '', value = '', check = '', ok, danger = false, input = false }) {
  const tr = typeof t === 'function' ? t : (vi) => vi
  const escape = (s) =>
    String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c])
  return new Promise((resolve) => {
    const d = document.createElement('dialog')
    d.className = 'ask'
    d.setAttribute('aria-labelledby', 'ask-title')
    d.innerHTML =
      '<form method="dialog"><div class="title"><h2 id="ask-title">' + escape(title) + '</h2></div>' +
      (message ? '<p class="askText">' + escape(message) + '</p>' : '') +
      (input ? '<label>' + escape(label) + '<input id="askValue" value="' + escape(value) + '" required></label>' : '') +
      (check ? '<label class="option"><input id="askCheck" type="checkbox"> ' + escape(check) + '</label>' : '') +
      '<div class="end"><button type="button" value="cancel" formnovalidate>' + tr('Hủy', 'Cancel') + '</button>' +
      '<button class="primary' + (danger ? ' danger' : '') + '" value="ok">' + escape(ok || 'OK') + '</button></div></form>'
    let result = { ok: false, checked: false, value: '' }
    const form = d.querySelector('form')
    d.querySelector('[value=cancel]').onclick = () => d.close()
    form.onsubmit = () => {
      result = { ok: true, checked: !!d.querySelector('#askCheck')?.checked, value: d.querySelector('#askValue')?.value.trim() ?? '' }
    }
    d.onclose = () => {
      d.remove()
      resolve(result)
    }
    document.body.append(d)
    d.showModal()
    ;(d.querySelector('#askValue') || d.querySelector('.primary')).focus()
  })
}
const askConfirm = (options) => appDialog(options)
const askText = (options) => appDialog({ ...options, input: true })
