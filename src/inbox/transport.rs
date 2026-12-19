use anyhow::{Context, Result, ensure};
use lettre::transport::smtp::{
    client::{SmtpConnection, TlsParameters},
    extension::ClientId,
};
use std::{sync::mpsc, time::Duration};

const TIMEOUT: Duration = Duration::from_secs(30);

// DNS can block, and lettre sets socket timeouts only *after* implicit TLS.
// Bound the caller's entire setup wait. A late worker can outlive this wait,
// so it must never receive credentials, messages or authenticated commands.
fn setup<T: Send + 'static>(
    timeout: Duration,
    connect: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new().spawn(move || {
        let _ = tx.send(connect());
    })?;
    rx.recv_timeout(timeout)
        .context("mail connection setup timed out or stopped")?
}

pub(super) fn imap(host: &str) -> Result<imap::Client<imap::Connection>> {
    let host = host.to_owned();
    setup(TIMEOUT, move || imap_client(&host, 993, TIMEOUT))
}

fn imap_client(host: &str, port: u16, timeout: Duration) -> Result<imap::Client<imap::Connection>> {
    use std::net::{TcpStream, ToSocketAddrs};
    let mut last = None;
    for addr in (host, port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(tcp) => {
                tcp.set_read_timeout(Some(timeout))?;
                tcp.set_write_timeout(Some(timeout))?;
                let tls = native_tls::TlsConnector::new()?.connect(host, tcp)?;
                let mut client = imap::Client::new(Box::new(tls) as imap::Connection);
                client.read_greeting()?;
                return Ok(client);
            }
            Err(err) => last = Some(err),
        }
    }
    Err(last.context("no IMAP addresses")?.into())
}

pub(crate) fn submit(
    host: &str,
    email: &str,
    password: &str,
    token: Option<String>,
    envelope: &lettre::address::Envelope,
    wire: &[u8],
) -> Result<()> {
    use lettre::transport::smtp::authentication::{Credentials, DEFAULT_MECHANISMS, Mechanism};
    let (mut conn, mechanisms, secret) = match token {
        Some(token) => (
            smtp(host, 587, true, TIMEOUT)?,
            &[Mechanism::Xoauth2][..],
            token,
        ),
        None => (
            smtp(host, 465, false, TIMEOUT)?,
            DEFAULT_MECHANISMS,
            password.to_owned(),
        ),
    };
    conn.auth(mechanisms, &Credentials::new(email.to_owned(), secret))?;
    conn.send(envelope, wire)?;
    Ok(())
}

fn smtp(host: &str, port: u16, starttls: bool, timeout: Duration) -> Result<SmtpConnection> {
    let host = host.to_owned();
    setup(timeout, move || {
        let tls = TlsParameters::new(host.clone())?;
        let hello = ClientId::default();
        let mut conn = SmtpConnection::connect(
            (host.as_str(), port),
            Some(timeout),
            &hello,
            (!starttls).then_some(&tls),
            None,
        )?;
        if starttls {
            conn.starttls(&tls, &hello)?;
        }
        ensure!(conn.is_encrypted(), "SMTP requires TLS");
        Ok(conn)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        sync::mpsc,
        thread,
        time::Duration,
    };

    #[test]
    fn stalled_imap_tls() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let client = std::thread::spawn(move || {
            imap_client("127.0.0.1", port, Duration::from_millis(200)).is_err()
        });
        let (mut peer, _) = listener.accept().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        let mut hello = [0];
        peer.read_exact(&mut hello).unwrap();
        assert_eq!(hello, [22]);
        let mut rest = Vec::new();
        peer.read_to_end(&mut rest)
            .expect("client must close stalled TLS connection");
        assert!(client.join().unwrap());
    }

    fn stalled_smtp(starttls: bool) {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            let result = smtp("127.0.0.1", port, starttls, Duration::from_millis(500));
            let _ = tx.send(result.is_err());
        });
        let (mut peer, _) = listener.accept().unwrap();
        peer.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
        if starttls {
            let mut reader = BufReader::new(peer.try_clone().unwrap());
            peer.write_all(b"220 localhost ready\r\n").unwrap();
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(line.starts_with("EHLO "));
            peer.write_all(b"250-localhost\r\n250 STARTTLS\r\n")
                .unwrap();
            line.clear();
            reader.read_line(&mut line).unwrap();
            assert_eq!(line, "STARTTLS\r\n");
            peer.write_all(b"220 go ahead\r\n").unwrap();
        }
        let mut hello = [0];
        peer.read_exact(&mut hello).unwrap();
        assert_eq!(hello, [22]);
        assert!(
            rx.recv_timeout(Duration::from_secs(3))
                .expect("stalled SMTP TLS must time out")
        );
    }

    #[test]
    fn stalled_smtp_implicit_tls() {
        stalled_smtp(false);
    }

    #[test]
    fn stalled_smtp_starttls() {
        stalled_smtp(true);
    }
}
