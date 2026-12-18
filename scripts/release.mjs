// npm run release 0.4.1
// Sets the version everywhere, commits, tags and pushes. GitHub then builds and publishes it.
import { execFileSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'

const version = process.argv[2]
if (!/^\d+\.\d+\.\d+$/.test(version ?? '')) { console.error('Give the new version, for example: npm run release 0.4.1'); process.exit(1) }
const git = (...a) => execFileSync('git', a, { encoding: 'utf8' }).trim()
if (git('status', '--porcelain')) { console.error('Commit your changes first, then run this again.'); process.exit(1) }
if (git('tag', '-l', `v${version}`)) { console.error(`Version ${version} was already released.`); process.exit(1) }

const change = (file, find, put) => {
  const old = readFileSync(file, 'utf8'), text = old.replace(find, put)
  if (!find.test(old)) throw new Error(`No version found in ${file}`)
  writeFileSync(file, text)
}
change('package.json', /"version": "[^"]+"/, `"version": "${version}"`)
change('package-lock.json', /("name": "ovisha-snip",\s+"version": ")[^"]+/g, `$1${version}`)
change('src-tauri/tauri.conf.json', /"version": "[^"]+"/, `"version": "${version}"`)
change('src-tauri/Cargo.toml', /^version = "[^"]+"/m, `version = "${version}"`)
change('src-tauri/Cargo.lock', /(name = "ovisha-snip"\r?\nversion = ")[^"]+/, `$1${version}`)
if (git('status', '--porcelain')) git('commit', '-am', `Version ${version}`)
git('tag', `v${version}`)
git('push', 'origin', 'HEAD', `v${version}`)
console.log(`Version ${version} is on its way. Follow it on GitHub under Actions.`)
