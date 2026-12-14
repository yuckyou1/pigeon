import assert from 'node:assert/strict'
import { readFileSync, writeFileSync } from 'node:fs'

const text = (path) => readFileSync(path, 'utf8').replaceAll('\r\n', '\n')
const config = JSON.parse(text('src-tauri/tauri.conf.json'))
const capability = JSON.parse(text('src-tauri/capabilities/workspace-main.json'))
assert.deepEqual(config.app.security.capabilities, ['workspace-main'])
assert.equal(capability.local, true)
assert.equal(capability.remote, undefined)
assert.deepEqual(capability.webviews, ['main'])
assert.deepEqual(capability.windows ?? [], [])

const registry = text('src-tauri/src/main.rs').match(/tauri::generate_handler!\[(.*?)\];/s)[1]
const declared = text('src-tauri/build.rs').match(/\.commands\(&\[(.*?)\]\)/s)[1]
const handlers = registry.split(',').map((entry) => entry.trim()).filter(Boolean)
const names = handlers.map((entry) => entry.split('::').at(-1))
const grants = names.map((name) => 'allow-' + name.replaceAll('_', '-'))
assert.equal(new Set(names).size, names.length)
assert.deepEqual([...grants].sort(), [...capability.permissions].sort())
assert.deepEqual([...names].sort(), [...declared.matchAll(/"([a-z_]+)"/g)].map((match) => match[1]).sort())

const riskByModule = {
  workspace: 'Workspace status and appearance',
  phase2: 'Private contacts and list membership',
  import_commands: 'Selected files and private contact data',
  account_commands: 'Sender configuration; credential input only',
  suppression_commands: 'Private opt-out addresses; eligibility changes',
  studio_commands: 'Drafts, recipient data and managed attachment metadata',
  delivery_commands: 'Recipient attempts, scheduling and dispatch authority',
  inbox_commands: 'Private message metadata/content and opt-out decisions',
  sequence_commands: 'Recipient enrollment and follow-up authorization',
  operations_commands: 'Private business records, reporting and recovery',
}
const risks = {
  account_save: 'Credential input to OS vault; no secret output',
  account_verify: 'Authenticated TLS check for configured server; redacted result',
  attachment_inline_preview: 'Returns verified, bounded PNG or JPEG bytes from the managed workspace by digest',
  operational_export: 'Native save picker; allowlisted redacted diagnostics',
  ops_backup_create: 'Native consent and picker; plaintext records without vault credentials',
  ops_backup_restore: 'Native consent and picker; replaces workspace while dispatch remains stopped',
  ops_report_export: 'Native save picker; private selected report fields',
  delivery_launch: 'Queues a prepared execution after explicit review and durable safety checks',
  delivery_launch_sequence: 'Queues a reviewed execution and enrollments under freshness and delivery checks',
  delivery_resolve: 'Explicit reconciliation of durable submission state',
}
const citations = []
const rows = handlers.map((entry, i) => {
  const split = entry.split('::')
  const module = split.length === 2 ? split[0] : 'workspace'
  const name = names[i]
  const source = `../src-tauri/src/${module}.rs`
  const content = text('src-tauri/src/' + module + '.rs')
  const fn = new RegExp(`pub(?:\\(crate\\))? (?:async )?fn ${name}(?:<[^>]+>)?\\(\\s*([\\s\\S]*?)\\)\\s*(?:->\\s*([^{}]*?))?\\{`).exec(content)
  assert(fn, `${module}::${name}`)
  const inputs = fn[1].replace(/\bapp: AppHandle(?:<[^>]+>)?,?\s*/, '').replace(/\s+/g, ' ').replace(/,\s*$/, '').trim()
  const safe = (value) => value.replaceAll('|', '\\|')
  citations.push({ command: name, capability: 'workspace-main', permission: grants[i], origin: 'local app',
    window: 'main', webview: 'main', inputs, source, risk: risks[name] ?? riskByModule[module] })
  return `| \`${name}\` | \`${grants[i]}\` | ${inputs ? '\`' + safe(inputs) + '\`' : 'No renderer arguments'} | [${name.replaceAll('_', ' ')}](${source}) | ${risks[name] ?? riskByModule[module]} | A / D |`
})

const document = `# Phase 7.1 production IPC authorization matrix

All ${names.length} commands require the \`workspace-main\` capability and the permission in their row. All are local app origin only. The application invoke handler also requires both the owning window label and the WebView label to be \`main\`. The navigation guard and the scriptless email/template viewer are separate layers. No remote capability or plugin command is granted.

**A** is the compiled Tauri authority grant for the local main context. **D** is the denial result for a synthetic remote origin and a non-main WebView, together with the application's checked window/WebView label guard. The matrix integrity check compares handler registration, the generated manifest declaration, and the capability grants one to one. This validates authorization for every row. Domain operations and payload behavior are additionally exercised by the Rust suites and selected native workflows. The matrix does not imply that every mutation was sent from an actual remote WebView or that every business parameter was fuzzed.

Input requirements show renderer-supplied Rust types. Body fields are deserialized before domain validation. Invalid state, IDs, revisions, limits, SQL parameters, TLS options and confirmations remain checked by the linked handlers and their domain modules. File selection and file replacement use dedicated native commands with picker, path, and file validation. A password can be provided to account setup for storage. Account results contain flags and endpoint metadata, with no password or vault-slot value.

| Production command | Permission | Typed input | Privileged operation | Sensitive-data risk | Authorization checks |
| --- | --- | --- | --- | --- | --- |
${rows.join('\n')}
`
const flags = process.argv.slice(2)
if (flags.includes('--write')) writeFileSync('docs/PHASE_7_1_IPC.md', document)
else assert.equal(text('docs/PHASE_7_1_IPC.md'), document, 'Regenerate with node scripts/ipc-inventory.mjs --write')
if (flags.includes('--json')) console.log(JSON.stringify(citations, null, 2))
else console.log(`Verified ${names.length} production commands against their manifest and capability grants.`)
