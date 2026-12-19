// MAIN cannot read extension storage. Pass only the playback filters.
;(globalThis.browser || chrome).storage.local.get('youtube').then(({ youtube }) => {
  if (youtube?.enabled && Array.isArray(youtube.blocked) && youtube.blocked.length)
    document.dispatchEvent(new CustomEvent('sdm-youtube', { detail: youtube.blocked.join(',') }))
})
