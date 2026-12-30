use super::*;
const DEVICE: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/devicecode";
const TOKEN: &str = "https://login.microsoftonline.com/common/oauth2/v2.0/token";
pub(super) fn app_id(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(i, c)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}
pub(super) fn device_page(url: &str) -> bool {
    matches!(
        url.trim_end_matches('/'),
        "https://microsoft.com/devicelogin"
            | "https://www.microsoft.com/devicelogin"
            | "https://login.microsoftonline.com/common/oauth2/deviceauth"
    )
}
pub struct Challenge {
    http: Client,
    id: String,
    code: Secret,
    display: String,
    send: bool,
    seconds: u64,
    expires: Instant,
    interval: u64,
}
impl Challenge {
    pub fn user_code(&self) -> &str {
        &self.display
    }
    pub fn seconds(&self) -> u64 {
        self.seconds
    }
    pub async fn begin(id: &str, send: bool) -> Result<Self> {
        if !app_id(id) {
            return Err(Error::Input);
        }
        let http = client()?;
        let scope = if send {
            "User.Read Mail.Read Mail.Send"
        } else {
            "User.Read Mail.Read"
        };
        let (code, v) = response(
            http.post(DEVICE)
                .form(&[("client_id", id), ("scope", scope)]),
            32_768,
        )
        .await?;
        if code != StatusCode::OK {
            return Err(Error::Denied);
        }
        if !device_page(field(&v, "verification_uri")?) {
            return Err(Error::Denied);
        }
        let display = field(&v, "user_code")?;
        if display.len() > 32
            || !display
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'-')
        {
            return Err(Error::Changed);
        }
        let seconds = v["expires_in"]
            .as_u64()
            .filter(|n| (1..=3600).contains(n))
            .ok_or(Error::Changed)?;
        Ok(Self {
            http,
            id: id.into(),
            send,
            display: display.into(),
            code: Secret::new(field(&v, "device_code")?),
            expires: Instant::now() + Duration::from_secs(seconds),
            seconds,
            interval: v["interval"].as_u64().unwrap_or(5).max(5).min(seconds),
        })
    }
    pub async fn finish(self) -> Result<Graph> {
        let mut interval = self.interval;
        while Instant::now() < self.expires {
            tokio::time::sleep(Duration::from_secs(interval)).await;
            if Instant::now() >= self.expires {
                break;
            }
            let req = self.http.post(TOKEN).form(&[
                ("client_id", self.id.as_str()),
                ("device_code", self.code.expose()),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ]);
            let (status, value) = response(req, 128_000).await?;
            match value["error"].as_str() {
                Some("authorization_pending") => continue,
                Some("slow_down") => {
                    interval += 5;
                    continue;
                }
                Some(_) => return Err(Error::Denied),
                _ => {}
            }
            if status != StatusCode::OK
                || !field(&value, "token_type")?.eq_ignore_ascii_case("bearer")
            {
                return Err(Error::Denied);
            }
            let token = value["access_token"]
                .as_str()
                .filter(|s| {
                    !s.is_empty() && s.len() <= 65_536 && !s.chars().any(char::is_whitespace)
                })
                .ok_or(Error::Changed)?;
            let seconds = value["expires_in"]
                .as_u64()
                .filter(|n| *n > 5)
                .ok_or(Error::Expired)?
                .min(86_400);
            let mut graph = Graph {
                http: self.http,
                token: Secret::new(token),
                allow_send: self.send,
                mailbox: String::new(),
                account: String::new(),
                stop: CancellationToken::new(),
                expires: Instant::now() + Duration::from_secs(seconds - 5),
            };
            (graph.mailbox, graph.account) = graph.identity().await?;
            return Ok(graph);
        }
        Err(Error::Expired)
    }
}
