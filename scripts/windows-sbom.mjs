import { readFile, writeFile } from 'node:fs/promises'
import { randomUUID } from 'node:crypto'
import path from 'node:path'

// Inputs come from locked, Windows-filtered cargo metadata and the installed pnpm graph.
const directory = process.argv[2]
const read = async (name) => JSON.parse(await readFile(path.join(directory, name), 'utf8'))
const [cargo, [pnpm], licenses] = await Promise.all([
  read('rust-deps-private.json'), read('npm-deps-private.json'), read('npm-licenses-private.json'),
])
const root = { type: 'application', name: 'Pigeon', version: pnpm.version, 'bom-ref': 'pigeon' }
const components = new Map()
const dependencies = new Map([['pigeon', new Set()]])
const cargoRefs = new Map()
const component = (ecosystem, name, version, license, scope) => {
  const purl = `pkg:${ecosystem}/${name.split('/').map(encodeURIComponent).join('/')}@${encodeURIComponent(version)}`
  components.set(purl, { type: 'library', name, version, purl, 'bom-ref': purl, scope,
    ...(license ? { licenses: [{ license: { name: license } }] } : {}) })
  if (!dependencies.has(purl)) dependencies.set(purl, new Set())
  return purl
}

for (const item of cargo.packages) {
  const ref = item.id === cargo.resolve.root ? 'pigeon' : component('cargo', item.name, item.version, item.license, 'required')
  cargoRefs.set(item.id, ref)
}
for (const { id, deps } of cargo.resolve.nodes) {
  const list = dependencies.get(cargoRefs.get(id))
  for (const { pkg, dep_kinds: kinds } of deps) {
    if (kinds.some(({ kind }) => kind !== 'dev')) list.add(cargoRefs.get(pkg))
  }
}

const npmLicenses = new Map(Object.entries(licenses).flatMap(([license, entries]) => entries.flatMap(({ name, versions }) =>
  versions.map((version) => [name + '@' + version, license]))))
const visited = new Set()
function addNpm(entries, parent) {
  for (const [name, info] of Object.entries(entries ?? {})) {
    if (!info.version) continue
    const ref = component('npm', name, info.version, npmLicenses.get(name + '@' + info.version), 'required')
    dependencies.get(parent).add(ref)
    if (visited.has(ref)) continue
    visited.add(ref)
    addNpm(info.dependencies, ref)
    addNpm(info.optionalDependencies, ref)
  }
}
addNpm(pnpm.dependencies, 'pigeon')

const reachable = new Set()
function visit(ref) {
  if (reachable.has(ref)) return
  reachable.add(ref)
  for (const edge of dependencies.get(ref)) visit(edge)
}
visit('pigeon')
const entries = [...components.values()].filter((item) => reachable.has(item.purl))
  .sort((a, b) => a.purl.localeCompare(b.purl))
await writeFile(path.join(directory, 'windows-sbom.cdx.json'), JSON.stringify({
  bomFormat: 'CycloneDX', specVersion: '1.5', version: 1, serialNumber: `urn:uuid:${randomUUID()}`,
  metadata: { timestamp: new Date().toISOString(), component: root, properties: [
    { name: 'pigeon:target', value: 'x86_64-pc-windows-msvc' },
    { name: 'pigeon:scope', value: 'Resolved Cargo non-dev graph including build dependencies and pnpm production graph. WebView2 and installer prerequisites are separate.' },
  ] },
  components: entries,
  dependencies: [...reachable].sort().map((ref) => ({ ref, dependsOn: [...dependencies.get(ref)].sort() })),
}, null, 2) + '\n')
console.log(`Inventoried ${entries.length} unique package coordinates, ${entries.filter((item) => !item.licenses).length} without declared license metadata.`)
