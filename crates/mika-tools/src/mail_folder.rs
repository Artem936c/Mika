//! Delegated Outlook account. No shared mailbox, cross-folder search,
//! refresh tokens, third-party URLs or automatic message retries.
mod device;
#[cfg(test)]
mod tests;
pub use device::Challenge;
#[cfg(test)]
use device::{app_id, device_page};

use crate::inbox::{label, Address, Endpoint, Error, Feed, Incoming, Reply, Result};
use crate::inbox_source::Route;
use mika_core::{dispatch_once::Delivery, secrets::Secret, storage::Db, work_order::WorkOrders};
use reqwest::{Client, RequestBuilder, StatusCode, Url};
use serde_json::{json, Value};
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

const FIELDS:&str="id,changeKey,conversationId,parentFolderId,receivedDateTime,from,sender,replyTo,subject,bodyPreview,isDraft";
fn client() -> Result<Client> {
    Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(15))
        .connect_timeout(Duration::from_secs(6))
        .build()
        .map_err(|_| Error::Unavailable)
}
fn segment(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 1024
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'=' | b'+'))
}
fn route(parts: &[&str]) -> Result<Url> {
    if !parts.iter().any(|s| !segment(s)) {
        let mut url =
            Url::parse("https://graph.microsoft.com/v1.0/me").map_err(|_| Error::Input)?;
        url.path_segments_mut()
            .map_err(|_| Error::Input)?
            .extend(parts);
        return Ok(url);
    }
    Err(Error::Input)
}
async fn response(call: RequestBuilder, limit: usize) -> Result<(StatusCode, Value)> {
    let mut data = call.send().await.map_err(|_| Error::Unavailable)?;
    if data.content_length().is_some_and(|x| x > limit as u64) {
        return Err(Error::Unavailable);
    }
    let mut out = Vec::new();
    while let Some(chunk) = data.chunk().await.map_err(|_| Error::Unavailable)? {
        if out.len() + chunk.len() > limit {
            return Err(Error::Unavailable);
        }
        out.extend_from_slice(&chunk);
    }
    Ok((
        data.status(),
        serde_json::from_slice(&out).map_err(|_| Error::Unavailable)?,
    ))
}
fn field<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key]
        .as_str()
        .filter(|s| label(s, 1024))
        .ok_or(Error::Changed)
}
fn address(recipient: &Value) -> Result<&str> {
    let s = field(&recipient["emailAddress"], "address")?;
    let Some((name, domain)) = s.split_once('@') else {
        return Err(Error::Changed);
    };
    if s.len() > 254
        || name.is_empty()
        || domain.is_empty()
        || domain.contains('@')
        || s.chars()
            .any(|c| c.is_whitespace() || matches!(c, '<' | '>' | ',' | ';'))
    {
        return Err(Error::Changed);
    }
    Ok(s)
}
fn parse(source: &Endpoint, observed: &str, item: &Value) -> Result<Incoming> {
    let Address::Outlook { mailbox, folder } = &source.address else {
        return Err(Error::Changed);
    };
    let id = field(item, "id")?;
    if !segment(id)
        || mailbox != observed
        || field(item, "parentFolderId")? != folder
        || item["isDraft"] != false
    {
        return Err(Error::Changed);
    }
    let peer = address(&item["from"])?;
    let outgoing = peer.eq_ignore_ascii_case(source.account());
    let can_reply = !outgoing
        && address(&item["sender"]).is_ok_and(|s| s.eq_ignore_ascii_case(peer))
        && item["replyTo"]
            .as_array()
            .is_some_and(|list| match list.as_slice() {
                [] => true,
                [only] => address(only).is_ok_and(|s| s.eq_ignore_ascii_case(peer)),
                _ => false,
            });
    let at = chrono::DateTime::parse_from_rfc3339(field(item, "receivedDateTime")?)
        .map_err(|_| Error::Changed)?
        .timestamp();
    Ok(Incoming {
        route: Route::outlook(observed, folder, id).ok_or(Error::Changed)?,
        peer: peer.to_owned(),
        author: peer.to_owned(),
        version: field(item, "changeKey")?.into(),
        thread: field(item, "conversationId")?.into(),
        at,
        can_reply,
        outgoing,
        reply: None,
        subject: item["subject"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(500)
            .collect(),
        text: item["bodyPreview"]
            .as_str()
            .unwrap_or_default()
            .chars()
            .take(255)
            .collect(),
    })
}
pub struct Graph {
    http: Client,
    token: Secret,
    expires: Instant,
    mailbox: String,
    account: String,
    allow_send: bool,
    stop: CancellationToken,
}
impl Drop for Graph {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}
impl Graph {
    pub fn account(&self) -> &str {
        &self.account
    }
    pub fn writable(&self) -> bool {
        self.allow_send
    }
    pub fn active(&self) -> bool {
        Instant::now() < self.expires && !self.stop.is_cancelled()
    }
    pub fn disconnect(&self) {
        self.stop.cancel()
    }
    fn get(&self, parts: &[&str]) -> Result<RequestBuilder> {
        if !self.active() {
            return Err(Error::Expired);
        }
        Ok(self
            .http
            .get(route(parts)?)
            .bearer_auth(self.token.expose()))
    }
    async fn json(&self, call: RequestBuilder) -> Result<Value> {
        let (code, v) = tokio::select! {
            biased;
            _=self.stop.cancelled()=>return Err(Error::Expired),
            r=response(call,1_048_576)=>r?,
        };
        if code == StatusCode::UNAUTHORIZED || code == StatusCode::FORBIDDEN {
            return Err(Error::Denied);
        }
        if !self.active() || code != StatusCode::OK {
            return Err(Error::Unavailable);
        }
        Ok(v)
    }
    async fn identity(&self) -> Result<(String, String)> {
        let v = self
            .json(
                self.get(&[])?
                    .query(&[("$select", "id,mail,userPrincipalName")]),
            )
            .await?;
        let mailbox = field(&v, "id")?;
        let account = field(&v, "mail").or_else(|_| field(&v, "userPrincipalName"))?;
        if !label(account, 100) || !account.contains('@') {
            return Err(Error::Changed);
        }
        Ok((mailbox.into(), account.into()))
    }
    async fn verify(&self) -> Result<()> {
        let (mailbox, owner) = self.identity().await?;
        if mailbox != self.mailbox || owner != self.account {
            return Err(Error::Changed);
        }
        Ok(())
    }
    pub async fn folders(
        &self,
        parent: Option<&Endpoint>,
    ) -> Result<(Vec<(Endpoint, bool)>, bool)> {
        self.verify().await?;
        let req = match parent {
            Some(source) => self.get(&["mailFolders", self.folder(source)?, "childFolders"])?,
            None => self.get(&["mailFolders"])?,
        };
        let result = self
            .json(req.query(&[
                ("$select", "id,parentFolderId,displayName,childFolderCount"),
                ("$top", "100"),
            ]))
            .await?;
        let mut list = Vec::new();
        for f in result["value"]
            .as_array()
            .ok_or(Error::Changed)?
            .iter()
            .take(100)
        {
            let id = field(f, "id")?;
            if let Some(p) = parent {
                if field(f, "parentFolderId")? != self.folder(p)? {
                    return Err(Error::Changed);
                }
            }
            if !segment(id) {
                continue;
            }
            if let Some(endpoint) =
                Endpoint::outlook(&self.mailbox, id, &self.account, field(f, "displayName")?)
            {
                list.push((
                    endpoint,
                    f["childFolderCount"].as_u64().unwrap_or_default() > 0,
                ));
            }
        }
        Ok((list, result["@odata.nextLink"].is_string()))
    }
    fn folder<'a>(&self, source: &'a Endpoint) -> Result<&'a str> {
        match &source.address {
            Address::Outlook { mailbox, folder }
                if mailbox == &self.mailbox && source.account() == self.account =>
            {
                Ok(folder)
            }
            _ => Err(Error::Changed),
        }
    }
    async fn verify_folder(&self, source: &Endpoint) -> Result<()> {
        self.verify().await?;
        let id = self.folder(source)?;
        let data = self
            .json(
                self.get(&["mailFolders", id])?
                    .query(&[("$select", "id,displayName")]),
            )
            .await?;
        if field(&data, "id")? != id || field(&data, "displayName")? != source.label() {
            return Err(Error::Changed);
        }
        Ok(())
    }
    async fn page(&self, source: &Endpoint) -> Result<(Vec<Incoming>, bool)> {
        self.verify_folder(source).await?;
        let folder = self.folder(source)?;
        let req = self.get(&["mailFolders", folder, "messages"])?.query(&[
            ("$select", FIELDS),
            ("$top", "32"),
            ("$orderby", "receivedDateTime desc"),
        ]);
        let value = self.json(req).await?;
        let mut partial = value["@odata.nextLink"].is_string();
        let mut list = Vec::new();
        for item in value["value"]
            .as_array()
            .ok_or(Error::Changed)?
            .iter()
            .take(32)
        {
            if field(item, "parentFolderId")? != folder {
                return Err(Error::Changed);
            }
            match parse(source, &self.mailbox, item) {
                Ok(row) if !row.text.trim().is_empty() || !row.subject.trim().is_empty() => {
                    list.push(row)
                }
                _ => partial = true,
            }
        }
        Ok((list, partial))
    }
    pub async fn read(&self, feed: &Feed, orders: &WorkOrders) -> Result<(Vec<Incoming>, bool)> {
        if !feed.valid(orders) {
            return Err(Error::Expired);
        }
        let stop = orders
            .source_lifetime(feed.binding())
            .ok_or(Error::Expired)?;
        let items = tokio::select! {
            biased;
            _=stop.cancelled()=>return Err(Error::Expired),
            v=self.page(feed.source())=>v?,
        };
        if !feed.valid(orders) {
            return Err(Error::Expired);
        }
        Ok(items)
    }
    async fn exact(
        &self,
        source: &Endpoint,
        item: &Incoming,
        full: bool,
    ) -> Result<(Incoming, Option<String>)> {
        self.verify_folder(source).await?;
        let folder = self.folder(source)?;
        let id = item.route.mail_id().ok_or(Error::Changed)?;
        let mut fields = FIELDS.to_owned();
        if full {
            fields.push_str(",body");
        }
        let req = self
            .get(&["mailFolders", folder, "messages", id])?
            .query(&[("$select", &fields)])
            .header("Prefer", "outlook.body-content-type=\"text\"");
        let v = self.json(req).await?;
        let fresh = parse(source, &self.mailbox, &v)?;
        if &fresh != item {
            return Err(Error::Changed);
        }
        let content = if full {
            if !v["body"]["contentType"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case("text"))
            {
                return Err(Error::Unavailable);
            }
            Some(
                v["body"]["content"]
                    .as_str()
                    .filter(|s| s.len() <= 196_608)
                    .ok_or(Error::Unavailable)?
                    .to_owned(),
            )
        } else {
            None
        };
        Ok((fresh, content))
    }
    pub async fn original(
        &self,
        feed: &Feed,
        item: &Incoming,
        orders: &WorkOrders,
    ) -> Result<String> {
        if !feed.valid(orders) {
            return Err(Error::Expired);
        }
        let stop = orders
            .source_lifetime(feed.binding())
            .ok_or(Error::Expired)?;
        tokio::select! {
            biased;
            _=stop.cancelled()=>Err(Error::Expired),
            v=self.exact(feed.source(),item,true)=>v?.1.ok_or(Error::Unavailable),
        }
    }
    /// A 202 acknowledges acceptance, not delivery. Never follow a redirect
    /// or retry this POST. No additional address is supplied by the renderer.
    pub async fn reply(&self, reply: &Reply, db: &Db) -> Result<Delivery> {
        if !self.allow_send {
            return Err(Error::NoSend);
        }
        let source = reply.feed.source();
        let folder = self.folder(source)?;
        let id = reply.original.route.mail_id().ok_or(Error::Changed)?;
        let (fresh, _) = tokio::select! {
            biased;
            _=reply.stop.cancelled()=>return Err(Error::Expired),
            item=self.exact(source,&reply.original,false)=>item?,
        };
        let url = route(&["mailFolders", folder, "messages", id, "reply"])?;
        let call = self
            .http
            .post(url)
            .bearer_auth(self.token.expose())
            .json(&json!({"message":{
                "body":{"contentType":"Text","content":reply.text}
            }}));
        if !self.active() {
            return Err(Error::Expired);
        }
        let receipt = reply.reserve(db, &fresh)?;
        let outcome = tokio::select! {
            biased;
            _=reply.stop.cancelled()=>Delivery::Unknown,
            _=self.stop.cancelled()=>Delivery::Unknown,
            v=call.send()=>match v{
                Ok(res) if res.status()==StatusCode::ACCEPTED=>Delivery::Confirmed,
                Ok(res) if matches!(res.status().as_u16(),400|401|403|404|412|422)=>Delivery::Refused,
                _=>Delivery::Unknown,
            }
        };
        receipt.resolve(db, outcome).map_err(|_| Error::Unknown)?;
        Ok(outcome)
    }
}
