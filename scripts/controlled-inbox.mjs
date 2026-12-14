import { createServer } from 'node:net'
import { readFile, writeFile } from 'node:fs/promises'
import path from 'node:path'
import tls from 'node:tls'
import { fileURLToPath } from 'node:url'
import { controlledCertificate } from './controlled-mail.mjs'

export const inboxLogin = { user: 'inbound@example.test', password: 'synthetic-controlled-imap-value' }
export const inboxDate = '07-Dec-2026 12:10:00 +0000'

function material(message) {
  const raw = Buffer.from(message.raw)
  const boundary = raw.indexOf('\r\n\r\n')
  const header = raw.subarray(0, boundary + 4)
  const body = raw.subarray(boundary + 4)
  const type = /content-type:\s*text\/(html|plain)/i.exec(header.toString())?.[1]?.toUpperCase() ?? 'PLAIN'
  const encoding = /content-transfer-encoding:\s*(base64|quoted-printable)/i.exec(header.toString())?.[1]?.toUpperCase() ?? '8BIT'
  const bodyStructure = message.structure ?? `("TEXT" "${type}" ("CHARSET" "UTF-8") NIL NIL "${encoding}" ${body.length} 1 NIL NIL)`
  const get = (section) => {
    if (section === 'HEADER') return header
    if (section === 'TEXT') return body
    if (message.sections?.[section] !== undefined) return Buffer.from(message.sections[section])
    return undefined
  }
  return { raw, bodyStructure, get }
}

export async function controlledInbox(dir, readConfiguration, credentials = inboxLogin, sharedMaterial) {
  const { key, cert, ca } = sharedMaterial ?? await controlledCertificate(dir)
  const tlsOptions = { key, cert, minVersion: 'TLSv1.2' }
  const context = tls.createSecureContext(tlsOptions)
  const sockets = new Set()
  const observed = { sessions: 0, authRejected: 0, authAccepted: 0, search: 0, fetch: [], mutations: 0, unapproved: 0 }
  const expected = Buffer.from('\0' + credentials.user + '\0' + credentials.password)

  function serve(socket, secure, greet) {
    sockets.add(socket)
    socket.on('close', () => sockets.delete(socket))
    socket.on('error', () => {})
    socket.setTimeout(25_000, () => socket.destroy())
    if (greet) socket.write('* OK synthetic IMAP service\r\n')
    let selected, waiting, authenticated = false, pending = '', serial = Promise.resolve()
    const reply = (value) => socket.write(value + '\r\n')
    const frame = (prefix, literal, suffix) => socket.write(Buffer.concat([Buffer.from(prefix), literal, Buffer.from(suffix)]))
    async function command(line) {
      if (waiting) {
        const value = Buffer.from(line, 'base64')
        const config = await readConfiguration()
        authenticated = secure && value.equals(expected) && !config.rejectAuth
        value.fill(0)
        if (authenticated) observed.authAccepted++
        else observed.authRejected++
        reply(waiting + (authenticated ? ' OK authenticated' : ' NO credentials rejected'))
        waiting = undefined
        return
      }
      const parsed = /^([\w]+) (.+)$/.exec(line)
      if (!parsed) { socket.destroy(); return }
      const [, tag, request] = parsed
      if (request === 'CAPABILITY') {
        reply('* CAPABILITY IMAP4rev1 ' + (secure ? 'AUTH=PLAIN LOGINDISABLED' : 'STARTTLS'))
        reply(tag + ' OK capabilities')
      } else if (!secure && request === 'STARTTLS') {
        socket.pause(); socket.off('data', receive)
        reply(tag + ' OK upgrade')
        const encrypted = new tls.TLSSocket(socket, { isServer: true, secureContext: context })
        serve(encrypted, true, false)
        encrypted.resume()
      } else if (secure && request === 'AUTHENTICATE PLAIN') {
        waiting = tag
        reply('+ ')
      } else if (!authenticated) {
        observed.unapproved++
        reply(tag + ' NO authenticate')
      } else if (request.startsWith('EXAMINE ')) {
        selected = /^EXAMINE "([A-Za-z0-9_ ./-]+)"$/.exec(request)?.[1]
        const config = await readConfiguration()
        if (config.offline) { socket.destroy(); return }
        const mailbox = config.mailboxes[selected]
        if (!mailbox) { reply(tag + ' NO absent folder'); return }
        observed.sessions++
        reply('* ' + mailbox.messages.length + ' EXISTS')
        reply('* OK [UIDVALIDITY ' + mailbox.validity + '] validity')
        reply('* OK [UIDNEXT ' + (mailbox.next ?? Math.max(0, ...mailbox.messages.map((m) => m.uid)) + 1) + '] high water')
        reply(tag + ' OK [READ-ONLY] selected')
      } else if (selected && request.startsWith('UID SEARCH UID ')) {
        const bounds = /^UID SEARCH UID (\d+):(\d+)( SINCE .+)?$/.exec(request)
        const config = await readConfiguration()
        if (!bounds || config.offline) { socket.destroy(); return }
        observed.search++
        const [, first, last] = bounds
        const uids = config.mailboxes[selected].messages.filter((entry) => entry.uid >= Number(first) && entry.uid <= Number(last))
          .map((entry) => entry.uid)
        if (config.duplicateSearch && uids.length) uids.push(uids[0])
        reply('* SEARCH' + (uids.length ? ' ' + uids.join(' ') : ''))
        reply(tag + ' OK search')
      } else if (selected && request.startsWith('UID FETCH ')) {
        const fields = /^UID FETCH (\d+) \(UID (.*)\)$/.exec(request)
        const config = await readConfiguration()
        if (!fields || config.offline) { socket.destroy(); return }
        const [, value, data] = fields
        const uid = Number(value)
        if (config.disconnectUid === uid) { socket.destroy(); return }
        if (config.delayMs) await new Promise((resolve) => setTimeout(resolve, config.delayMs))
        const message = config.mailboxes[selected].messages.find((entry) => entry.uid === uid)
        if (message) {
          const fetch = /BODY\.PEEK\[([\dA-Z.]+)\]<0\.(\d+)>$/.exec(data)
          if (!fetch) { observed.unapproved++; reply(tag + ' BAD unsupported fetch'); return }
          const [, section, count] = fetch
          observed.fetch.push({ mailbox: selected, uid, section })
          const mime = material(message)
          const literal = mime.get(section)?.subarray(0, Number(count))
          let prefix = '* 1 FETCH (UID ' + uid
          if (data.startsWith('INTERNALDATE ')) prefix += ' INTERNALDATE "' + (message.date ?? inboxDate)
            + '" RFC822.SIZE ' + mime.raw.length + ' BODYSTRUCTURE ' + mime.bodyStructure
          if (literal) frame(prefix + ' BODY[' + section + ']<0> {' + literal.length + '}\r\n', literal, ')\r\n')
          else reply(prefix + ' BODY[' + section + ']<0> NIL)')
        }
        reply(tag + ' OK fetched')
      } else {
        if (/\b(STORE|EXPUNGE|DELETE|MOVE|COPY|APPEND|SELECT)\b/.test(request)) observed.mutations++
        observed.unapproved++
        reply(tag + ' BAD unsupported command')
      }
    }
    function receive(chunk) {
      pending += chunk.toString('ascii')
      if (pending.length > 12_288) { socket.destroy(); return }
      let end
      while ((end = pending.indexOf('\r\n')) >= 0) {
        const line = pending.slice(0, end)
        pending = pending.slice(end + 2)
        serial = serial.then(() => command(line)).catch(() => socket.destroy())
      }
    }
    socket.on('data', receive)
  }

  const implicit = tls.createServer(tlsOptions, (socket) => serve(socket, true, true))
  implicit.on('tlsClientError', () => {})
  const upgrade = createServer((socket) => serve(socket, false, true))
  const servers = [implicit, upgrade]
  await Promise.all(servers.map((server) => new Promise((resolve, reject) =>
    server.once('error', reject).listen(0, '127.0.0.1', resolve))))
  return {
    port: implicit.address().port, startTls: upgrade.address().port, ca, observed,
    close: async () => {
      expected.fill(0)
      for (const socket of sockets) socket.destroy()
      await Promise.all(servers.map((server) => new Promise((resolve) => server.close(resolve))))
    },
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  const dir = path.resolve(process.argv[2])
  const server = await controlledInbox(dir, async () => JSON.parse(await readFile(path.join(dir, 'mailbox.json'), 'utf8')))
  await writeFile(path.join(dir, 'ports.json'), JSON.stringify({ implicit: server.port, startTls: server.startTls }))
}
