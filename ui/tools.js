function showTools() {
  const ops = {
    hash: 'SHA-256 / SHA-1',
    torrent: t('Tạo .torrent', 'Create .torrent'),
    magnet: 'Torrent → Magnet',
    merge: t('Nối tệp nhị phân', 'Concatenate files'),
    mux: t('Ghép video + âm thanh', 'Mux video + audio'),
    remux: t('Đóng gói lại / sửa TS', 'Remux / repair TS'),
    transcode: 'H.264 + AAC',
    head: 'HTTP HEAD',
  }
  dialog(
    labels.tools,
    '<label>' +
      t('Chức năng', 'Operation') +
      '<select id="op">' +
      Object.entries(ops)
        .map(([k, v]) => '<option value="' + k + '">' + v + '</option>')
        .join('') +
      '</select></label><div id="parameters"></div><div class="end"><button type="button" class="primary" id="run">' +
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
      op.value === 'head'
        ? field('input', 'URL', '', 'url', 'placeholder="https://example.com/"')
        : '<button type="button" id="pick">' +
          icon('files') +
          t('Chọn tệp', 'Select files') +
          '</button><pre id="paths"></pre>'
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
      const input = $('#input')?.value.trim() || ''
      let out = ''
      if (op.value === 'head') {
        if (!input) throw t('Nhập URL trước', 'Enter a URL first')
      } else if (!files.length) {
        throw t('Chọn tệp trước', 'Select files first')
      }
      if (!['hash', 'magnet', 'head'].includes(op.value)) {
        ;[out] = await invoke('pick', { kind: 'save' })
        if (!out) {
          output.value = ''
          return
        }
      }
      output.value = await invoke('tool', { op: op.value, input, files, out })
    } catch (e) {
      output.value = String(e)
    } finally {
      run.disabled = false
      op.disabled = false
    }
  }
}
