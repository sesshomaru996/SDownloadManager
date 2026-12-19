const assert = require('node:assert/strict')
const vm = require('node:vm')
const fs = require('node:fs')

const document = new EventTarget()
class HTMLMediaElement {
  canPlayType() { return 'probably' }
}
const MediaSource = { isTypeSupported: () => true }
const mediaCapabilities = { decodingInfo: async () => ({ supported: true }) }
vm.runInNewContext(fs.readFileSync(__dirname + '/youtube-codec.js', 'utf8'), {
  document, HTMLMediaElement, MediaSource, navigator: { mediaCapabilities },
})
const video = new HTMLMediaElement()
const avc = 'video/mp4; codecs="avc1.640028"'
assert.equal(video.canPlayType(avc), 'probably')
document.dispatchEvent(new CustomEvent('sdm-youtube', { detail: 'vp8,vp9,av1,opus,fps' }))
for (const codec of ['vp8', 'vp9', 'vp09.00.51.08', 'av01.0.08M.08', 'opus']) {
  const type = 'video/webm; codecs="' + codec + '"'
  assert.equal(video.canPlayType(type), '')
  assert.equal(MediaSource.isTypeSupported(type), false)
}
assert.equal(video.canPlayType(avc), 'probably')
assert.ok(MediaSource.isTypeSupported('audio/mp4; codecs="mp4a.40.2"'))
assert.ok(!MediaSource.isTypeSupported(avc + '; framerate=60'))
for (const framerate of [30, 50, 59.94, 60]) {
  mediaCapabilities.decodingInfo({ video: { contentType: avc, framerate } })
    .then(info => assert.equal(info.supported, framerate < 59.94))
}
