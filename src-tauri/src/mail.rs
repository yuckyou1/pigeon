//! Bounded TLS sessions for mailbox probes and the staged delivery transport.
use crate::{
    accounts::{Endpoint, Protocol, Security},
    contacts::{DataError, DataResult},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use native_tls::{Certificate, TlsConnector};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;

const MAX_LINE: u64 = 4096;
const MAX_REPLIES: usize = 48;
static ACTIVE: AtomicUsize = AtomicUsize::new(0);

struct Permit;
impl Permit {
    fn take() -> DataResult<Self> {
        if ACTIVE.fetch_add(1, Ordering::AcqRel) >= 4 {
            ACTIVE.fetch_sub(1, Ordering::Release);
            return Err(DataError::Busy);
        }
        Ok(Self)
    }
}
impl Drop for Permit {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::Release);
    }
}

struct TimedSocket {
    socket: TcpStream,
    deadline: Instant,
}
impl TimedSocket {
    fn remaining(&self) -> io::Result<Duration> {
        self.deadline
            .checked_duration_since(Instant::now())
            .filter(|time| !time.is_zero())
            .ok_or_else(|| io::Error::from(io::ErrorKind::TimedOut))
    }
}
impl Read for TimedSocket {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.socket.set_read_timeout(Some(self.remaining()?))?;
        self.socket.read(bytes)
    }
}
impl Write for TimedSocket {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.socket.set_write_timeout(Some(self.remaining()?))?;
        self.socket.write(bytes)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.socket.flush()
    }
}

fn connect(
    endpoint: &Endpoint,
    deadline: Instant,
    permit: Permit,
) -> DataResult<(TimedSocket, Permit)> {
    let (addresses, permit) = resolve(endpoint, deadline, permit)?;
    for address in addresses {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(DataError::Timeout);
        }
        if let Ok(socket) = TcpStream::connect_timeout(&address, left.min(Duration::from_secs(4))) {
            return Ok((TimedSocket { socket, deadline }, permit));
        }
    }
    if Instant::now() >= deadline {
        Err(DataError::Timeout)
    } else {
        Err(DataError::Connect)
    }
}

fn connect_configured(
    endpoint: &Endpoint,
    controlled: bool,
    deadline: Instant,
) -> DataResult<(TimedSocket, Permit)> {
    let permit = Permit::take()?;
    if !controlled {
        return connect(endpoint, deadline, permit);
    }
    let ip = match endpoint.host.as_str() {
        "localhost" | "127.0.0.1" => IpAddr::V4(Ipv4Addr::LOCALHOST),
        "::1" => IpAddr::V6(Ipv6Addr::LOCALHOST),
        _ => return Err(DataError::InvalidInput),
    };
    let timeout = deadline.saturating_duration_since(Instant::now());
    if timeout.is_zero() {
        return Err(DataError::Timeout);
    }
    let socket = TcpStream::connect_timeout(&SocketAddr::new(ip, endpoint.port), timeout).map_err(
        |err| match wire_error(err) {
            DataError::Timeout => DataError::Timeout,
            _ => DataError::Connect,
        },
    )?;
    Ok((TimedSocket { socket, deadline }, permit))
}

fn resolve(
    endpoint: &Endpoint,
    deadline: Instant,
    permit: Permit,
) -> DataResult<(Vec<SocketAddr>, Permit)> {
    let host = endpoint.host.clone();
    let port = endpoint.port;
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .spawn(move || {
            let addresses = (host.as_str(), port)
                .to_socket_addrs()
                .map(|addresses| addresses.take(12).collect::<Vec<_>>());
            let _ = tx.send((addresses, permit));
        })
        .map_err(|_| DataError::Unavailable)?;
    let (addresses, permit) = rx
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .map_err(|_| DataError::Timeout)?;
    let addresses = addresses.map_err(|_| DataError::Dns)?;
    if addresses.is_empty() {
        return Err(DataError::Dns);
    }
    Ok((addresses, permit))
}

fn wire_error(error: io::Error) -> DataError {
    match error.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => DataError::Timeout,
        _ => DataError::Protocol,
    }
}

fn line(reader: &mut impl BufRead) -> DataResult<String> {
    let mut bytes = Vec::new();
    reader
        .take(MAX_LINE)
        .read_until(b'\n', &mut bytes)
        .map_err(wire_error)?;
    if !bytes.ends_with(b"\r\n") {
        return Err(DataError::Protocol);
    }
    bytes.truncate(bytes.len() - 2);
    // Mail greeting text may contain localized text. Only ASCII command keywords are interpreted.
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn write<S: Read + Write>(reader: &mut BufReader<S>, command: &str) -> DataResult<()> {
    let transport = reader.get_mut();
    transport
        .write_all(command.as_bytes())
        .and_then(|_| transport.write_all(b"\r\n"))
        .and_then(|_| transport.flush())
        .map_err(wire_error)
}

fn smtp_reply(reader: &mut impl BufRead) -> DataResult<(u16, Vec<String>)> {
    let mut parts = Vec::new();
    let mut expected = None;
    for _ in 0..MAX_REPLIES {
        let text = line(reader)?;
        let code = text
            .get(..3)
            .and_then(|code| code.parse::<u16>().ok())
            .ok_or(DataError::Protocol)?;
        if expected.is_some_and(|previous| previous != code) {
            return Err(DataError::Protocol);
        }
        expected = Some(code);
        match text.as_bytes().get(3) {
            Some(b'-') => parts.push(text.get(4..).unwrap_or_default().to_owned()),
            Some(b' ') | None => {
                parts.push(text.get(4..).unwrap_or_default().to_owned());
                return Ok((code, parts));
            }
            _ => return Err(DataError::Protocol),
        }
    }
    Err(DataError::Protocol)
}

fn ehlo<S: Read + Write>(reader: &mut BufReader<S>) -> DataResult<Vec<String>> {
    write(reader, "EHLO pigeon.local")?;
    let (status, parts) = smtp_reply(reader)?;
    if status != 250 {
        return Err(DataError::Protocol);
    }
    Ok(parts
        .into_iter()
        .map(|part| part.to_ascii_uppercase())
        .collect())
}
fn smtp_greeting(reader: &mut impl BufRead) -> DataResult<()> {
    if smtp_reply(reader)?.0 == 220 {
        Ok(())
    } else {
        Err(DataError::Protocol)
    }
}

fn auth_plain(username: &str, password: &str) -> Zeroizing<String> {
    let mut payload = Zeroizing::new(Vec::with_capacity(username.len() + password.len() + 2));
    payload.push(0);
    payload.extend_from_slice(username.as_bytes());
    payload.push(0);
    payload.extend_from_slice(password.as_bytes());
    Zeroizing::new(STANDARD.encode(payload.as_slice()))
}

fn smtp_secure<S: Read + Write>(
    reader: &mut BufReader<S>,
    username: &str,
    password: &str,
) -> DataResult<Vec<String>> {
    let offered = ehlo(reader)?;
    if smtp_authenticate(reader, &offered, username, password)? != 235 {
        return Err(DataError::Authentication);
    }
    let _ = write(reader, "QUIT");
    Ok(known_capabilities(
        offered
            .iter()
            .filter_map(|line| line.split([' ', '=']).next()),
        &[
            "STARTTLS",
            "AUTH",
            "PIPELINING",
            "SIZE",
            "8BITMIME",
            "SMTPUTF8",
        ],
    ))
}

fn smtp_authenticate<S: Read + Write>(
    reader: &mut BufReader<S>,
    offered: &[String],
    username: &str,
    password: &str,
) -> DataResult<u16> {
    if username.chars().any(char::is_control) || password.chars().any(char::is_control) {
        return Err(DataError::InvalidField);
    }
    let mechanisms = offered
        .iter()
        .filter_map(|line| {
            line.strip_prefix("AUTH ")
                .or_else(|| line.strip_prefix("AUTH="))
        })
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>();
    let status = if mechanisms.contains(&"PLAIN") {
        let auth = auth_plain(username, password);
        let command = Zeroizing::new(format!("AUTH PLAIN {}", auth.as_str()));
        write(reader, &command)?;
        let status = smtp_reply(reader)?.0;
        if status == 334 {
            write(reader, &auth)?;
            smtp_reply(reader)?.0
        } else {
            status
        }
    } else if mechanisms.contains(&"LOGIN") {
        write(reader, "AUTH LOGIN")?;
        let reply = smtp_reply(reader)?.0;
        if reply != 334 {
            return Ok(reply);
        }
        write(reader, &Zeroizing::new(STANDARD.encode(username)))?;
        let reply = smtp_reply(reader)?.0;
        if reply != 334 {
            return Ok(reply);
        }
        write(reader, &Zeroizing::new(STANDARD.encode(password)))?;
        smtp_reply(reader)?.0
    } else {
        return Err(DataError::Authentication);
    };
    Ok(status)
}

pub(crate) enum SmtpConnectError {
    Wire(DataError),
    Reply(u16),
}

impl From<DataError> for SmtpConnectError {
    fn from(error: DataError) -> Self {
        Self::Wire(error)
    }
}

pub(crate) struct SecureSmtp {
    reader: BufReader<native_tls::TlsStream<TimedSocket>>,
    offered: Vec<String>,
    _permit: Permit,
}

impl SecureSmtp {
    pub(crate) fn connect(
        endpoint: &Endpoint,
        root: Option<&[u8]>,
        timeout: Duration,
    ) -> Result<Self, SmtpConnectError> {
        let deadline = Instant::now() + timeout;
        let (socket, permit) = connect_configured(endpoint, root.is_some(), deadline)?;
        let socket = if endpoint.security == Security::StartTls {
            let mut plaintext = BufReader::new(socket);
            let (code, _) = smtp_reply(&mut plaintext)?;
            if code != 220 {
                return Err(SmtpConnectError::Reply(code));
            }
            if !ehlo(&mut plaintext)?.iter().any(|line| line == "STARTTLS") {
                return Err(DataError::UpgradeRequired.into());
            }
            write(&mut plaintext, "STARTTLS")?;
            let (code, _) = smtp_reply(&mut plaintext)?;
            if code != 220 {
                return Err(DataError::UpgradeRequired.into());
            }
            if !plaintext.buffer().is_empty() {
                return Err(DataError::Protocol.into());
            }
            plaintext.into_inner()
        } else {
            socket
        };
        let stream = encrypted(endpoint, socket, root, deadline)?;
        let mut reader = BufReader::new(stream);
        if endpoint.security == Security::Tls {
            let (code, _) = smtp_reply(&mut reader)?;
            if code != 220 {
                return Err(SmtpConnectError::Reply(code));
            }
        }
        let offered = ehlo(&mut reader)?;
        Ok(Self {
            reader,
            offered,
            _permit: permit,
        })
    }

    pub(crate) fn deadline(&mut self, limit: Duration) {
        self.reader.get_mut().get_mut().deadline = Instant::now() + limit;
    }

    pub(crate) fn authenticate(&mut self, username: &str, password: &str) -> DataResult<u16> {
        smtp_authenticate(&mut self.reader, &self.offered, username, password)
    }

    pub(crate) fn size_cap(&self) -> Option<u64> {
        self.offered
            .iter()
            .find_map(|line| line.strip_prefix("SIZE ")?.trim().parse().ok())
    }

    pub(crate) fn command(&mut self, command: impl std::fmt::Display) -> DataResult<u16> {
        let command = command.to_string();
        let command = command
            .strip_suffix("\r\n")
            .ok_or(DataError::InvalidInput)?;
        if command.bytes().any(|b| b.is_ascii_control()) {
            return Err(DataError::InvalidInput);
        }
        if !self.reader.buffer().is_empty() {
            return Err(DataError::Protocol);
        }
        write(&mut self.reader, command)?;
        let code = smtp_reply(&mut self.reader)?.0;
        if !self.reader.buffer().is_empty() {
            return Err(DataError::Protocol);
        }
        Ok(code)
    }

    pub(crate) fn submit(&mut self, bytes: &[u8]) -> DataResult<(u16, Vec<String>)> {
        let stream = self.reader.get_mut();
        let mut chunk = Vec::with_capacity(33 * 1024);
        for line in bytes.split_inclusive(|b| *b == b'\n') {
            if chunk.len() + line.len() + 1 > 32 * 1024 {
                stream.write_all(&chunk).map_err(wire_error)?;
                chunk.clear();
            }
            if line.starts_with(b".") {
                chunk.push(b'.');
            }
            chunk.extend_from_slice(line);
        }
        if !bytes.ends_with(b"\r\n") {
            chunk.extend_from_slice(b"\r\n");
        }
        chunk.extend_from_slice(b".\r\n");
        stream
            .write_all(&chunk)
            .and_then(|_| stream.flush())
            .map_err(wire_error)?;
        self.deadline(Duration::from_secs(12));
        smtp_reply(&mut self.reader)
    }
}

fn encrypted(
    endpoint: &Endpoint,
    socket: TimedSocket,
    local_test_root: Option<&[u8]>,
    deadline: Instant,
) -> DataResult<native_tls::TlsStream<TimedSocket>> {
    let mut tls = TlsConnector::builder();
    tls.min_protocol_version(Some(native_tls::Protocol::Tlsv12));
    if let Some(pem) = local_test_root {
        if !matches!(endpoint.host.as_str(), "localhost" | "127.0.0.1" | "::1") {
            return Err(DataError::InvalidInput);
        }
        tls.add_root_certificate(Certificate::from_pem(pem).map_err(|_| DataError::Tls)?);
    }
    tls.build()
        .map_err(|_| DataError::Tls)?
        .connect(&endpoint.host, socket)
        .map_err(|_| {
            if Instant::now() >= deadline {
                DataError::Timeout
            } else {
                DataError::Tls
            }
        })
}

fn imap_greeting(reader: &mut impl BufRead) -> DataResult<()> {
    let banner = line(reader)?.to_ascii_uppercase();
    // PREAUTH cannot demonstrate that the configured credential works.
    if banner == "* OK" || banner.starts_with("* OK ") {
        Ok(())
    } else {
        Err(DataError::Protocol)
    }
}
fn imap_end(reader: &mut impl BufRead, tag: &str) -> DataResult<(bool, Vec<String>)> {
    let mut parts = Vec::new();
    for _ in 0..MAX_REPLIES {
        let response = line(reader)?;
        if let Some(result) = response
            .strip_prefix(tag)
            .and_then(|tail| tail.strip_prefix(' '))
        {
            return Ok((
                result
                    .split_whitespace()
                    .next()
                    .is_some_and(|key| key.eq_ignore_ascii_case("OK")),
                parts,
            ));
        }
        if response.starts_with("* ") {
            parts.push(response);
        } else {
            return Err(DataError::Protocol);
        }
    }
    Err(DataError::Protocol)
}
fn capabilities<S: Read + Write>(reader: &mut BufReader<S>, tag: &str) -> DataResult<Vec<String>> {
    write(reader, &format!("{tag} CAPABILITY"))?;
    let (ok, parts) = imap_end(reader, tag)?;
    if !ok {
        return Err(DataError::Protocol);
    }
    Ok(parts
        .into_iter()
        .flat_map(|part| {
            part.to_ascii_uppercase()
                .strip_prefix("* CAPABILITY ")
                .unwrap_or_default()
                .split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .collect())
}
pub(crate) fn quote(value: &str) -> Zeroizing<String> {
    let mut quoted = Zeroizing::new(String::with_capacity(value.len() + 2));
    quoted.push('"');
    for character in value.chars() {
        if matches!(character, '"' | '\\') {
            quoted.push('\\');
        }
        quoted.push(character);
    }
    quoted.push('"');
    quoted
}
fn imap_authenticate<S: Read + Write>(
    reader: &mut BufReader<S>,
    username: &str,
    password: &str,
) -> DataResult<Vec<String>> {
    let offered = capabilities(reader, "p2")?;
    if offered.iter().any(|part| part == "AUTH=PLAIN") {
        write(reader, "p3 AUTHENTICATE PLAIN")?;
        if !line(reader)?.starts_with('+') {
            return Err(DataError::Authentication);
        }
        write(reader, &auth_plain(username, password))?;
    } else {
        if offered.iter().any(|part| part == "LOGINDISABLED") {
            return Err(DataError::Authentication);
        }
        let command = Zeroizing::new(format!(
            "p3 LOGIN {} {}",
            quote(username).as_str(),
            quote(password).as_str()
        ));
        write(reader, &command)?;
    }
    if !imap_end(reader, "p3")?.0 {
        return Err(DataError::Authentication);
    }
    Ok(offered)
}

fn imap_secure<S: Read + Write>(
    reader: &mut BufReader<S>,
    username: &str,
    password: &str,
) -> DataResult<Vec<String>> {
    let offered = imap_authenticate(reader, username, password)?;
    write(reader, "p4 EXAMINE INBOX")?;
    if !imap_end(reader, "p4")?.0 {
        return Err(DataError::Mailbox);
    }
    let _ = write(reader, "p5 LOGOUT");
    Ok(known_capabilities(
        offered.iter().map(String::as_str),
        &[
            "IMAP4REV1",
            "IMAP4REV2",
            "IDLE",
            "UIDPLUS",
            "LITERAL+",
            "STARTTLS",
        ],
    ))
}

pub(crate) struct SecureImap {
    reader: BufReader<native_tls::TlsStream<TimedSocket>>,
    serial: u32,
    offered: Vec<String>,
    _permit: Permit,
}

impl SecureImap {
    pub(crate) fn connect(
        endpoint: &Endpoint,
        password: &str,
        root: Option<&[u8]>,
        timeout: Duration,
    ) -> DataResult<Self> {
        if endpoint.username.chars().any(char::is_control) || password.chars().any(char::is_control)
        {
            return Err(DataError::InvalidField);
        }
        let deadline = Instant::now() + timeout;
        let (socket, permit) = connect_configured(endpoint, root.is_some(), deadline)?;
        let socket = if endpoint.security == Security::StartTls {
            let mut plain = BufReader::new(socket);
            imap_greeting(&mut plain)?;
            if !capabilities(&mut plain, "p0")?
                .iter()
                .any(|cap| cap == "STARTTLS")
            {
                return Err(DataError::UpgradeRequired);
            }
            write(&mut plain, "p1 STARTTLS")?;
            if !imap_end(&mut plain, "p1")?.0 || !plain.buffer().is_empty() {
                return Err(DataError::UpgradeRequired);
            }
            plain.into_inner()
        } else {
            socket
        };
        let mut reader = BufReader::new(encrypted(endpoint, socket, root, deadline)?);
        if endpoint.security == Security::Tls {
            imap_greeting(&mut reader)?;
        }
        let offered = imap_authenticate(&mut reader, &endpoint.username, password)?;
        Ok(Self {
            reader,
            serial: 0,
            offered,
            _permit: permit,
        })
    }

    pub(crate) fn offers(&self, extension: &str) -> bool {
        self.offered.iter().any(|offered| offered == extension)
    }

    pub(crate) fn command(
        &mut self,
        command: &str,
        mut visit: impl FnMut(imap_proto::Response<'_>) -> DataResult<()>,
    ) -> DataResult<()> {
        use imap_proto::{Response, Status};
        self.serial = self.serial.checked_add(1).ok_or(DataError::Protocol)?;
        let tag = format!("s{}", self.serial);
        write(&mut self.reader, &format!("{tag} {command}"))?;
        for _ in 0..128 {
            let frame = imap_frame(&mut self.reader)?;
            let (remaining, response) = Response::parse(&frame).map_err(|_| DataError::Protocol)?;
            if !remaining.is_empty() {
                return Err(DataError::Protocol);
            }
            match &response {
                Response::Done {
                    tag: received,
                    status,
                    ..
                } => {
                    if received.as_bytes() != tag.as_bytes() || *status != Status::Ok {
                        return Err(DataError::Mailbox);
                    }
                    return visit(response);
                }
                Response::Data {
                    status: Status::Bye,
                    ..
                }
                | Response::Continue(_) => {
                    return Err(DataError::Protocol);
                }
                _ => visit(response)?,
            }
        }
        Err(DataError::Protocol)
    }
}

// Bound each response before handing it to the protocol parser. Count delimiters
// in wire syntax only, leaving quoted values and literal message bytes opaque.
fn imap_frame(reader: &mut impl BufRead) -> DataResult<Vec<u8>> {
    const MAX_FRAME: usize = 192 * 1024;
    const MAX_WIRE_LINE: usize = 40 * 1024;
    let mut frame = Vec::new();
    let mut depth = 0i32;
    for _ in 0..12 {
        let start = frame.len();
        reader
            .take(MAX_WIRE_LINE as u64 + 1)
            .read_until(b'\n', &mut frame)
            .map_err(wire_error)?;
        let line = &frame[start..];
        if line.len() > MAX_WIRE_LINE || !line.ends_with(b"\r\n") || frame.len() > MAX_FRAME {
            return Err(DataError::Protocol);
        }
        let mut quoted = false;
        let mut escaped = false;
        for byte in line {
            if escaped {
                escaped = false;
            } else if quoted && *byte == b'\\' {
                escaped = true;
            } else if *byte == b'"' {
                quoted = !quoted;
            } else if !quoted {
                depth += i32::from(*byte == b'(') - i32::from(*byte == b')');
                if depth > 24 {
                    return Err(DataError::FileLimit);
                }
            }
        }
        let literal = if depth > 0 && line.ends_with(b"}\r\n") {
            line.iter()
                .rposition(|&b| b == b'{')
                .and_then(|at| std::str::from_utf8(&line[at + 1..line.len() - 3]).ok())
                .and_then(|digits| digits.parse::<usize>().ok())
        } else {
            None
        };
        let Some(literal) = literal else {
            return Ok(frame);
        };
        if literal > 96 * 1024 || frame.len() + literal > MAX_FRAME {
            return Err(DataError::FileLimit);
        }
        let start = frame.len();
        frame.resize(start + literal, 0);
        reader.read_exact(&mut frame[start..]).map_err(wire_error)?;
    }
    Err(DataError::FileLimit)
}

fn known_capabilities<'a>(actual: impl Iterator<Item = &'a str>, allowed: &[&str]) -> Vec<String> {
    let actual = actual.collect::<Vec<_>>();
    allowed
        .iter()
        .filter(|capability| actual.contains(capability))
        .map(|value| (*value).to_owned())
        .collect()
}

pub fn verify(
    endpoint: &Endpoint,
    protocol: Protocol,
    password: &str,
    timeout: Duration,
    local_test_root: Option<&[u8]>,
) -> DataResult<Vec<String>> {
    // These values are reused only with their owning account's configured host.
    if endpoint.username.chars().any(char::is_control) || password.chars().any(char::is_control) {
        return Err(DataError::InvalidField);
    }
    let permit = Permit::take()?;
    let deadline = Instant::now() + timeout;
    let (socket, _permit) = connect(endpoint, deadline, permit)?;
    let socket = if endpoint.security == Security::StartTls {
        let mut plaintext = BufReader::new(socket);
        match protocol {
            Protocol::Smtp => {
                smtp_greeting(&mut plaintext)?;
                if !ehlo(&mut plaintext)?.iter().any(|cap| cap == "STARTTLS") {
                    return Err(DataError::UpgradeRequired);
                }
                write(&mut plaintext, "STARTTLS")?;
                if smtp_reply(&mut plaintext)?.0 != 220 {
                    return Err(DataError::UpgradeRequired);
                }
            }
            Protocol::Imap => {
                imap_greeting(&mut plaintext)?;
                if !capabilities(&mut plaintext, "p0")?
                    .iter()
                    .any(|cap| cap == "STARTTLS")
                {
                    return Err(DataError::UpgradeRequired);
                }
                write(&mut plaintext, "p1 STARTTLS")?;
                if !imap_end(&mut plaintext, "p1")?.0 {
                    return Err(DataError::UpgradeRequired);
                }
            }
        }
        if !plaintext.buffer().is_empty() {
            return Err(DataError::Protocol);
        }
        plaintext.into_inner()
    } else {
        socket
    };
    let stream = encrypted(endpoint, socket, local_test_root, deadline)?;
    let mut encrypted = BufReader::new(stream);
    match protocol {
        Protocol::Smtp => {
            if endpoint.security == Security::Tls {
                smtp_greeting(&mut encrypted)?;
            }
            smtp_secure(&mut encrypted, &endpoint.username, password)
        }
        Protocol::Imap => {
            if endpoint.security == Security::Tls {
                imap_greeting(&mut encrypted)?;
            }
            imap_secure(&mut encrypted, &endpoint.username, password)
        }
    }
}
