// Resolve the latest complete release once during deployment. Browsers can then
// follow plain links without making GitHub API calls or running JavaScript.
const fs = require('node:fs');
const releases = JSON.parse(fs.readFileSync(process.argv[2], 'utf8'));
const file = 'website/index.html';
const page = fs.readFileSync(file, 'utf8');
const version = page.match(/data-version>v(\d+\.\d+\.\d+)</)?.[1];
if (!version) throw new Error('Missing default download version');

function complete(release) {
  if (release.draft || !/^v\d+\.\d+\.\d+$/.test(release.tag_name)) return false;
  const stem = 'Macdows-' + release.tag_name.slice(1) + '-';
  const names = ['Windows-x64-Setup.exe', 'macOS-arm64.dmg', 'Windows-x64-Portable.zip'];
  const required = [...names.map((name) => stem + name), 'SHA256SUMS.txt'];
  return required.every((name) =>
    release.assets.some((asset) => asset.name === name && asset.state === 'uploaded' && asset.size > 0),
  );
}

const latest = releases
  .filter(complete)
  .sort((a, b) => Date.parse(b.published_at) - Date.parse(a.published_at))[0];
if (!latest) throw new Error('No release with both installers, portable ZIP and checksums');

const tag = latest.tag_name;
let html = page
  .replaceAll('v' + version, tag)
  .replaceAll('Macdows-' + version + '-', 'Macdows-' + tag.slice(1) + '-');
if (!latest.prerelease) {
  html = html.replace('data-zh="公开预览版">Public preview', 'data-zh="正式版">Stable release');
}
fs.writeFileSync(file, html);
console.log('Prepared download links for ' + tag);
