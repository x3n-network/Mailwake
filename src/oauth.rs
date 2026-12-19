use super::*;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    time::{Duration, Instant},
};
use url::Url;

#[derive(Clone, Copy, PartialEq, clap::ValueEnum, serde::Serialize, serde::Deserialize)]
pub enum Provider {
    Gmail,
    Outlook,
}
impl Provider {
    fn hosts(self) -> (&'static str, &'static str) {
        match self {
            Self::Gmail => ("imap.gmail.com", "smtp.gmail.com"),
            Self::Outlook => ("outlook.office365.com", "smtp.office365.com"),
        }
    }
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Grant {
    provider: Provider,
    client: String,
    secret: Option<String>,
    refresh: String,
}

fn challenge(v: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(v))
}
fn nonce() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| anyhow!("random source unavailable"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

impl Grant {
    fn scope(&self, smtp: bool) -> &'static str {
        match self.provider {
            Provider::Gmail => "https://mail.google.com/",
            Provider::Outlook if smtp => {
                "offline_access https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send"
            }
            Provider::Outlook => "offline_access https://outlook.office.com/IMAP.AccessAsUser.All",
        }
    }
    fn authorization(
        &self,
        redirect: &str,
        state: &str,
        verifier: &str,
        smtp: bool,
    ) -> Result<Url> {
        let mut url = Url::parse(match self.provider {
            Provider::Gmail => "https://accounts.google.com/o/oauth2/v2/auth",
            Provider::Outlook => "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
        })?;
        url.query_pairs_mut().extend_pairs([
            ("client_id", self.client.as_str()),
            ("response_type", "code"),
            ("redirect_uri", redirect),
            ("scope", self.scope(smtp)),
            ("state", state),
            ("code_challenge_method", "S256"),
            ("code_challenge", &challenge(verifier)),
        ]);
        if self.provider == Provider::Gmail {
            url.query_pairs_mut()
                .append_pair("access_type", "offline")
                .append_pair("prompt", "consent");
        }
        Ok(url)
    }
    fn exchange(
        &mut self,
        code: Option<(&str, &str, &str)>,
        smtp: bool,
        send: impl FnOnce(&str, &[(&str, &str)]) -> Result<Value>,
        save: impl FnOnce(&Grant) -> Result<()>,
    ) -> Result<String> {
        let mut form = vec![("client_id", self.client.as_str())];
        let endpoint = match self.provider {
            Provider::Gmail => {
                if let Some(s) = &self.secret {
                    form.push(("client_secret", s));
                }
                "https://oauth2.googleapis.com/token"
            }
            Provider::Outlook => {
                form.push(("scope", self.scope(smtp)));
                "https://login.microsoftonline.com/common/oauth2/v2.0/token"
            }
        };
        if let Some((c, r, v)) = code {
            form.extend([
                ("grant_type", "authorization_code"),
                ("code", c),
                ("redirect_uri", r),
                ("code_verifier", v),
            ]);
        } else {
            form.extend([
                ("grant_type", "refresh_token"),
                ("refresh_token", self.refresh.as_str()),
            ]);
        }
        let result = send(endpoint, &form)?;
        ensure!(
            result.get("error").is_none()
                && result["token_type"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case("bearer"))
                && result["expires_in"].as_u64().unwrap_or_default() > 30,
            "invalid OAuth response; reconnect profile"
        );
        let access = result["access_token"]
            .as_str()
            .filter(|s| valid(s))
            .context("invalid access token")?;
        if !result["refresh_token"].is_null() {
            let next = result["refresh_token"]
                .as_str()
                .filter(|s| valid(s))
                .context("invalid refresh token")?;
            if next != self.refresh {
                let mut updated = self.clone();
                updated.refresh = next.into();
                save(&updated)?;
                *self = updated;
            }
        }
        ensure!(
            valid(&self.refresh),
            "no refresh token; grant offline access"
        );
        Ok(access.into())
    }
}
fn valid(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_graphic())
}
fn post(endpoint: &str, form: &[(&str, &str)]) -> Result<Value> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .max_redirects(0)
        .build()
        .into();
    let mut response = agent
        .post(endpoint)
        .send_form(form.iter().copied())
        .map_err(|_| anyhow!("OAuth exchange failed; check registration and consent"))?;
    ensure!(response.status().is_success(), "OAuth exchange rejected");
    let bytes = response
        .body_mut()
        .with_config()
        .limit(65536)
        .read_to_vec()
        .map_err(|_| anyhow!("OAuth response unavailable"))?;
    serde_json::from_slice(&bytes).map_err(|_| anyhow!("invalid OAuth response"))
}
fn callback(line: &str, state: &str) -> Result<String> {
    let q = line
        .trim_end()
        .strip_prefix("GET /?")
        .and_then(|s| s.strip_suffix(" HTTP/1.1"))
        .context("invalid callback")?;
    let mut code = None;
    let mut matched = false;
    for (k, v) in url::form_urlencoded::parse(q.as_bytes()) {
        match k.as_ref() {
            "error" => anyhow::bail!("OAuth consent failed"),
            "state" => {
                ensure!(!matched && v == state, "invalid OAuth state");
                matched = true;
            }
            "code" => {
                ensure!(code.is_none() && valid(&v), "invalid OAuth code");
                code = Some(v.into_owned());
            }
            _ => (),
        }
    }
    ensure!(matched, "missing OAuth state");
    code.context("missing OAuth code")
}
fn browser(g: &Grant, smtp: bool) -> Result<(String, String, String)> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    listener.set_nonblocking(true)?;
    let host = if g.provider == Provider::Gmail {
        "127.0.0.1"
    } else {
        "localhost"
    };
    let redirect = format!("http://{host}:{}/", listener.local_addr()?.port());
    let state = nonce()?;
    let verifier = nonce()?;
    webbrowser::open(
        g.authorization(&redirect, &state, &verifier, smtp)?
            .as_str(),
    )
    .map_err(|_| anyhow!("cannot open browser"))?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(180) {
        let mut stream = match listener.accept() {
            Ok((s, _)) => s,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(50));
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        stream.set_read_timeout(Some(Duration::from_secs(3)))?;
        stream.set_write_timeout(Some(Duration::from_secs(3)))?;
        let mut line = String::new();
        if BufReader::new((&stream).take(16384))
            .read_line(&mut line)
            .is_err()
            || !line.ends_with('\n')
        {
            continue;
        }
        let result = callback(&line, &state);
        let _=stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nCache-Control: no-store\r\nConnection: close\r\n\r\nReturn to MailWake to check the result.");
        return Ok((result?, redirect, verifier));
    }
    anyhow::bail!("OAuth timed out")
}
pub struct Xoauth<'a>(pub &'a str, pub &'a str);
impl imap::Authenticator for Xoauth<'_> {
    type Response = String;
    fn process(&self, c: &[u8]) -> String {
        if !c.is_empty() || self.1.is_empty() {
            return String::new();
        }
        format!("user={}\x01auth=Bearer {}\x01\x01", self.0, self.1)
    }
}

impl Account {
    pub(crate) fn validate_oauth(&self) -> Result<()> {
        if let Some(g) = &self.oauth {
            let (imap, smtp) = g.provider.hosts();
            ensure!(
                self.password.is_empty()
                    && valid(&g.refresh)
                    && valid(&g.client)
                    && !self.email.contains(char::is_control)
                    && self.imap == imap
                    && self.smtp.as_deref().is_none_or(|h| self.write && h == smtp),
                "invalid OAuth profile"
            );
        }
        Ok(())
    }
    fn persist(&self) -> Result<()> {
        self.validate_oauth()?;
        entry(&self.name)?
            .set_password(&serde_json::to_string(self)?)
            .map_err(|_| anyhow!("cannot save OAuth profile to keyring"))
    }
    // Access tokens live for one connection. Reload after locking so concurrent MCP calls see rotation.
    pub(crate) fn access(&self) -> Result<Option<String>> {
        let Some(original) = &self.oauth else {
            return Ok(None);
        };
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = LOCK.lock().map_err(|_| anyhow!("refresh unavailable"))?;
        let mut current = Self::load(self.name.clone())?;
        let mut grant = current.oauth.take().context("profile changed")?;
        ensure!(
            current.email == self.email
                && current.smtp == self.smtp
                && grant.provider == original.provider
                && grant.client == original.client,
            "profile changed"
        );
        grant
            .exchange(None, self.smtp.is_some(), post, |updated| {
                current.oauth = Some(updated.clone());
                crate::accounts::refresh(&mut crate::accounts::db()?, &current.name, || {
                    current.persist()
                })
            })
            .map(Some)
    }
}
pub fn setup(name: String, provider: Provider, smtp: bool) -> Result<Value> {
    ensure!(name != "demo", "choose --profile NAME (demo is reserved)");
    let email = ask("Email address")?;
    email.parse::<lettre::Address>()?;
    ensure!(!email.contains(char::is_control), "invalid address");
    let key = entry(&name)?;
    ensure!(
        matches!(key.get_password(), Err(keyring::Error::NoEntry)),
        "profile exists or keyring unavailable"
    );
    let client = ask("Desktop client ID")?;
    ensure!(valid(&client), "invalid client ID");
    let secret = if provider == Provider::Gmail {
        Some(rpassword::prompt_password(
            "Google desktop client secret: ",
        )?)
        .filter(|s| !s.is_empty())
    } else {
        None
    };
    let write = smtp || ask("Allow local drafts? [y/N]")? == "y";
    let mut grant = Grant {
        provider,
        client,
        secret,
        refresh: String::new(),
    };
    let (code, redirect, verifier) = browser(&grant, smtp)?;
    let token = grant.exchange(Some((&code, &redirect, &verifier)), smtp, post, |_| Ok(()))?;
    let hosts = provider.hosts();
    let account = Account {
        name,
        email,
        imap: hosts.0.into(),
        smtp: smtp.then(|| hosts.1.into()),
        write,
        password: String::new(),
        agent: None,
        oauth: Some(grant),
    };
    account.connect_with(Some(token))?;
    crate::accounts::register(&account)?;
    Ok(json!({"profile":account.name,"imap":"connected","drafts":write,"smtp_configured":smtp}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser;
    #[test]
    fn pkce_callback() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(
            callback("GET /?state=s&code=a%2Bb HTTP/1.1", "s").unwrap(),
            "a+b"
        );
        for query in [
            "state=x&code=a",
            "code=a",
            "state=s&code=a&code=b",
            "state=s&error=denied&code=a",
        ] {
            assert!(callback(&format!("GET /?{query} HTTP/1.1"), "s").is_err());
        }
    }
    #[test]
    fn scopes_and_rotation() {
        let mut g = Grant {
            provider: Provider::Outlook,
            client: "id".into(),
            secret: None,
            refresh: "old".into(),
        };
        assert!(!g.scope(false).contains("SMTP"));
        assert!(g.scope(true).contains("SMTP.Send"));
        let mut saved = false;
        for new in [None, Some("next")] {
            let a=g.exchange(None, false, |url,form|{assert!(url.ends_with("/v2.0/token"));assert!(form.contains(&("refresh_token","old")));assert!(!form.iter().any(|x|x.0=="client_secret"));Ok(json!({"access_token":"access","refresh_token":new,"token_type":"Bearer","expires_in":3600}))},|_|{saved=true;Ok(())}).unwrap();
            assert_eq!(a, "access");
            assert_eq!(saved, new.is_some());
            assert_eq!(g.refresh, new.unwrap_or("old"));
        }
    }
    #[test]
    fn gmail_code() {
        let mut g = Grant {
            provider: Provider::Gmail,
            client: "id".into(),
            secret: Some("private".into()),
            refresh: String::new(),
        };
        let u = g
            .authorization("redirect", "state", "verifier", false)
            .unwrap();
        assert!(!u.as_str().contains("private"));
        assert!(u.as_str().contains("access_type=offline"));
        assert!(
            g.exchange(
                Some(("code", "redirect", "verifier")),
                false,
                |_, f| {
                    assert!(f.contains(&("code_verifier", "verifier")));
                    Ok(json!({"access_token":"access","token_type":"Bearer","expires_in":3600}))
                },
                |_| panic!()
            )
            .is_err()
        );
    }
    #[test]
    fn sasl() {
        use imap::Authenticator;
        let a = Xoauth("me", "token");
        assert_eq!(a.process(b""), "user=me\x01auth=Bearer token\x01\x01");
        assert_eq!(a.process(b"error"), "");
    }

    #[test]
    fn profile_and_rotation_fail_closed() {
        let mut account:Account=serde_json::from_value(json!({"name":"test","email":"a@example.org","imap":"imap.gmail.com","smtp":null,"password":"","write":true})).unwrap();
        assert!(account.oauth.is_none());
        let mut grant = Grant {
            provider: Provider::Gmail,
            client: "id".into(),
            secret: None,
            refresh: "old".into(),
        };
        let result=grant.exchange(None,false,|_,_|Ok(json!({"token_type":"Bearer","access_token":"short","refresh_token":"new","expires_in":3600})),|_|Err(anyhow!("keyring unavailable")));
        assert!(result.is_err());
        assert_eq!(grant.refresh, "old");
        account.oauth = Some(grant);
        account.validate_oauth().unwrap();
        account.smtp = Some("wrong.example.org".into());
        assert!(account.validate_oauth().is_err());
        account.smtp = Some("smtp.gmail.com".into());
        account.validate_oauth().unwrap();
        account.imap = "wrong.example.org".into();
        assert!(account.validate_oauth().is_err());
    }
    #[test]
    fn setup_command() {
        for provider in ["gmail", "outlook"] {
            let args =
                crate::Cli::try_parse_from(["mailwake", "--profile", "demo", "oauth", provider])
                    .unwrap();
            assert!(matches!(args.command, Action::Oauth { smtp: false, .. }));
            assert_eq!(
                crate::execute(args).unwrap_err().to_string(),
                "choose --profile NAME (demo is reserved)"
            );
        }
    }
}
