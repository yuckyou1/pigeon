import { execFile } from 'node:child_process'
import { constants } from 'node:fs'
import { access, mkdir, readFile, writeFile } from 'node:fs/promises'
import { createServer } from 'node:net'
import path from 'node:path'
import tls from 'node:tls'
import { fileURLToPath } from 'node:url'
import { promisify } from 'node:util'

export const smtpFixture = { user: 'outbound@example.test', password: 'synthetic-controlled-smtp-value' }
export const imapFixture = { user: 'inbound@example.test', password: 'synthetic-controlled-imap-value' }
const exec = promisify(execFile)

export async function controlledCertificate(dir) {
  await mkdir(dir, { recursive: true })
  const gitOpenssl = path.join(process.env.ProgramFiles ?? 'C:\\Program Files', 'Git', 'usr', 'bin', 'openssl.exe')
  const openssl = process.env.PIGEON_TEST_OPENSSL ?? (await access(gitOpenssl, constants.F_OK).then(() => gitOpenssl, () => 'openssl'))
  const run = (args) => exec(openssl, args, { cwd: dir, windowsHide: true })
  await run(['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '2', '-sha256', '-subj', '/CN=Pigeon Local QA Root',
    '-addext', 'basicConstraints=critical,CA:TRUE', '-addext', 'keyUsage=critical,keyCertSign,cRLSign', '-keyout', 'ca.key', '-out', 'ca.pem'])
  await run(['req', '-newkey', 'rsa:2048', '-nodes', '-subj', '/CN=localhost', '-keyout', 'loopback.key', '-out', 'loopback.csr'])
  await writeFile(path.join(dir, 'leaf.ext'), 'basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\nsubjectAltName=DNS:localhost\n')
  await run(['x509', '-req', '-in', 'loopback.csr', '-CA', 'ca.pem', '-CAkey', 'ca.key', '-set_serial', '1', '-days', '2', '-sha256', '-extfile', 'leaf.ext', '-out', 'loopback.pem'])
  return {
    key: await readFile(path.join(dir, 'loopback.key')), cert: await readFile(path.join(dir, 'loopback.pem')),
    ca: path.join(dir, 'ca.pem'),
  }
}

export async function controlledMail(dir) {
  const material = await controlledCertificate(dir)
  const secureContext = tls.createSecureContext({ ...material, ca: undefined, minVersion: 'TLSv1.2' })
  const sockets = new Set(), servers = []
  const observed = { smtpAuth: 0, imapAuth: 0, examine: 0, upgrade: 0, forbidden: 0 }
  function watch(socket) {
    sockets.add(socket)
    socket.on('close', () => sockets.delete(socket))
    socket.on('error', () => {})
    socket.setTimeout(14000, () => socket.destroy())
  }
  function protocol(socket, mode, secure, greeting, advertisesTls = true) {
    watch(socket)
    let buffer = '', auth = false
    if (greeting) socket.write(mode === 'smtp' ? '220 local fixture\r\n' : '* OK local fixture\r\n')
    const receive = (chunk) => {
      buffer += chunk.toString('utf8')
      if (buffer.length > 8192) { socket.destroy(); return }
      let end
      while ((end = buffer.indexOf('\r\n')) !== -1) {
        const command = buffer.slice(0, end); buffer = buffer.slice(end + 2)
        const uppercase = command.toUpperCase()
        if (mode === 'smtp' && uppercase.startsWith('EHLO ')) {
          socket.write(secure ? '250-local fixture\r\n250-AUTH PLAIN\r\n250 SIZE 2048\r\n'
            : advertisesTls ? '250-local fixture\r\n250 STARTTLS\r\n' : '250 local fixture\r\n')
        } else if (mode === 'imap' && /^[A-Z0-9]+ CAPABILITY$/.test(uppercase)) {
          socket.write('* CAPABILITY IMAP4rev1 IDLE' + (secure ? '' : ' STARTTLS') + '\r\n' + command.split(' ')[0] + ' OK capabilities\r\n')
        } else if (!secure && advertisesTls && (uppercase === 'STARTTLS' || uppercase === 'P1 STARTTLS')) {
          observed.upgrade++
          socket.pause(); socket.off('data', receive)
          socket.write(mode === 'smtp' ? '220 ready\r\n' : 'p1 OK ready\r\n', () => {
            const encrypted = new tls.TLSSocket(socket, { isServer: true, secureContext })
            protocol(encrypted, mode, true, false)
            encrypted.resume()
          })
          return
        } else if (mode === 'smtp' && secure && uppercase.startsWith('AUTH PLAIN ')) {
          observed.smtpAuth++
          const data = Buffer.from(command.slice(11), 'base64')
          auth = data.equals(Buffer.from('\0' + smtpFixture.user + '\0' + smtpFixture.password))
          data.fill(0)
          socket.write(auth ? '235 authenticated\r\n' : '535 authentication rejected\r\n')
        } else if (mode === 'imap' && secure && uppercase.startsWith('P3 LOGIN ')) {
          observed.imapAuth++
          auth = command === 'p3 LOGIN "' + imapFixture.user + '" "' + imapFixture.password + '"'
          socket.write(auth ? 'p3 OK authenticated\r\n' : 'p3 NO authentication rejected\r\n')
        } else if (mode === 'imap' && secure && auth && uppercase === 'P4 EXAMINE INBOX') {
          observed.examine++
          socket.write('* 0 EXISTS\r\np4 OK [READ-ONLY] selected\r\n')
        } else if (uppercase === 'QUIT' || uppercase === 'P5 LOGOUT') {
          socket.end()
        } else {
          observed.forbidden++
          socket.destroy()
          return
        }
      }
    }
    socket.on('data', receive)
  }
  async function listen(server) {
    servers.push(server)
    await new Promise((resolve, reject) => server.once('error', reject).listen(0, '127.0.0.1', resolve))
    return server.address().port
  }
  const smtpServer = tls.createServer({ key: material.key, cert: material.cert, minVersion: 'TLSv1.2' },
    (socket) => protocol(socket, 'smtp', true, true))
  smtpServer.on('tlsClientError', () => {})
  const smtp = await listen(smtpServer)
  const imap = await listen(createServer((socket) => protocol(socket, 'imap', false, true)))
  const smtpStart = await listen(createServer((socket) => protocol(socket, 'smtp', false, true)))
  const noUpgrade = await listen(createServer((socket) => protocol(socket, 'smtp', false, true, false)))
  const silent = await listen(createServer(watch))
  return { smtp, imap, smtpStart, noUpgrade, silent, ca: material.ca, observed,
    close: async () => {
      for (const socket of sockets) socket.destroy()
      await Promise.all(servers.map((server) => new Promise((resolve) => server.close(resolve))))
    } }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === path.resolve(process.argv[1])) {
  const dir = path.resolve(process.argv[2] ?? 'test-results/phase-2-native/mail-fixture')
  const fixture = await controlledMail(dir)
  const { smtp, imap, smtpStart, noUpgrade, silent, ca } = fixture
  await writeFile(path.join(dir, 'ports.json'), JSON.stringify({ smtp, imap, smtpStart, noUpgrade, silent, ca }))
}
