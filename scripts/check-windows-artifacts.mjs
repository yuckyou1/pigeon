import { readFile } from 'node:fs/promises'
import { homedir } from 'node:os'
import { basename, resolve } from 'node:path'

const fixtureMarkers = [
  '--controlled-workspace', 'PIGEON_QA_PROFILE', 'PIGEON_QA_CA',
  'fixture-clock-ms.txt', 'fixture-contacts.xlsx', 'fixture-inline.png', 'synthetic-controlled-imap-value',
]
const pathRoots = [
  ['checkout', process.cwd()], ['build user', homedir()],
  ['Cargo cache', process.env.CARGO_HOME], ['Rust toolchain', process.env.RUSTUP_HOME],
  ['Cargo target', process.env.CARGO_TARGET_DIR && resolve(process.env.CARGO_TARGET_DIR)],
]

function inspectArtifact(bytes) {
  const utf8 = bytes.toString('utf8').toLowerCase()
  const utf16 = [0, 1].map((offset) => bytes.subarray(offset).toString('utf16le').toLowerCase())
  const contains = (value) => [utf8, ...utf16].some((text) => text.includes(value.toLowerCase()))
  const fixtureMatches = fixtureMarkers.filter(contains)
  const localPaths = pathRoots.filter(([, path]) => path && path.length > 3 && [path, path.replaceAll('\\', '/')].some(contains))
    .map(([label]) => label)
  return { fixtureMatches, localPaths }
}

const paths = process.argv.slice(2)
if (!paths.length) throw new Error('Provide at least one Windows artifact to inspect.')
for (const path of paths) {
  const result = inspectArtifact(await readFile(path))
  console.log(JSON.stringify({ file: basename(path), ...result }))
  if (result.fixtureMatches.length || result.localPaths.length) process.exitCode = 1
}
