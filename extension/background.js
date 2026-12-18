if (typeof importScripts === 'function') importScripts('capture.js')

api.runtime.onInstalled.addListener(() => {
  api.contextMenus.create({
    id: 'fluxdown',
    title: api.i18n.getUILanguage().startsWith('vi') ? 'Gửi tới S Download Manager' : 'Send to S Download Manager',
    contexts: ['link', 'video', 'audio', 'image'],
    targetUrlPatterns: ['http://*/*', 'https://*/*'],
  })
})

async function forward(info, item) {
  const rules = await savedRules()
  if (item && (!rules || !matchesDownload(item, { ...rules, types: [] }))) return
  let text = '!'
  try {
    if (item) {
      const types = rules.endpoint === 'native' && await request('native')
      if (!matchesDownload(item, types ? { ...rules, types: types.split(',') } : rules)) return
    }
    const url = item ? item.finalUrl || item.url : info.linkUrl || info.srcUrl
    if (!url) throw Error('Missing URL')
    await request(rules?.endpoint ?? 'native', url, !!info?.stream)
    text = 'OK'
    // Acknowledgement means pending approval. Never cancel the original.
    if (item && rules.pause) {
      try {
        await api.downloads.pause(item.id)
        text = 'II'
      } catch {
        // May already have finished; the URL is still in the inbox.
      }
    }
  } catch {
    // Report the failure without exposing signed URLs or the session link.
    text = '!'
  }
  await api.action.setBadgeText({ text })
  return text !== '!'
}

api.runtime.onMessage.addListener((message, sender, reply) => {
  if (message?.op !== 'media' || sender.id !== api.runtime.id || !sender.tab) return
  forward({ linkUrl: message.url, stream: message.stream })
    .then((ok) => reply({ ok }), () => reply({ ok: false }))
  return true
})

api.contextMenus.onClicked.addListener((info) => {
  if (info.menuItemId === 'fluxdown') return forward(info)
})

function watch() {
  if (api.downloads && !api.downloads.onCreated.hasListener(onDownload))
    api.downloads.onCreated.addListener(onDownload)
}
function onDownload(item) {
  return forward(null, item)
}
watch()
api.permissions.onAdded.addListener(watch)
