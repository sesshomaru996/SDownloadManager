const assert = require('node:assert/strict')
const fs = require('node:fs')
const vm = require('node:vm')
const source = fs.readFileSync(__dirname + '/media.js', 'utf8')
const ctx = { URL, AbortSignal, TextDecoder }
vm.runInNewContext(source, ctx)
const base = new URL('https://cdn.example.org/video/index.m3u8?sig=only-master')
const playlist = `#EXTM3U
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID="aud",NAME="English, UK",LANGUAGE="en",URI="../audio.m3u8"
#EXT-X-STREAM-INF:RESOLUTION=1280x720,CODECS="avc1.4d401e,mp4a.40.2",BANDWIDTH=1250000
720?sig=abc#ignore
#EXT-X-STREAM-INF:BANDWIDTH=1250000
720?sig=abc
#EXT-X-STREAM-INF:BANDWIDTH=1234
file:///unsafe
#EXT-X-STREAM-INF:BANDWIDTH=1234
https://name:password@example.org/index.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=128000,CODECS="mp4a.40.2"
/audio/index.m3u8`
const tracks = ctx.fluxDownVariants(playlist, base)
assert.equal(tracks.length, 3)
assert.equal(tracks[0].label, 'English, UK')
assert.equal(tracks[0].url.href, 'https://cdn.example.org/audio.m3u8')
assert.ok(tracks[0].audio && tracks[2].audio && !tracks[1].audio)
assert.equal(tracks[1].url.href, 'https://cdn.example.org/video/720?sig=abc')
assert.equal(tracks[1].label, '720p · 1250 kb/s')
assert.ok(tracks.every((track) => track.playlist))
assert.equal(ctx.fluxDownVariants(playlist + '\n#EXT-X-SESSION-KEY:METHOD=SAMPLE-AES', base), null)
assert.equal(ctx.fluxDownVariants('#EXTM3U\n#EXTINF:4\npart.ts', base).length, 0)
assert.throws(() => ctx.fluxDownVariants('<!DOCTYPE MPD><MPD></MPD>', base))
assert.equal(ctx.fluxDownMediaURL('data:text/plain,1'), undefined)
assert.equal(ctx.fluxDownMediaURL('https://example.com/' + 'a'.repeat(4096)), undefined)
async function testManifest() {
  ctx.fetch = async (url, opts) => {
    assert.equal(url, base)
    assert.equal(opts.credentials, 'omit')
    assert.equal(opts.redirect, 'error')
    assert.equal(opts.referrerPolicy, 'no-referrer')
    return new Response(playlist)
  }
  assert.equal((await ctx.fluxDownManifest(base)).length, 3)
  ctx.fetch = async () => new Response('a'.repeat(1024 * 1024 + 1))
  await assert.rejects(ctx.fluxDownManifest(base))
  ctx.fetch = async () => new Response(playlist, { status: 403 })
  await assert.rejects(ctx.fluxDownManifest(base))
}
testManifest().catch((error) => {
  console.error(error)
  process.exitCode = 1
})
