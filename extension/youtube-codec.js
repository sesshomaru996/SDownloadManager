document.addEventListener('sdm-youtube', ({ detail }) => {
  if (typeof detail !== 'string') return
  const blocked = new Set(detail.split(','))
  const codecs = {
    h264: /\b(?:avc1|avc3|h264)\b/i,
    vp8: /\bvp0?8\b/i,
    vp9: /\bvp0?9\b/i,
    av1: /\b(?:av01|av1)\b/i,
    opus: /\bopus\b/i,
    aac: /\b(?:mp4a\.40|aac)\b/i,
  }
  const filters = Object.entries(codecs).filter(([name]) => blocked.has(name))
  function reject(type, fps) {
    if (typeof type !== 'string') return false
    if (blocked.has('fps') && /^video\//i.test(type)) {
      const rate = fps ?? type.match(/;\s*framerate\s*=\s*"?([\d.]+)/i)?.[1]
      if (Number(rate) >= 59.94) return true
    }
    return filters.some(([, pattern]) => pattern.test(type))
  }

  const media = HTMLMediaElement.prototype
  const canPlay = media.canPlayType
  media.canPlayType = function (type) {
    return reject(type) ? '' : canPlay.apply(this, arguments)
  }
  if (globalThis.MediaSource) {
    const supports = MediaSource.isTypeSupported
    MediaSource.isTypeSupported = function (type) {
      return !reject(type) && supports.apply(this, arguments)
    }
  }
  const capabilities = navigator.mediaCapabilities
  if (capabilities?.decodingInfo) {
    const decode = capabilities.decodingInfo
    capabilities.decodingInfo = function (config) {
      if (reject(config?.video?.contentType, config?.video?.framerate) || reject(config?.audio?.contentType))
        return Promise.resolve({ supported: false, smooth: false, powerEfficient: false, keySystemAccess: null })
      return decode.apply(this, arguments)
    }
  }
}, { once: true })
