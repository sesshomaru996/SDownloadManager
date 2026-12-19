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
const grouped = ctx.fluxDownVariants(playlist.replace('RESOLUTION=', 'AUDIO="aud",RESOLUTION='), base)
assert.equal(grouped[1].url, base)
assert.equal(grouped[1].stream_video_id, 0)
assert.equal(grouped[1].stream_audio_id, 0)

// Node has no DOMParser. Expose the same attribute lookups for this small XML fixture.
ctx.DOMParser = class {
  parseFromString(xml) {
    const element = (attrs) => ({ getAttribute: (key) => attrs.match(new RegExp('\\b' + key + '="([^"]*)"'))?.[1] })
    const reps = []
    for (const [, attrs, body] of xml.matchAll(/<AdaptationSet([^>]*)>(.*?)<\/AdaptationSet>/gs)) {
      for (const [, rep] of body.matchAll(/<Representation([^>]*)>/g))
        reps.push({ ...element(rep), parentElement: element(attrs) })
    }
    return { documentElement: { localName: 'MPD' },
      getElementsByTagNameNS: (_, name) => name === 'Representation' ? reps : [] }
  }
}
const mpd = new URL('https://cdn.example.org/show.mpd?token=x')
const dash = ctx.fluxDownVariants(`<MPD><Period>
  <AdaptationSet mimeType="video/mp4" codecs="avc1"><SegmentTemplate media="$Number$.m4s"/>
    <Representation id="lo" bandwidth="200000" height="360"/>
    <Representation id="hi" bandwidth="1500000" width="1280" height="720"/>
  </AdaptationSet>
  <AdaptationSet contentType="audio" lang="en">
    <Representation id="99" bandwidth="64000" codecs="mp4a"><BaseURL>a.mp4</BaseURL><SegmentBase/></Representation>
    <Representation id="77" bandwidth="128000" codecs="mp4a"/>
  </AdaptationSet>
</Period></MPD>`, mpd)
assert.equal(dash.length, 4)
assert.equal(dash[1].url, mpd)
assert.equal(dash[1].label, '1280×720 · 1500 kb/s · avc1')
assert.equal(dash[1].stream_video_id, 1)
assert.equal(dash[1].stream_audio_id, 1)
assert.equal(dash[2].stream_audio_id, 0)
assert.equal(dash[2].stream_video_id, undefined)
assert.equal(dash[2].label, 'en · 64 kb/s · mp4a')
async function testManifest() {
  ctx.fetch = async (url, opts) => {
    assert.equal(url, base)
    assert.equal(opts.credentials, 'include')
    assert.equal(opts.redirect, 'error')
    assert.equal(opts.referrerPolicy, 'strict-origin-when-cross-origin')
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
