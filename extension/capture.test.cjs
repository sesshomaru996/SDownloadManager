const assert = require('node:assert/strict')
const fs = require('node:fs')
const vm = require('node:vm')
const read = (name) => fs.readFileSync(__dirname + '/' + name, 'utf8')
const manifest = JSON.parse(read('manifest.json'))
const id = require('node:crypto').createHash('sha256').update(Buffer.from(manifest.key, 'base64'))
  .digest('hex').slice(0, 32).replace(/./g, n => String.fromCharCode(97 + parseInt(n, 16)))
assert.ok(read('../src/native.rs').includes('chrome-extension://' + id + '/'))
assert.equal(manifest.background.service_worker, 'background.js')
assert.equal(manifest.background.scripts, undefined)
assert.ok(manifest.permissions.includes('downloads'))
assert.ok(manifest.permissions.includes('cookies'))

const capture = {
  window: { __TAURI__: { core: { invoke: () => new Promise(() => {}) } } },
  document: {
    documentElement: { classList: { toggle() {} } },
    querySelector: () => ({}),
    getElementById: () => ({ setAttribute() {} }),
  },
  localStorage: {}, location: { search: '' }, URLSearchParams,
}
vm.runInNewContext(read('../ui/capture.js'), capture)
const formats = [
  { id: '18', ext: 'mp4', has_audio: true, has_video: true, height: 360, acodec: 'aac' },
  { id: '140', ext: 'm4a', has_audio: true, acodec: 'mp4a', size: 10 },
  { id: '137', ext: 'mp4', has_video: true, vcodec: 'avc1', height: 1080, fps: 60, size: 90 },
]
const options = capture.videoOptions({ formats, ffmpeg: true })
assert.equal(options[0].id, '137+140')
assert.equal(options[0].size, 100)
assert.match(options[0].text, /1080p60.*MP4.*ghép/)
assert.match(options.find(o => o.id === '137').text, /chỉ hình/)
assert.match(options.find(o => o.id === '140').text, /Chỉ âm thanh/)
assert.equal(capture.videoOptions({ formats, ffmpeg: false })[0].id, '18')
assert.equal(capture.videoOptions({ formats: [...formats, { id: '248', ext: 'webm', has_video: true, vcodec: 'vp9' }], ffmpeg: true })[0].ext, 'mkv')

let rules = {
  endpoint: 'http://127.0.0.1:54321/' + '0'.repeat(48) + '/',
  types: ['zip'],
  excluded: ['private.test'],
  auto: true,
  min_size: 1024,
}
const item = { id: 4, state: 'in_progress', url: 'https://example.test/file.ZIP?sig=1#hidden' }
const event = { addListener() {}, hasListener: () => false }
let badge, installed, types
const local = {}
const session = {}
let nativeReply = { ok: true }
const holds = []
const actions = [],
  sent = []
const ctx = {
  TextEncoder,
  navigator: { userAgent: 'Test UA' },
  URL,
  chrome: {
    action: {
      setBadgeText: ({ text }) => {
        badge = text
      },
    },
    runtime: {
      onInstalled: { addListener(fn) { installed ??= fn } }, onMessage: event,
      sendNativeMessage: async (host, message) => {
        assert.equal(host, 'app.fluxdown.desktop')
        sent.push(message)
        return message.ping ? { ok: true, types } : nativeReply
      },
    },
    cookies: { getAll: async ({ partitionKey }) => {
      if (partitionKey) throw Error('unsupported')
      return [{ name: 'a', value: '1' }, { name: 'b', value: '2' }]
    } },
    contextMenus: { onClicked: event },
    downloads: {
      onCreated: event,
      pause: async (id) => holds.push('pause ' + id),
      resume: async (id) => holds.push('resume ' + id),
      cancel: async (id) => actions.push('cancel ' + id),
      erase: async ({ id }) => actions.push('erase ' + id),
    },
    storage: {
      session: { get: async () => session, remove: async key => delete session[key], set: async (data) => Object.assign(session, data) },
      local: { get: async () => local, set: async data => Object.assign(local, data) },
    },
  },
}
vm.runInNewContext(JSON.parse(read('manifest.firefox.json')).background.scripts.map(read).join('\n'), ctx)
async function test() {
  const defaults = await ctx.savedRules()
  assert.equal(defaults.auto, true)
  assert.equal(defaults.endpoint, 'native')
  assert.ok(defaults.types.includes('opus'))
  local.rules = rules
  await installed()
  assert.equal(local.rules.endpoint, 'native')
  assert.deepEqual(local.rules.excluded, rules.excluded)
  local.rules = { endpoint: '' }
  assert.equal((await ctx.savedRules()).auto, false)
  session.rules = rules
  rules = await ctx.savedRules()
  assert.equal(rules.endpoint, 'native')
  assert.equal(local.rules.min_size, 1024)
  assert.equal(session.rules, undefined)
  assert.equal(ctx.matchesDownload({ ...item, totalBytes: 1023 }, rules), false)
  assert.equal(ctx.matchesDownload({ ...item, totalBytes: -1, fileSize: 1023 }, rules), false)
  assert.equal(ctx.matchesDownload({ ...item, totalBytes: 1024 }, rules), true)
  assert.equal(ctx.matchesDownload(item, rules), true)
  const redirected = { ...item, filename: '', finalUrl: 'https://cdn.test/opaque' }
  assert.equal(ctx.matchesDownload(redirected, rules), true)
  assert.equal(ctx.basename(redirected, new URL(redirected.finalUrl)), 'file.ZIP')
  assert.equal(ctx.matchesDownload({ ...redirected, filename: 'movie.mp4' }, rules), false)
  assert.equal(ctx.buildHeaders([], '', 'bad\nInjected: x'), '')
  assert.equal(ctx.decision({ ok: true, bypass: false }), 'cancel')
  assert.equal(ctx.decision({ ok: true, bypass: true }), 'bypass')
  assert.equal(ctx.decision({ ok: false }), 'error')
  session.suspendedUntil = Date.now() + 600000
  await ctx.onDownload(item)
  session.suspendedUntil = 0
  for (const override of [
    { incognito: true },
    { paused: true },
    { state: 'complete' },
    { referrer: 'https://a.private.test/page' },
    { finalUrl: 'https://private.test./file.zip' },
    { filename: 'movie.mp4' },
    { url: 'blob:https://example.test/file.zip' },
    { url: 'https://user:secret@example.test/file.zip' },
    { byExtensionId: 'extension' },
  ])
    await ctx.onDownload({ ...item, ...override })
  rules.auto = false
  await ctx.onDownload(item)
  assert.ok(sent.every(message => message.ping))
  await ctx.forward({ linkUrl: item.url })
  assert.equal(sent.at(-1).url, 'https://example.test/file.ZIP?sig=1')
  assert.equal(badge, 'OK')
  rules.auto = true
  holds.length = 0
  nativeReply = { ok: false }
  await ctx.onDownload(item)
  assert.equal(badge, '!')
  assert.equal(actions.length, 0)
  assert.deepEqual(holds, ['pause 4', 'resume 4'])
  nativeReply = { ok: true }
  actions.length = 0
  await ctx.onDownload(item)
  assert.equal(badge, 'OK')
  assert.deepEqual(actions, ['cancel 4', 'erase 4'])
  actions.length = 0
  holds.length = 0
  await ctx.onDownload({ ...item, referrer: 'https://notprivate.test/' })
  assert.equal(badge, 'OK')
  assert.deepEqual(actions, ['cancel 4', 'erase 4'])
  types = 'mp4,rar'
  sent.length = 0
  await ctx.request('native')
  assert.equal(sent[0].ping, true)
  assert.equal(await ctx.forward({ linkUrl: item.url, stream: true, stream_video_id: 2, stream_audio_id: 0, pageUrl: 'https://page.test/' }), true)
  assert.equal(sent[1].capture, false)
  assert.equal(sent[1].headers, 'Cookie: a=1; b=2\nReferer: https://page.test/\nUser-Agent: Test UA')
  assert.equal(sent[1].stream, true)
  assert.equal(sent[1].stream_video_id, 2)
  assert.equal(sent[1].stream_audio_id, 0)
  assert.equal(sent[1].url, 'https://example.test/file.ZIP?sig=1')
  assert.equal(await ctx.forward({ linkUrl: 'file:///private' }), false)
  assert.equal(sent.length, 2)
  await ctx.onDownload(item)
  assert.equal(sent.length, 3)
  assert.equal(sent[2].ping, true)
  await ctx.onDownload({ ...item, filename: 'C:\\tmp\\movie.MP4', totalBytes: 2048, mime: 'video/mp4' })
  assert.equal(sent.length, 5)
  assert.equal(sent[4].url, 'https://example.test/file.ZIP?sig=1')
  assert.equal(sent[4].filename, 'movie.MP4')
  assert.equal(sent[4].size, 2048)
  assert.equal(sent[4].mime, 'video/mp4')
  assert.equal(sent[4].capture, true)
  assert.equal(actions.length, 4)
  const video = { ...item, finalUrl: 'https://cdn.test/video.mp4', referrer: 'https://page.test/' }
  nativeReply = { ok: false }
  await ctx.onDownload(video)
  assert.equal(badge, '!')
  assert.equal(sent.at(-1).filename, 'video.mp4')
  assert.equal(sent.at(-1).referrer, video.referrer)
  nativeReply = { ok: true, bypass: true }
  await ctx.onDownload(video)
  await ctx.onDownload(video)
  assert.equal(sent.length, 9)
  const base = sent.length
  for (const file of ['manifest.json', 'manifest.firefox.json']) {
    const m = JSON.parse(read(file))
    assert.ok(m.permissions.includes('webRequest'))
    assert.ok(m.content_scripts.some(s => s.all_frames && s.js.includes('overlay.js')))
  }
  const detect = (path, type, size, statusCode = 200) => ctx.detectedMedia({
    url: 'https://cdn.test/' + path, statusCode,
    responseHeaders: [{ name: 'Content-Type', value: type }, { name: 'Content-Length', value: size }],
  })
  assert.ok(detect('manifest.mpd?x', '', 10, 206))
  assert.ok(detect('index', 'application/vnd.apple.mpegurl', 10))
  assert.ok(detect('v', 'Video/MP4; charset=utf8', 2000000))
  assert.ok(detect('a', 'audio/ogg', 100))
  assert.ok(detect('clip.webm', '', 2000000))
  assert.ok(!detect('v.ts', 'video/mp2t', 2000000))
  assert.ok(!detect('seg.m4s', 'video/mp4', 10000))
  assert.ok(!detect('part.mp4', '', 10000, 206))
  await Promise.all(Array.from({ length: 32 }, (_, i) => ctx.tabMedia(5, 'item' + i)))
  await ctx.tabMedia(5, 'item31')
  assert.equal(session['media:5'].length, 30)
  assert.equal(badge, '30')
  await ctx.tabMedia(5)
  assert.equal(session['media:5'], undefined)
  assert.equal(badge, '')
  for (const [url, src, expected] of [
    ['https://youtube.com/watch?v=1', video.finalUrl, 'https://youtube.com/watch?v=1'],
    [video.referrer, video.finalUrl, video.finalUrl],
    [video.referrer, 'blob:https://page.test/uuid', video.referrer],
  ]) {
    await ctx.forwardVideo({ src }, { url })
    assert.equal(sent.at(-1).url, expected)
    assert.equal(sent.at(-1).site_video, true)
  }
  const eligible = require('./overlay.js')
  const rect = { left: 0, top: 0, right: 200, bottom: 120, width: 200, height: 120 }
  const played = { paused: true, played: { length: 1 } }
  assert.ok(eligible(played, rect, 400, 300))
  assert.ok(!eligible({ paused: true, played: [] }, rect, 400, 300))
  assert.ok(!eligible(played, { ...rect, width: 199 }, 400, 300))
  assert.ok(!eligible(played, { ...rect, top: 300 }, 400, 300))
  assert.equal(actions.length, 4)
}
test().catch((e) => {
  console.error(e)
  process.exitCode = 1
})
