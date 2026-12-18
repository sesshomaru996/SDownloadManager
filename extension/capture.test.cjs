const assert = require('node:assert/strict')
const fs = require('node:fs')
const vm = require('node:vm')
const read = (name) => fs.readFileSync(__dirname + '/' + name, 'utf8')
const manifest = JSON.parse(read('manifest.json'))
const id = require('node:crypto').createHash('sha256').update(Buffer.from(manifest.key, 'base64'))
  .digest('hex').slice(0, 32).replace(/./g, n => String.fromCharCode(97 + parseInt(n, 16)))
assert.ok(read('../src/native.rs').includes('chrome-extension://' + id + '/'))
assert.ok(manifest.optional_permissions.includes('downloads'))
assert.ok(!manifest.permissions.includes('downloads'))

const rules = {
  endpoint: 'http://127.0.0.1:54321/' + '0'.repeat(48) + '/',
  types: ['zip'],
  excluded: ['private.test'],
  auto: true,
  pause: true,
}
const item = { id: 4, state: 'in_progress', url: 'https://example.test/file.ZIP?sig=1#hidden' }
const event = { addListener() {}, hasListener: () => false }
let badge,
  status = 202
const paused = [],
  sent = []
const ctx = {
  URL,
  URLSearchParams,
  AbortSignal,
  chrome: {
    action: {
      setBadgeText: ({ text }) => {
        badge = text
      },
    },
    runtime: {
      onInstalled: event, onMessage: event,
      sendNativeMessage: async (host, message) => {
        assert.equal(host, 'app.fluxdown.desktop')
        sent.push(message)
        return { ok: true, types: 'mp4,rar' }
      },
    },
    permissions: { onAdded: event },
    contextMenus: { onClicked: event },
    downloads: { onCreated: event, pause: (id) => paused.push(id) },
    storage: { session: { get: async () => ({ rules }) } },
  },
  fetch: async (endpoint, opts) => {
    assert.equal(endpoint, rules.endpoint)
    assert.equal(opts.credentials, 'omit')
    assert.equal(opts.redirect, 'error')
    sent.push(opts.body.get('url'))
    return { status }
  },
}
vm.runInNewContext(manifest.background.scripts.map(read).join('\n'), ctx)
async function test() {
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
  assert.equal(sent.length, 0)
  await ctx.forward({ linkUrl: item.url })
  assert.deepEqual(sent, ['https://example.test/file.ZIP?sig=1'])
  assert.equal(badge, 'OK')
  rules.auto = true
  status = 429
  await ctx.onDownload(item)
  assert.equal(badge, '!')
  assert.equal(paused.length, 0)
  status = 202
  await ctx.onDownload({ ...item, referrer: 'https://notprivate.test/' })
  assert.equal(badge, 'II')
  assert.deepEqual(paused, [4])
  rules.endpoint = 'http://public.test/'
  await ctx.onDownload(item)
  assert.equal(badge, '!')
  assert.equal(sent.length, 3)
  assert.deepEqual(paused, [4])
  rules.endpoint = 'native'
  await ctx.request('native')
  assert.equal(sent[3].ping, true)
  assert.equal(await ctx.forward({ linkUrl: item.url, stream: true }), true)
  assert.equal(sent[4].stream, true)
  assert.equal(sent[4].url, 'https://example.test/file.ZIP?sig=1')
  assert.equal(await ctx.forward({ linkUrl: 'file:///private' }), false)
  assert.equal(sent.length, 5)
  await ctx.onDownload(item)
  assert.equal(sent.length, 6)
  assert.equal(sent[5].ping, true)
  await ctx.onDownload({ ...item, filename: 'movie.MP4' })
  assert.equal(sent.length, 8)
  assert.equal(sent[7].url, 'https://example.test/file.ZIP?sig=1')
}
test().catch((e) => {
  console.error(e)
  process.exitCode = 1
})
