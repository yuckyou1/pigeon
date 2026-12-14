import assert from 'node:assert/strict'
import { createHash } from 'node:crypto'
import { mkdir, readFile, readdir, writeFile } from 'node:fs/promises'
import path from 'node:path'

const input = process.argv[2]
const output = process.argv[3]
const data = async name => JSON.parse((await readFile(path.join(input, name), 'utf8')).replace(/^\uFEFF/, ''))
const [bom, rust, npm] = await Promise.all([
  data('windows-sbom.cdx.json'), data('rust-deps-private.json'), data('npm-licenses-private.json'),
])
const cargo = new Map(rust.packages.map(item => [`${item.name}@${item.version}`, item]))
const frontend = new Map(Object.values(npm).flatMap(group => group.flatMap(item => item.versions.map(version =>
  [`${item.name}@${version}`, item.paths[0]]))))
const licenseFiles = new Map()
const missing = []
const packages = []
const supplemental = output ? await data('vendor-notices/sources.json') : []
const noticeName = /^(licenses?|licences?|notice|copying|copyright)(?:$|[._ -])/i
for (const item of bom.components) {
  const coordinate = `${item.name}@${item.version}`
  const isRust = item.purl.startsWith('pkg:cargo/')
  const spec = cargo.get(coordinate)
  const directory = isRust ? path.dirname(spec.manifest_path) : frontend.get(coordinate)
  assert(directory, coordinate)
  const listing = await readdir(directory, { withFileTypes: true })
  const filenames = listing.filter(entry => entry.isFile() && noticeName.test(entry.name)).map(entry => entry.name).sort()
  if (isRust && spec.license_file && !filenames.includes(spec.license_file)) filenames.push(spec.license_file)
  if (listing.some(entry => entry.isDirectory() && entry.name === 'LICENSES')) {
    const nested = await readdir(path.join(directory, 'LICENSES'), { withFileTypes: true })
    filenames.push(...nested.filter(entry => entry.isFile()).map(entry => `LICENSES/${entry.name}`).sort())
  }
  const candidates = filenames.map(name => ({ filename: path.join(directory, name), label: name }))
  for (const { file, source } of supplemental.filter(entry => entry.package === coordinate)) {
    candidates.push({ filename: path.join(input, 'vendor-notices', coordinate, file), label: file, source })
  }
  const blocks = []
  for (const { filename, label, source } of candidates) {
    const body = (await readFile(filename, 'utf8')).replaceAll('\r\n', '\n').replace(/[ \t]+$/gm, '').trim()
    if (!body || body.includes('\0')) continue
    const id = createHash('sha256').update(body).digest('hex').slice(0, 16)
    if (!licenseFiles.has(id)) licenseFiles.set(id, { body, packages: [] })
    licenseFiles.get(id).packages.push(`${coordinate} (${label})`)
    blocks.push({ id, file: label, ...(source && { source }) })
  }
  if (!blocks.length) missing.push(coordinate)
  const license = item.licenses.map(entry => entry.license?.name ?? entry.expression).join(', ')
  const source = isRust ? `https://static.crates.io/crates/${item.name}/${item.name}-${item.version}.crate`
    : `https://registry.npmjs.org/${item.name}/-/${item.name.split('/').at(-1)}-${item.version}.tgz`
  packages.push({ purl: item.purl, license, notices: blocks, source })
}

await writeFile('THIRD_PARTY_NOTICES.txt', [
  'Pigeon — third-party notices for the Windows x64 package', '',
  'This inventory includes the resolved Windows Cargo graph (including build dependencies) and frontend production dependencies.',
  'Package coordinates identify the exact upstream versions. Obtain source from crates.io and npm using the listed versions.',
  'For the MPL-2.0 components, obtain the matching source archives from the links below under the MPL-2.0. Downloaders of a public Pigeon binary should also receive the matching MPL source bundle.',
  'Microsoft Edge WebView2 Evergreen is a separate Microsoft prerequisite. The app links the Microsoft WebView2 SDK loader under the Microsoft SDK terms. See THIRD_PARTY_NOTICES.md for installer and platform attribution.',
  'Pigeon itself is provided under the MIT terms in LICENSE.',
  '', 'Package | declared license | license notice references | exact published source package',
  ...packages.map(({ purl, license, notices, source }) => `${purl} | ${license} | ${notices.map(item => item.id).join(', ') || 'see package source'} | ${source}`), '',
  ...[...licenseFiles.entries()].flatMap(([id, {body, packages: associated}]) => [
    `Notice ${id} — ${associated.join(', ')}`, '', body, '',
  ]),
].join('\n').trimEnd() + '\n')
if (output) {
  await mkdir(output, { recursive: true })
  await writeFile(path.join(output, 'windows-license-inventory.json'), JSON.stringify(packages, null, 2) + '\n')
  await writeFile(path.join(output, 'windows-sbom.cdx.json'), JSON.stringify(bom, null, 2) + '\n')
}
await writeFile(path.join(input, 'license-review.json'), JSON.stringify({
  packages: packages.length, uniqueNoticeTexts: licenseFiles.size, packagesWithoutLocalLicenseText: missing,
}, null, 2) + '\n')
console.log(`${packages.length} packages, ${licenseFiles.size} unique notice texts, ${missing.length} without local text.`)
