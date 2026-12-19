;(function (root) {
  const MAX_BATCH = 10000
  const TOKEN_RE = /\[(?:(\d+)-(\d+)|([a-z])-([a-z])|([A-Z])-([A-Z]))(?::(\d+))?\]/g

  function isJsonList(raw) {
    const trimmed = String(raw || '').trim()
    if (!/^[\[{]/.test(trimmed)) return false
    try {
      const parsed = JSON.parse(trimmed)
      return parsed !== null && typeof parsed === 'object'
    } catch {
      return false
    }
  }

  function parseBatchLine(line) {
    const str = String(line || '')
    const parts = []
    const ranges = []
    let last = 0
    let match
    TOKEN_RE.lastIndex = 0

    while ((match = TOKEN_RE.exec(str)) !== null) {
      parts.push(str.slice(last, match.index))
      last = match.index + match[0].length

      const step = match[7] !== undefined ? Number(match[7]) : 1
      if (!Number.isSafeInteger(step) || step <= 0) {
        return { hasPattern: true, error: 'step', count: 0, parts: [], ranges: [] }
      }

      if (match[1] !== undefined) {
        const start = Number(match[1])
        const end = Number(match[2])
        if (!Number.isSafeInteger(start) || !Number.isSafeInteger(end)) {
          return { hasPattern: true, error: 'limit', count: Infinity, parts: [], ranges: [] }
        }
        const dir = start <= end ? 1 : -1
        const count = Math.floor(Math.abs(end - start) / step) + 1
        ranges.push({ type: 'num', start, dir, step, width: match[1].length, count })
      } else {
        const a = match[3] || match[5]
        const b = match[4] || match[6]
        const start = a.charCodeAt(0)
        const end = b.charCodeAt(0)
        const dir = start <= end ? 1 : -1
        const count = Math.floor(Math.abs(end - start) / step) + 1
        ranges.push({ type: 'alpha', start, dir, step, width: 1, count })
      }
    }

    if (!ranges.length) {
      return { hasPattern: false, error: null, count: 1, parts: [str], ranges: [] }
    }

    parts.push(str.slice(last))

    let count = 1
    for (const r of ranges) {
      count *= r.count
      if (!Number.isSafeInteger(count)) {
        count = Infinity
        break
      }
    }

    return { hasPattern: true, error: null, count, parts, ranges }
  }

  function formatRangeValue(range, offset) {
    const val = range.start + range.dir * offset * range.step
    if (range.type === 'num') return String(val).padStart(range.width, '0')
    return String.fromCharCode(val)
  }

  function itemAt(parsed, index) {
    if (!parsed.hasPattern) return parsed.parts[0]
    const n = parsed.ranges.length
    const chosen = new Array(n)
    let rem = index
    for (let i = n - 1; i >= 0; i--) {
      const r = parsed.ranges[i]
      const offset = rem % r.count
      rem = Math.floor(rem / r.count)
      chosen[i] = formatRangeValue(r, offset)
    }
    let out = parsed.parts[0]
    for (let i = 0; i < n; i++) out += chosen[i] + parsed.parts[i + 1]
    return out
  }

  function itemAtFromEnd(parsed, fromEndOffset) {
    if (!parsed.hasPattern) return parsed.parts[0]
    const n = parsed.ranges.length
    const chosen = new Array(n)
    let rem = fromEndOffset
    for (let i = n - 1; i >= 0; i--) {
      const r = parsed.ranges[i]
      const offset = r.count - 1 - (rem % r.count)
      rem = Math.floor(rem / r.count)
      chosen[i] = formatRangeValue(r, offset)
    }
    let out = parsed.parts[0]
    for (let i = 0; i < n; i++) out += chosen[i] + parsed.parts[i + 1]
    return out
  }

  function splitLines(raw) {
    return String(raw || '')
      .split(/\r?\n/)
      .map((s) => s.trim())
      .filter(Boolean)
  }

  function hasBatchPattern(raw) {
    if (isJsonList(raw)) return false
    return splitLines(raw).some((line) => parseBatchLine(line).hasPattern)
  }

  function collectHead(parsedLines, limit) {
    const out = []
    for (const p of parsedLines) {
      for (let i = 0; i < p.count && out.length < limit; i++) {
        out.push(itemAt(p, i))
      }
      if (out.length >= limit) break
    }
    return out
  }

  function collectTail(parsedLines, limit) {
    const rev = []
    for (let li = parsedLines.length - 1; li >= 0 && rev.length < limit; li--) {
      const p = parsedLines[li]
      for (let off = 0; off < p.count && rev.length < limit; off++) {
        rev.push(itemAtFromEnd(p, off))
      }
    }
    return rev.reverse()
  }

  function previewBatch(raw, max = MAX_BATCH) {
    if (isJsonList(raw)) {
      return { hasPattern: false, total: 0, head: [], tail: [], error: null }
    }
    const lines = splitLines(raw)
    if (!lines.length) {
      return { hasPattern: false, total: 0, head: [], tail: [], error: null }
    }

    const parsed = lines.map(parseBatchLine)
    const hasPattern = parsed.some((p) => p.hasPattern)
    if (!hasPattern) {
      return { hasPattern: false, total: lines.length, head: [], tail: [], error: null }
    }

    if (parsed.some((p) => p.error === 'step')) {
      return { hasPattern: true, total: 0, head: [], tail: [], error: 'step' }
    }

    let total = 0
    for (const p of parsed) {
      if (p.error === 'limit' || !Number.isFinite(p.count) || !Number.isSafeInteger(total + p.count)) {
        total = Infinity
        break
      }
      total += p.count
    }

    const error = total > max ? 'limit' : null
    if (total <= 6) {
      return { hasPattern: true, total, head: collectHead(parsed, total), tail: [], error }
    }
    return {
      hasPattern: true,
      total,
      head: collectHead(parsed, 3),
      tail: collectTail(parsed, 3),
      error,
    }
  }

  function expandBatchLines(raw, max = MAX_BATCH) {
    const lines = splitLines(raw)
    if (!lines.length) return []

    const parsed = lines.map(parseBatchLine)
    if (parsed.some((p) => p.error === 'step')) {
      const err = new Error('Invalid batch step')
      err.code = 'step'
      throw err
    }

    let total = 0
    for (const p of parsed) {
      if (p.error === 'limit' || !Number.isFinite(p.count) || total + p.count > max) {
        const err = new Error('Batch limit exceeded')
        err.code = 'limit'
        err.total = !Number.isFinite(p.count) ? Infinity : total + p.count
        err.max = max
        throw err
      }
      total += p.count
    }

    const out = []
    for (const p of parsed) {
      for (let i = 0; i < p.count; i++) {
        out.push(itemAt(p, i))
      }
    }
    return out
  }

  const api = { MAX_BATCH, hasBatchPattern, parseBatchLine, previewBatch, expandBatchLines }
  if (typeof module !== 'undefined' && module.exports) module.exports = api
  else root.Batch = api
})(typeof globalThis !== 'undefined' ? globalThis : this)
