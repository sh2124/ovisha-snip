// Prepares the files of a release: the installer under a simple name, and latest.json, which the app reads to find updates.
// node scripts/latest.mjs <folder with the installer> <web address of the release files> <output folder>
import { copyFileSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs'

const [from, base, to] = process.argv.slice(2)
const version = process.env.VERSION ?? JSON.parse(readFileSync('src-tauri/tauri.conf.json', 'utf8')).version
const setup = readdirSync(from).find((f) => f.endsWith(`_${version}_x64-setup.exe`))
if (!setup) throw new Error(`There is no installer for ${version} in ${from}`)
const name = `Ovisha-Snip-${version}-setup.exe`
mkdirSync(to, { recursive: true })
copyFileSync(`${from}/${setup}`, `${to}/${name}`)
const file = { signature: readFileSync(`${from}/${setup}.sig`, 'utf8').trim(), url: `${base}/${name}` }
writeFileSync(`${to}/latest.json`, JSON.stringify({ version, pub_date: new Date().toISOString(), platforms: { 'windows-x86_64': file } }, null, 2))
console.log(`Ready: ${name} and latest.json`)
