function mergeQueue(state, { full, jobs, removed, ...metadata }) {
  if (full) return { ...metadata, jobs }
  const changed = new Map(jobs.map(job => [job.id, job]))
  const deleted = new Set(removed)
  const kept = []
  for (const job of state.jobs) {
    if (deleted.has(job.id)) continue
    kept.push(changed.get(job.id) || job)
    changed.delete(job.id)
  }
  // Queue inserts new jobs at the front, already in snapshot order.
  return { ...state, ...metadata, jobs: [...changed.values(), ...kept] }
}

if (typeof module !== 'undefined') module.exports = mergeQueue
