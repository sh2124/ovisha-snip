// Prepares the files of a release: the installers under simple names, and latest.json, which the app reads to find updates.
// node scripts/latest.mjs <folder with the installers of every system> <web address of the release files> <output folder>
import { copyFileSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { basename, join } from 'node:path'

const [from, base, to] = process.argv.slice(2)
const version = process.env.VERSION ?? JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8')).version
const all = readdirSync(from, { recursive: true }).map((f) => join(from, String(f)))
mkdirSync(to, { recursive: true })

/** Copies the one file with this ending, and gives back what the app needs to update from it. */
function put(ending, name, signed = true) {
  const found = all.filter((f) => basename(f).endsWith(ending))
  if (found.length !== 1) throw new Error(`Expected one file that ends in ${ending} in ${from}, found ${found.length}`)
  copyFileSync(found[0], join(to, name))
  return signed && { signature: readFileSync(`${found[0]}.sig`, 'utf8').trim(), url: `${base}/${name}` }
}

const n = `Ovisha-Snip-${version}`
const windows = put(`_${version}_x64-setup.exe`, `${n}-setup.exe`)
// One app for both kinds of Mac. People download the disk image, and updates use the archive.
put(`_${version}_universal.dmg`, `${n}-mac.dmg`, false)
const mac = put('.app.tar.gz', `${n}-mac.app.tar.gz`)
const appimage = put(`_${version}_amd64.AppImage`, `${n}-linux.AppImage`)
const platforms = {
  'windows-x86_64': windows,
  'darwin-aarch64': mac,
  'darwin-x86_64': mac,
  'linux-x86_64': appimage,
  'linux-x86_64-appimage': appimage,
  'linux-x86_64-deb': put(`_${version}_amd64.deb`, `${n}-linux.deb`),
  'linux-x86_64-rpm': put(`-${version}-1.x86_64.rpm`, `${n}-linux.rpm`),
}
writeFileSync(join(to, 'latest.json'), JSON.stringify({ version, pub_date: new Date().toISOString(), platforms }, null, 2))
console.log(`Ready: ${readdirSync(to).join(', ')}`)
