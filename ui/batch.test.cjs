const assert = require('node:assert/strict')
const Batch = require('./batch.js')

let passed = 0
function test(name, fn) {
  fn()
  passed++
  console.log('ok - ' + name)
}

test('zero-padded numeric range [001-100]', () => {
  const list = Batch.expandBatchLines('https://example.com/img[001-100].jpg')
  assert.equal(list.length, 100)
  assert.equal(list[0], 'https://example.com/img001.jpg')
  assert.equal(list[8], 'https://example.com/img009.jpg')
  assert.equal(list[98], 'https://example.com/img099.jpg')
  assert.equal(list[99], 'https://example.com/img100.jpg')
})

test('padding width follows start digits [01-120]', () => {
  const list = Batch.expandBatchLines('https://example.com/p[01-120].png')
  assert.equal(list.length, 120)
  assert.equal(list[0], 'https://example.com/p01.png')
  assert.equal(list[8], 'https://example.com/p09.png')
  assert.equal(list[9], 'https://example.com/p10.png')
  assert.equal(list[119], 'https://example.com/p120.png')
})

test('stepped numeric range [1-20:2]', () => {
  const list = Batch.expandBatchLines('https://example.com/ch[1-20:2].pdf')
  assert.deepEqual(
    list,
    [1, 3, 5, 7, 9, 11, 13, 15, 17, 19].map((n) => `https://example.com/ch${n}.pdf`),
  )
})

test('lowercase, uppercase, stepped and descending letter ranges', () => {
  const az = Batch.expandBatchLines('https://example.com/part-[a-z].bin')
  assert.equal(az.length, 26)
  assert.equal(az[0], 'https://example.com/part-a.bin')
  assert.equal(az[25], 'https://example.com/part-z.bin')

  assert.deepEqual(Batch.expandBatchLines('https://example.com/[A-F:2].zip'), [
    'https://example.com/A.zip',
    'https://example.com/C.zip',
    'https://example.com/E.zip',
  ])

  assert.deepEqual(Batch.expandBatchLines('https://example.com/[05-01].jpg'), [
    'https://example.com/05.jpg',
    'https://example.com/04.jpg',
    'https://example.com/03.jpg',
    'https://example.com/02.jpg',
    'https://example.com/01.jpg',
  ])

  assert.deepEqual(Batch.expandBatchLines('https://example.com/[d-a].txt'), [
    'https://example.com/d.txt',
    'https://example.com/c.txt',
    'https://example.com/b.txt',
    'https://example.com/a.txt',
  ])
})

test('multiple patterns on one line expand in Cartesian order', () => {
  const list = Batch.expandBatchLines('https://example.com/s[1-2]/e[01-03].mp4')
  assert.deepEqual(list, [
    'https://example.com/s1/e01.mp4',
    'https://example.com/s1/e02.mp4',
    'https://example.com/s1/e03.mp4',
    'https://example.com/s2/e01.mp4',
    'https://example.com/s2/e02.mp4',
    'https://example.com/s2/e03.mp4',
  ])
})

test('non-pattern brackets remain literal', () => {
  const inputs = [
    'https://example.com/[Sub] Show [1080p][UTF-8][en-US].mkv',
    'http://[::1]:8000/file.bin',
    'https://example.com/file[a-Z].bin',
    'https://example.com/api?filter[name]=abc',
  ]
  for (const url of inputs) {
    assert.equal(Batch.hasBatchPattern(url), false, url)
    assert.deepEqual(Batch.expandBatchLines(url), [url])
  }
})

test('mixed plain and pattern lines', () => {
  const raw = 'https://example.com/cover.jpg\nhttps://example.com/page[01-03].jpg'
  assert.equal(Batch.hasBatchPattern(raw), true)
  assert.deepEqual(Batch.expandBatchLines(raw), [
    'https://example.com/cover.jpg',
    'https://example.com/page01.jpg',
    'https://example.com/page02.jpg',
    'https://example.com/page03.jpg',
  ])
})

test('JSON array input is ignored as batch pattern', () => {
  const raw = '["https://example.com/a.zip", "https://example.com/b.zip"]'
  assert.equal(Batch.hasBatchPattern(raw), false)
  assert.equal(Batch.previewBatch(raw).hasPattern, false)
})

test('previewBatch returns full head for <=6 and first 3 / last 3 for >6', () => {
  const small = Batch.previewBatch('https://example.com/[1-5].jpg')
  assert.equal(small.hasPattern, true)
  assert.equal(small.total, 5)
  assert.equal(small.error, null)
  assert.equal(small.head.length, 5)
  assert.deepEqual(small.tail, [])

  const large = Batch.previewBatch('https://example.com/img[001-100].jpg')
  assert.equal(large.hasPattern, true)
  assert.equal(large.total, 100)
  assert.equal(large.error, null)
  assert.deepEqual(large.head, [
    'https://example.com/img001.jpg',
    'https://example.com/img002.jpg',
    'https://example.com/img003.jpg',
  ])
  assert.deepEqual(large.tail, [
    'https://example.com/img098.jpg',
    'https://example.com/img099.jpg',
    'https://example.com/img100.jpg',
  ])
})

test('max limit 10000 allowed, 10001 and huge ranges rejected quickly', () => {
  const exact = Batch.expandBatchLines('https://example.com/[00001-10000].bin')
  assert.equal(exact.length, 10000)
  assert.equal(exact[0], 'https://example.com/00001.bin')
  assert.equal(exact[9999], 'https://example.com/10000.bin')

  const over = Batch.previewBatch('https://example.com/[00001-10001].bin')
  assert.equal(over.hasPattern, true)
  assert.equal(over.total, 10001)
  assert.equal(over.error, 'limit')
  assert.throws(
    () => Batch.expandBatchLines('https://example.com/[00001-10001].bin'),
    (e) => e && e.code === 'limit',
  )

  const huge = Batch.previewBatch('https://example.com/[1-999999999].bin')
  assert.equal(huge.hasPattern, true)
  assert.equal(huge.error, 'limit')
  assert.equal(huge.head.length, 3)
  assert.equal(huge.tail.length, 3)
  assert.throws(
    () => Batch.expandBatchLines('https://example.com/[1-999999999].bin'),
    (e) => e && e.code === 'limit',
  )
})

test('invalid step :0 is flagged and rejected', () => {
  const prev = Batch.previewBatch('https://example.com/[1-10:0].jpg')
  assert.equal(prev.hasPattern, true)
  assert.equal(prev.error, 'step')
  assert.throws(
    () => Batch.expandBatchLines('https://example.com/[1-10:0].jpg'),
    (e) => e && e.code === 'step',
  )
})

console.log(`All ${passed} batch tests passed.`)
