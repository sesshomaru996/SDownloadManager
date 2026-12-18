const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");
const path = require("node:path");
const read = file => fs.readFileSync(path.join(__dirname,file),"utf8");
const manifest = JSON.parse(read("manifest.json"));
assert.equal(manifest.manifest_version,3);
assert.ok(read(manifest.action.default_popup).includes("collect.js"));
const links = [
  "https://site.test/a.zip#fragment", "https://site.test/a.zip",
  "https://site.test/audio", "https://user:pwd@site.test/private",
  "magnet:?xt=urn:btih:123", "https://site.test/movie.torrent",
  "javascript:alert(1)", "data:text/plain,test"
].map(href => ({href, getAttribute: () => href}));
const resources = [
  {name:"https://cdn.test/list.M3U8?sig=a%2Fb"},
  {name:"https://cdn.test/manifest", contentType:"application/dash+xml"},
  {name:"https://cdn.test/skip.css"}
];
const window = {
  document:{querySelectorAll(s) {
    if(s.startsWith("a[")) return links;
    if(s.startsWith("audio")) return [{currentSrc:"https://site.test/audio"}, {src:"blob:xyz"}];
    return [];
  }},
  performance:{getEntriesByType: () => resources}
};
const result = vm.runInNewContext(read("collect.js") + "\ncollect()", {window,URL});
assert.deepEqual(Object.fromEntries(result.map(r=>[r.url,r.type])), {
  "https://site.test/a.zip":"link",
  "https://site.test/audio":"media",
  "magnet:?xt=urn:btih:123":"torrent",
  "https://site.test/movie.torrent":"torrent",
  "https://cdn.test/list.M3U8?sig=a%2Fb":"stream",
  "https://cdn.test/manifest":"stream"
});
assert.equal(result.length,6);
