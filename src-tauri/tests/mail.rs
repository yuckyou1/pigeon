use pigeon_core::{
    accounts::{Endpoint, Protocol, Security},
    contacts::DataError,
    mail,
};
use std::{
    path::PathBuf,
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

struct Fixture(Child);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn controlled_mail_uses_tls_auth_read_only_access_and_timeouts() {
    let temp = tempfile::tempdir().unwrap();
    let script = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../scripts/controlled-mail.mjs");
    let mut process = Fixture(
        Command::new("node")
            .arg(script)
            .arg(temp.path())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    let marker = temp.path().join("ports.json");
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if marker.exists() {
            break;
        }
        assert!(
            Instant::now() < deadline && process.0.try_wait().unwrap().is_none(),
            "the controlled mail fixture did not start"
        );
        thread::sleep(Duration::from_millis(30));
    }
    let ports: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&marker).unwrap()).unwrap();
    let ca = std::fs::read(temp.path().join("ca.pem")).unwrap();
    let endpoint = |name: &str, security, protocol| Endpoint {
        host: "localhost".into(),
        port: ports[name].as_u64().unwrap() as u16,
        security,
        username: if protocol == Protocol::Smtp {
            "outbound@example.test"
        } else {
            "inbound@example.test"
        }
        .into(),
    };
    let smtp = endpoint("smtp", Security::Tls, Protocol::Smtp);
    let imap = endpoint("imap", Security::StartTls, Protocol::Imap);
    let timeout = Duration::from_secs(4);
    let outgoing = "synthetic-controlled-smtp-value";
    let incoming = "synthetic-controlled-imap-value";
    assert!(
        mail::verify(&smtp, Protocol::Smtp, outgoing, timeout, Some(&ca))
            .unwrap()
            .contains(&"AUTH".into())
    );
    assert!(
        mail::verify(&imap, Protocol::Imap, incoming, timeout, Some(&ca))
            .unwrap()
            .contains(&"IDLE".into())
    );
    assert!(
        mail::verify(
            &endpoint("smtpStart", Security::StartTls, Protocol::Smtp),
            Protocol::Smtp,
            outgoing,
            timeout,
            Some(&ca)
        )
        .is_ok()
    );
    assert_eq!(
        mail::verify(
            &smtp,
            Protocol::Smtp,
            "different-synthetic-value",
            timeout,
            Some(&ca)
        ),
        Err(DataError::Authentication)
    );
    assert_eq!(
        mail::verify(&smtp, Protocol::Smtp, outgoing, timeout, None),
        Err(DataError::Tls)
    );
    let wrong_host = Endpoint {
        host: "127.0.0.1".into(),
        ..smtp
    };
    assert_eq!(
        mail::verify(&wrong_host, Protocol::Smtp, outgoing, timeout, Some(&ca)),
        Err(DataError::Tls)
    );
    assert_eq!(
        mail::verify(
            &endpoint("noUpgrade", Security::StartTls, Protocol::Smtp),
            Protocol::Smtp,
            outgoing,
            timeout,
            Some(&ca)
        ),
        Err(DataError::UpgradeRequired)
    );
    assert_eq!(
        mail::verify(
            &endpoint("silent", Security::StartTls, Protocol::Smtp),
            Protocol::Smtp,
            outgoing,
            Duration::from_millis(250),
            Some(&ca)
        ),
        Err(DataError::Timeout)
    );
}
