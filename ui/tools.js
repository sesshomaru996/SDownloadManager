function showTools() {
  const textOps = {
    encode: 'URI → %',
    decode: '% → URI',
    b64: 'UTF-8 → Base64',
    utf: 'Base64 → UTF-8',
    regex: t('Thử biểu thức chính quy', 'Regex tester'),
    head: 'HTTP HEAD',
    proxies: t('Trích xuất proxy', 'Extract proxies'),
    probe: t('Thử proxy hàng loạt', 'Batch proxy test'),
  }
  textOps.translation = t('Biên dịch giao diện · JSON', 'Translate UI · JSON')
  const filesOps = {
    hash: 'SHA-256 / SHA-1',
    torrent: t('Tạo .torrent', 'Create .torrent'),
    magnet: 'Torrent → Magnet',
    merge: t('Nối tệp nhị phân', 'Concatenate files'),
    mux: t('Ghép video + âm thanh', 'Mux video + audio'),
    remux: t('Đóng gói lại / sửa TS', 'Remux / repair TS'),
    transcode: 'H.264 + AAC',
  }
  dialog(
    labels.tools,
    '<label>' +
      t('Chức năng', 'Operation') +
      '<select id="op">' +
      Object.entries({ ...textOps, ...filesOps })
        .map(([k, v]) => '<option value="' + k + '">' + v + '</option>')
        .join('') +
      '</select></label><div id="parameters"></div><div class="end"><button class="primary" id="run">' +
      t('Thực hiện', 'Run') +
      '</button></div><label>' +
      t('Kết quả', 'Result') +
      '<textarea rows="5" readonly id="output"></textarea></label>',
  )
  let files = []
  const op = $('#op'),
    output = $('#output'),
    params = $('#parameters'),
    run = $('#run')
  op.onchange = () => {
    files = []
    output.value = ''
    params.innerHTML =
      op.value in textOps
        ? (['probe', 'regex'].includes(op.value)
            ? field(
                'pattern',
                op.value === 'probe' ? 'Test URL' : 'Regex',
                op.value === 'probe' ? 'https://example.com/' : '',
              )
            : '') +
          '<label>' +
          t('Dữ liệu đầu vào', 'Input') +
          '<textarea rows="5" id="input"></textarea></label>'
        : '<button id="pick">' +
          icon('files') +
          t('Chọn tệp', 'Select files') +
          '</button><pre id="paths"></pre>'
    if (op.value === 'translation') {
      $('#input').rows = 10
      $('#input').value = JSON.stringify({ ...Object.fromEntries(phrases), ...dictionary }, null, 2)
      output.value = t(
        'Sửa giá trị bên phải. Nhập {} để đặt lại. Thực hiện sẽ lưu và tải lại giao diện.',
        'Edit values on the right. Use {} to reset. Run saves and reloads.',
      )
    }
    if ($('#pick'))
      $('#pick').onclick = async () => {
        files = await invoke('pick', { kind: 'files' })
        $('#paths').textContent = files.join('\n')
      }
  }
  op.onchange()
  run.onclick = async () => {
    run.disabled = true
    op.disabled = true
    output.value = '…'
    try {
      const input = $('#input')?.value || ''
      let result,
        out = ''
      switch (op.value) {
        case 'translation': {
          const map = JSON.parse(input)
          if (
            !map ||
            typeof map !== 'object' ||
            Array.isArray(map) ||
            Object.values(map).some((v) => typeof v !== 'string' || /[<>"&]/.test(v))
          )
            throw Error('Expected JSON object with plain text values')
          localStorage.translations = JSON.stringify(
            Object.fromEntries(Object.entries(map).filter(([k, v]) => phrases.get(k) !== v)),
          )
          location.reload()
          return
        }
        case 'encode':
          result = encodeURIComponent(input)
          break
        case 'decode':
          result = decodeURIComponent(input)
          break
        case 'b64':
          result = btoa(Array.from(new TextEncoder().encode(input), (b) => String.fromCharCode(b)).join(''))
          break
        case 'utf':
          result = new TextDecoder('utf-8', { fatal: true }).decode(
            Uint8Array.from(atob(input), (c) => c.charCodeAt(0)),
          )
          break
        case 'proxies':
          result = [...new Set(input.match(/(?:(?:https?|socks[45]):\/\/)?[\w.-]+:\d{1,5}\b/gi))].join('\n')
          break
        case 'probe':
        case 'regex':
          result = await invoke('inspect', { op: op.value, input, pattern: val('pattern') })
          break
        default:
          if (op.value in filesOps && !files.length) throw t('Chọn tệp trước', 'Select files first')
          if (!['hash', 'magnet', 'head'].includes(op.value)) {
            ;[out] = await invoke('pick', { kind: 'save' })
            if (!out) {
              output.value = ''
              return
            }
          }
          result = await invoke('tool', { op: op.value, input, files, out })
      }
      output.value = result
    } catch (e) {
      output.value = String(e)
    } finally {
      run.disabled = false
      op.disabled = false
    }
  }
}
