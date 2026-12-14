import { createServer } from 'node:net'
import { writeFile } from 'node:fs/promises'
import path from 'node:path'
import tls from 'node:tls'
import { fileURLToPath } from 'node:url'
import { controlledCertificate, smtpFixture } from './controlled-mail.mjs'

export async function controlledDelivery(dir, credentials = smtpFixture, sharedMaterial) {
  const material = sharedMaterial ?? await controlledCertificate(dir)
  const context = tls.createSecureContext({ key: material.key, cert: material.cert, minVersion: 'TLSv1.2' })
  const expected = Buffer.from('\0' + credentials.user + '\0' + credentials.password)
  const sockets = new Set()
  const attempts = new Map()
  const captures = []
  const observed = { plaintextAuth: 0, authAccepted: 0, authRejected: 0, starts: 0, forbidden: 0, rcpt: 0, dropsBeforeData: 0, dropsDuringData: 0 }

  function watch(socket) {
    sockets.add(socket)
    socket.on('error', () => {})
    socket.on('close', () => sockets.delete(socket))
    socket.setTimeout(15000, () => socket.destroy())
  }

  function session(socket, secure, greet) {
    watch(socket)
    let buffer = '', sender = '', recipient = '', body = null, bytes = 0, authenticated = false
    const reply = (text) => socket.write(text + '\r\n')
    const deny = () => { observed.forbidden++; socket.destroy() }
    if (greet) reply('220 pigeon-loopback fixture')
    function receive(chunk) {
      buffer += chunk.toString('ascii')
      if (buffer.length > 1_048_576) { deny(); return }
      let end
      while ((end = buffer.indexOf('\r\n')) !== -1) {
        const line = buffer.slice(0, end)
        buffer = buffer.slice(end + 2)
        if (body) {
          if (line !== '.') {
            if (recipient.startsWith('drop-during@')) {
              observed.dropsDuringData++
              socket.destroy()
              return
            }
            bytes += line.length + 2
            if (bytes > 45 * 1024 * 1024) { deny(); return }
            body.push(line.startsWith('..') ? line.slice(1) : line)
            continue
          }
          const count = (attempts.get(recipient) ?? 0) + 1
          attempts.set(recipient, count)
          const outcome = recipient.startsWith('uncertain@') ? 'no_final_reply'
            : recipient.startsWith('temporary@') && count === 1 ? 'temporary_rejection'
              : recipient.startsWith('delayed@') ? 'delayed_final' : 'accepted'
          captures.push({ sender, recipient, outcome, content: body.join('\r\n') + '\r\n' })
          body = null
          if (outcome === 'no_final_reply') { socket.destroy(); return }
          if (outcome === 'temporary_rejection') reply('451 4.3.0 local transient rejection')
          else if (outcome === 'delayed_final') setTimeout(() => { if (!socket.destroyed) reply('250 queued as LATE01') }, 12500).unref()
          else reply('250 2.0.0 queued as FIXTURE' + captures.length)
          continue
        }
        if (/^EHLO /i.test(line)) {
          reply(secure ? '250-pigeon-loopback\r\n250 AUTH PLAIN' : '250-pigeon-loopback\r\n250 STARTTLS')
        } else if (line === 'STARTTLS' && !secure) {
          observed.starts++
          socket.pause(); socket.off('data', receive)
          reply('220 start TLS')
          const encrypted = new tls.TLSSocket(socket, { isServer: true, secureContext: context })
          session(encrypted, true, false)
          encrypted.resume()
          return
        } else if (/^AUTH/i.test(line)) {
          if (!secure) { observed.plaintextAuth++; deny(); return }
          const decoded = Buffer.from(line.replace(/^AUTH PLAIN /i, ''), 'base64')
          authenticated = decoded.equals(expected)
          decoded.fill(0)
          if (authenticated) { observed.authAccepted++; reply('235 2.7.0 authenticated') }
          else { observed.authRejected++; reply('535 5.7.8 rejected') }
        } else if (authenticated && /^MAIL FROM:</i.test(line)) {
          const part = /^MAIL FROM:<([^>]+)>$/i.exec(line)?.[1]
          if (!part || !/@[^@]+\.test$/i.test(part)) { deny(); return }
          sender = part
          recipient = ''
          reply('250 sender accepted')
        } else if (authenticated && sender && /^RCPT TO:</i.test(line)) {
          const part = /^RCPT TO:<([^>]+)>$/i.exec(line)?.[1]
          if (recipient || !part || !/@[^@]+\.test$/i.test(part)) { deny(); return }
          observed.rcpt++
          if (part.startsWith('drop-before@')) { observed.dropsBeforeData++; socket.destroy(); return }
          if (part.startsWith('permanent@')) { reply('550 5.1.1 fixture rejection'); continue }
          recipient = part
          reply('250 recipient accepted')
        } else if (authenticated && recipient && line === 'DATA') {
          bytes = 0
          body = []
          reply('354 enter message')
        } else if (line === 'RSET') {
          recipient = ''; sender = ''; reply('250 reset')
        } else if (line === 'QUIT') {
          socket.end('221 closing\r\n'); return
        } else { deny(); return }
      }
    }
    socket.on('data', receive)
  }

  const secure = tls.createServer({ key: material.key, cert: material.cert, minVersion: 'TLSv1.2' }, (socket) => session(socket, true, true))
  secure.on('tlsClientError', () => {})
  const upgrade = createServer((socket) => session(socket, false, true))
  const silent = createServer(watch)
  const servers = [secure, upgrade, silent]
  await Promise.all(servers.map((server) => new Promise((resolve, reject) =>
    server.once('error', reject).listen(0, '127.0.0.1', resolve))))
  return {
    smtp: secure.address().port, startTls: upgrade.address().port, silent: silent.address().port,
    ca: material.ca, captures, observed,
    close: async () => {
      expected.fill(0)
      for (const socket of sockets) socket.destroy()
      await Promise.all(servers.map((server) => new Promise((resolve) => server.close(resolve))))
    },
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  const directory = path.resolve(process.argv[2])
  const { smtp, startTls, silent, ca } = await controlledDelivery(directory)
  await writeFile(path.join(directory, 'ports.json'), JSON.stringify({ smtp, startTls, silent, ca }))
}
