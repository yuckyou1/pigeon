import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { createReadStream } from 'node:fs'
import { chmod, copyFile, mkdir, readFile, readdir, writeFile } from 'node:fs/promises'
import path from 'node:path'

const [first, second] = process.argv.slice(2)
const screenshots = new Set(['.png', '.jpg'])
const allowed = new Set([...screenshots, '.webm', '.txt', '.json'])
const root = path.resolve('acceptance-evidence')
const safe = /^[a-zA-Z0-9][a-zA-Z0-9_.-]{0,100}$/

async function checksum(file) {
  const hash = createHash('sha256')
  for await (const bytes of createReadStream(file)) hash.update(bytes)
  return hash.digest('hex')
}

function relativeInside(parent, value) {
  const absolute = path.resolve(parent, value)
  const relative = path.relative(parent, absolute)
  assert(relative && !relative.startsWith('..') && !path.isAbsolute(relative), 'Use a path inside the run directory.')
  return absolute
}

if (first === '--verify') {
  const dir = relativeInside(root, second)
  const manifest = JSON.parse(await readFile(path.join(dir, 'manifest.json'), 'utf8'))
  for (const entry of manifest.artifacts) {
    assert.equal(await checksum(relativeInside(dir, entry.path)), entry.sha256, entry.path)
  }
  console.log('Verified ' + manifest.artifacts.length + ' retained artifacts in ' + dir)
} else {
  const run = JSON.parse(await readFile(first, 'utf8'))
  assert(/^phase-[0-9]+(?:\.[0-9]+)?$/.test(run.phase) && safe.test(run.runId))
  assert(typeof run.source === 'string' && run.source.length < 160)
  const executableSha256 = await checksum(path.resolve(run.executable))
  const phase = path.join(root, run.phase)
  const folder = path.join(phase, run.runId)
  await mkdir(phase, { recursive: true })
  await mkdir(folder)
  const artifacts = []
  for (const group of run.groups) {
    assert(safe.test(group.name))
    const destination = path.join(folder, group.name)
    await mkdir(destination)
    for (const entry of await readdir(path.resolve(group.source), { withFileTypes: true })) {
      if (!entry.isFile() || !allowed.has(path.extname(entry.name)) || !safe.test(entry.name)) continue
      const retained = path.join(destination, entry.name)
      await copyFile(path.join(group.source, entry.name), retained)
      artifacts.push({ path: path.relative(folder, retained).replaceAll(path.sep, '/'), sha256: await checksum(retained) })
      await chmod(retained, 0o444)
    }
  }
  assert(artifacts.length > 0)
  const manifestFile = path.join(folder, 'manifest.json')
  await writeFile(manifestFile, JSON.stringify({
    runId: run.runId, timestamp: new Date().toISOString(), source: run.source, executableSha256,
    testResults: run.testResults, configuration: run.configuration, limitations: run.limitations,
    screenshots: artifacts.filter((entry) => screenshots.has(path.extname(entry.path))).map((entry) => entry.path),
    recordings: artifacts.filter((entry) => entry.path.endsWith('.webm')).map((entry) => entry.path), artifacts,
  }, null, 2) + '\n', { flag: 'wx' })
  await chmod(manifestFile, 0o444)
  console.log(manifestFile)
}
