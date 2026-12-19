const assert = require('node:assert/strict')
const merge = require('./delta.js')
const state = { revision: 1, prefs: { limit: 10 }, jobs: [{ id: 3 }, { id: 2 }, { id: 1 }] }
const next = merge(state, {
  revision: 3, jobs: [{ id: 5 }, { id: 4 }, { id: 2, bytes: 10 }], removed: [3],
})
assert.deepEqual(next.jobs.map(j => j.id), [5, 4, 2, 1])
assert.equal(next.jobs[2].bytes, 10)
assert.equal(next.jobs[3], state.jobs[2])
assert.equal(next.prefs, state.prefs)
assert.equal(next.revision, 3)
assert.deepEqual(merge(next, { full: true, jobs: [], removed: [], prefs: {}, revision: 9 }),
  { jobs: [], prefs: {}, revision: 9 })
