use std::{
    collections::{HashMap, HashSet},
    fmt,
    time::Duration,
};

use reqwest::{
    Client, StatusCode, Url,
    header::{AUTHORIZATION, HeaderValue, LOCATION},
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{Folder, MessageId, Summary, config::ConnectionConfig};

const CORE: &str = "urn:ietf:params:jmap:core";
const MAIL: &str = "urn:ietf:params:jmap:mail";
const PAGE_SIZE: usize = 30;
const MAX_BODY_VALUE_BYTES: usize = 64 * 1024;
const MAX_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    InvalidUrl,
    InvalidToken,
    Authentication,
    Endpoint,
    Unsupported,
    Network,
    Response,
    Method,
    StalePage,
    Storage,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidUrl => "Enter an HTTPS Session URL without credentials or a fragment.",
            Self::InvalidToken => "Enter a valid bearer token.",
            Self::Authentication => "The server rejected the bearer token.",
            Self::Endpoint => "The server returned an unsupported API URL or redirect. Use a Session URL on the same HTTPS origin as the API.",
            Self::Unsupported => "The server did not provide a primary JMAP Mail account.",
            Self::Network => "Could not reach the mail server. Check the URL and connection, then retry.",
            Self::Response => "The server returned an invalid or oversized JMAP response.",
            Self::Method => "The server could not complete the JMAP request. Try again.",
            Self::StalePage => "The folder changed on the server. Refresh to continue browsing.",
            Self::Storage => "Could not access saved settings. Check the app’s data directory and retry.",
        })
    }
}

fn session_url(value: &str) -> Result<Url, Error> {
    let url = Url::parse(value.trim()).map_err(|_| Error::InvalidUrl)?;
    if url.scheme() != "https"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(Error::InvalidUrl);
    }
    Ok(url)
}

fn authorization(value: &str) -> Result<HeaderValue, Error> {
    let value = value.trim();
    if value.is_empty() || value.bytes().any(|byte| !byte.is_ascii_graphic()) {
        return Err(Error::InvalidToken);
    }
    let mut header =
        HeaderValue::from_str(&format!("Bearer {value}")).map_err(|_| Error::InvalidToken)?;
    header.set_sensitive(true);
    Ok(header)
}

impl ConnectionConfig {
    pub fn validate(session: &str, token: &str) -> Result<Self, Error> {
        let session_url = session_url(session)?.into();
        authorization(token)?;
        Ok(Self {
            session_url,
            api_token: token.trim().to_owned(),
        })
    }
}

#[derive(Clone)]
pub struct Reader {
    transport: Transport,
    api: Url,
    account: String,
    max_get: usize,
}

#[derive(Clone)]
struct Transport {
    client: Client,
    origin: Url,
    authorization: HeaderValue,
}

impl Transport {
    fn endpoint(&self, url: Url) -> Result<Url, Error> {
        if url.origin() != self.origin.origin() || session_url(url.as_str()).is_err() {
            return Err(Error::Endpoint);
        }
        Ok(url)
    }

    async fn request<T: DeserializeOwned>(
        &self,
        mut url: Url,
        body: Option<Value>,
    ) -> Result<T, Error> {
        for redirects in 0..=5 {
            let request = match &body {
                Some(body) => self.client.post(url.clone()).json(body),
                None => self.client.get(url.clone()),
            };
            let mut response = request
                .header(AUTHORIZATION, self.authorization.clone())
                .send()
                .await
                .map_err(|_| Error::Network)?;
            let status = response.status();
            if status.is_redirection() {
                let preserves_method = matches!(
                    status,
                    StatusCode::TEMPORARY_REDIRECT | StatusCode::PERMANENT_REDIRECT
                );
                if redirects == 5 || (body.is_some() && !preserves_method) {
                    return Err(Error::Endpoint);
                }
                let location = response
                    .headers()
                    .get(LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .ok_or(Error::Endpoint)?;
                url = self.endpoint(url.join(location).map_err(|_| Error::Endpoint)?)?;
                continue;
            }
            if matches!(status, StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN) {
                return Err(Error::Authentication);
            }
            if !status.is_success() {
                return Err(if status == StatusCode::NOT_FOUND {
                    Error::Endpoint
                } else {
                    Error::Network
                });
            }
            if response
                .content_length()
                .is_some_and(|length| length > MAX_RESPONSE_BYTES as u64)
            {
                return Err(Error::Response);
            }
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|_| Error::Network)? {
                if chunk.len() > MAX_RESPONSE_BYTES - bytes.len() {
                    return Err(Error::Response);
                }
                bytes.extend_from_slice(&chunk);
            }
            return serde_json::from_slice(&bytes).map_err(|_| Error::Response);
        }
        Err(Error::Endpoint)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Session {
    api_url: String,
    accounts: HashMap<String, Account>,
    primary_accounts: HashMap<String, String>,
    capabilities: HashMap<String, Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Account {
    account_capabilities: HashMap<String, Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Mailbox {
    id: String,
    name: String,
    role: Option<String>,
    sort_order: u64,
    my_rights: MailboxRights,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct MailboxRights {
    may_read_items: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub anchor: String,
    query_state: String,
}

#[derive(Clone)]
pub struct Page {
    pub rows: Vec<Summary>,
    pub queried_ids: Vec<String>,
    pub next: Option<Cursor>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Query {
    account_id: String,
    ids: Vec<String>,
    query_state: String,
    limit: Option<usize>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Get<T> {
    account_id: String,
    list: Vec<T>,
    #[serde(default)]
    not_found: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Email {
    id: String,
    from: Option<Vec<Address>>,
    subject: Option<String>,
    received_at: String,
    preview: String,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Detail {
    pub subject: String,
    pub sender: String,
    pub recipients: String,
    pub date: String,
    pub body: Option<MessageBody>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct MessageBody {
    pub text: String,
    pub truncated: bool,
    pub incomplete: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FullEmail {
    id: String,
    from: Option<Vec<Address>>,
    to: Option<Vec<Address>>,
    cc: Option<Vec<Address>>,
    subject: Option<String>,
    received_at: String,
    #[serde(default)]
    text_body: Vec<BodyPart>,
    #[serde(default)]
    html_body: Vec<BodyPart>,
    #[serde(default)]
    body_values: HashMap<String, BodyValue>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BodyPart {
    part_id: Option<String>,
    #[serde(rename = "type")]
    media_type: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct BodyValue {
    value: Option<String>,
    #[serde(default)]
    is_encoding_problem: bool,
    #[serde(default)]
    is_truncated: bool,
}

#[derive(Deserialize)]
struct Address {
    name: Option<String>,
    email: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Envelope {
    method_responses: Vec<(String, Value, String)>,
}

impl Reader {
    pub async fn connect(config: &ConnectionConfig) -> Result<(Self, Vec<Folder>), Error> {
        let transport = Transport {
            client: Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(8))
                .timeout(Duration::from_secs(20))
                .build()
                .map_err(|_| Error::Network)?,
            origin: session_url(&config.session_url)?,
            authorization: authorization(&config.api_token)?,
        };
        Self::connect_with(transport).await
    }

    #[cfg(test)]
    pub(crate) fn fixture() -> Self {
        let origin = Url::parse("https://mail.example.test/session").unwrap();
        Self {
            transport: Transport {
                client: Client::new(),
                origin: origin.clone(),
                authorization: authorization("fake-test-token").unwrap(),
            },
            api: origin.join("/api").unwrap(),
            account: "fixture".into(),
            max_get: 5,
        }
    }

    async fn connect_with(transport: Transport) -> Result<(Self, Vec<Folder>), Error> {
        let session: Session = transport.request(transport.origin.clone(), None).await?;
        let reader = Self::from_session(transport, session)?;
        let reply: Get<Mailbox> = reader.call(
            "Mailbox/get",
            json!({"accountId": reader.account, "properties": ["id", "name", "role", "parentId", "sortOrder", "myRights"]}),
        ).await?;
        reader.check_account(&reply.account_id)?;
        Ok((reader, readable_folders(reply.list)))
    }

    fn from_session(transport: Transport, session: Session) -> Result<Self, Error> {
        let core = session.capabilities.get(CORE).ok_or(Error::Unsupported)?;
        if !session.capabilities.contains_key(MAIL) {
            return Err(Error::Unsupported);
        }
        let account = session
            .primary_accounts
            .get(MAIL)
            .filter(|id| {
                session
                    .accounts
                    .get(*id)
                    .is_some_and(|account| account.account_capabilities.contains_key(MAIL))
            })
            .ok_or(Error::Unsupported)?;
        let api = transport.endpoint(Url::parse(&session.api_url).map_err(|_| Error::Endpoint)?)?;
        let max_get = core
            .get("maxObjectsInGet")
            .and_then(Value::as_u64)
            .filter(|limit| *limit > 0)
            .ok_or(Error::Response)?;
        Ok(Self {
            transport,
            api,
            account: account.clone(),
            max_get: max_get.min(PAGE_SIZE as u64) as usize,
        })
    }

    async fn call<T: DeserializeOwned>(&self, method: &str, args: Value) -> Result<T, Error> {
        let envelope: Envelope = self
            .transport
            .request(
                self.api.clone(),
                Some(json!({
                    "using": [CORE, MAIL],
                    "methodCalls": [[method, args, "read"]],
                })),
            )
            .await?;
        method_result(envelope, method)
    }

    fn check_account(&self, account: &str) -> Result<(), Error> {
        if self.account == account {
            Ok(())
        } else {
            Err(Error::Response)
        }
    }

    pub async fn detail(&self, id: &str) -> Result<Option<Detail>, Error> {
        let reply: Get<FullEmail> = self
            .call(
                "Email/get",
                json!({
                    "accountId": self.account,
                    "ids": [id],
                    "properties": ["id", "from", "to", "cc", "subject", "receivedAt",
                                   "textBody", "htmlBody", "bodyValues"],
                    "bodyProperties": ["partId", "type"],
                    "fetchTextBodyValues": true,
                    "fetchHTMLBodyValues": true,
                    "maxBodyValueBytes": MAX_BODY_VALUE_BYTES,
                }),
            )
            .await?;
        self.decode_detail(id, reply)
    }

    fn decode_detail(&self, id: &str, reply: Get<FullEmail>) -> Result<Option<Detail>, Error> {
        self.check_account(&reply.account_id)?;
        match (reply.list.len(), reply.not_found.as_slice()) {
            (0, [missing]) if missing == id => Ok(None),
            (1, []) if reply.list[0].id == id => Ok(reply.list.into_iter().next().map(full_detail)),
            _ => Err(Error::Response),
        }
    }

    pub async fn page(&self, folder: &str, cursor: Option<&Cursor>) -> Result<Page, Error> {
        let mut args = json!({
            "accountId": self.account,
            "filter": {"inMailbox": folder},
            "sort": [{"property": "receivedAt", "isAscending": false}],
            "limit": PAGE_SIZE,
        });
        if let Some(cursor) = cursor {
            args["anchor"] = json!(cursor.anchor);
            args["anchorOffset"] = json!(1);
        }
        let query: Query = self.call("Email/query", args).await?;
        self.check_account(&query.account_id)?;
        let next = next_cursor(&query, cursor)?;
        let mut emails = HashMap::new();
        for ids in query.ids.chunks(self.max_get) {
            let reply: Get<Email> = self
                .call(
                    "Email/get",
                    json!({
                        "accountId": self.account,
                        "ids": ids,
                        "properties": ["id", "from", "subject", "receivedAt", "preview"],
                    }),
                )
                .await?;
            self.check_account(&reply.account_id)?;
            for email in reply.list {
                if ids.contains(&email.id) {
                    emails.insert(email.id.clone(), email);
                }
            }
        }
        let rows = query
            .ids
            .iter()
            .filter_map(|id| emails.remove(id).map(summary))
            .collect();
        Ok(Page {
            rows,
            queried_ids: query.ids,
            next,
        })
    }
}

fn method_result<T: DeserializeOwned>(envelope: Envelope, method: &str) -> Result<T, Error> {
    let mut matching = envelope
        .method_responses
        .into_iter()
        .filter(|(_, _, id)| id == "read");
    let (name, value, _) = matching.next().ok_or(Error::Response)?;
    if matching.next().is_some() {
        return Err(Error::Response);
    }
    if name == "error" {
        return Err(match value.get("type").and_then(Value::as_str) {
            Some("anchorNotFound") if method == "Email/query" => Error::StalePage,
            Some("forbidden") => Error::Authentication,
            _ => Error::Method,
        });
    }
    if name != method {
        return Err(Error::Response);
    }
    serde_json::from_value(value).map_err(|_| Error::Response)
}

fn next_cursor(query: &Query, previous: Option<&Cursor>) -> Result<Option<Cursor>, Error> {
    let limit = query.limit.unwrap_or(PAGE_SIZE).min(PAGE_SIZE);
    if limit == 0 || query.ids.len() > limit {
        return Err(Error::Response);
    }
    let unique: HashSet<_> = query.ids.iter().collect();
    if unique.len() != query.ids.len()
        || previous.is_some_and(|cursor| {
            cursor.query_state != query.query_state || unique.contains(&cursor.anchor)
        })
    {
        return Err(Error::StalePage);
    }
    Ok(query
        .ids
        .last()
        .filter(|_| query.ids.len() == limit)
        .map(|anchor| Cursor {
            anchor: anchor.clone(),
            query_state: query.query_state.clone(),
        }))
}

fn readable_folders(mut mailboxes: Vec<Mailbox>) -> Vec<Folder> {
    mailboxes.retain(|folder| folder.my_rights.may_read_items);
    mailboxes.sort_by(|left, right| {
        (&left.sort_order, &left.name, &left.id).cmp(&(&right.sort_order, &right.name, &right.id))
    });
    mailboxes
        .into_iter()
        .map(|folder| Folder {
            id: folder.id,
            name: folder.name,
            inbox: folder.role.as_deref() == Some("inbox"),
        })
        .collect()
}

fn subject(value: Option<String>) -> String {
    value
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "(No subject)".into())
}

fn addresses(values: Option<Vec<Address>>, include_email: bool) -> String {
    values
        .unwrap_or_default()
        .into_iter()
        .map(
            |address| match address.name.filter(|name| !name.trim().is_empty()) {
                Some(name) if include_email => format!("{name} <{}>", address.email),
                Some(name) => name,
                None => address.email,
            },
        )
        .collect::<Vec<_>>()
        .join(", ")
}

fn sender(values: Option<Vec<Address>>, include_email: bool) -> String {
    let sender = addresses(values, include_email);
    if sender.is_empty() {
        "Unknown sender".into()
    } else {
        sender
    }
}

fn summary(email: Email) -> Summary {
    Summary {
        id: MessageId::Online(email.id),
        sender: sender(email.from, false),
        subject: subject(email.subject),
        date: email
            .received_at
            .split('T')
            .next()
            .unwrap_or_default()
            .to_owned(),
        preview: email.preview,
    }
}

fn full_detail(email: FullEmail) -> Detail {
    let body = message_body(&email.text_body, &email.body_values)
        .or_else(|| message_body(&email.html_body, &email.body_values));
    let recipients = [
        ("To", addresses(email.to, true)),
        ("Cc", addresses(email.cc, true)),
    ]
    .into_iter()
    .filter(|(_, addresses)| !addresses.is_empty())
    .map(|(label, addresses)| format!("{label} {addresses}"))
    .collect::<Vec<_>>()
    .join("\n");
    Detail {
        subject: subject(email.subject),
        sender: sender(email.from, true),
        recipients,
        date: email.received_at,
        body,
    }
}

fn message_body(parts: &[BodyPart], values: &HashMap<String, BodyValue>) -> Option<MessageBody> {
    let mut text = Vec::new();
    let mut truncated = false;
    let mut incomplete = false;
    for part in parts {
        let html = part.media_type.eq_ignore_ascii_case("text/html");
        if !html && !part.media_type.eq_ignore_ascii_case("text/plain") {
            continue;
        }
        let Some(value) = part.part_id.as_ref().and_then(|id| values.get(id)) else {
            incomplete = true;
            continue;
        };
        truncated |= value.is_truncated;
        incomplete |= value.is_encoding_problem;
        let Some(content) = &value.value else {
            incomplete = true;
            continue;
        };
        let content = if html {
            crate::body::html_text(content)
        } else {
            content.replace("\r\n", "\n").replace('\r', "\n")
        };
        if !content.trim().is_empty() {
            text.push(content);
        }
    }
    (!text.is_empty()).then(|| MessageBody {
        text: text.join("\n\n"),
        truncated,
        incomplete,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn transport() -> Transport {
        Transport {
            client: Client::new(),
            origin: Url::parse("https://mail.example.test/.well-known/jmap").unwrap(),
            authorization: authorization("fake-test-token").unwrap(),
        }
    }

    fn session(api: &str) -> Value {
        json!({
            "apiUrl": api,
            "capabilities": {(CORE): {"maxObjectsInGet": 5}, (MAIL): {}},
            "primaryAccounts": {(MAIL): "account"},
            "accounts": {"account": {"accountCapabilities": {(MAIL): {}}}}
        })
    }

    #[test]
    fn session_requires_mail_on_the_primary_account_and_a_same_origin_api() {
        let json = session("https://mail.example.test:443/api");
        let reader =
            Reader::from_session(transport(), serde_json::from_value(json.clone()).unwrap())
                .unwrap();
        assert_eq!(reader.account, "account");
        assert_eq!(reader.max_get, 5);
        let mut no_mail = json;
        no_mail["accounts"]["account"]["accountCapabilities"] = json!({});
        assert!(matches!(
            Reader::from_session(transport(), serde_json::from_value(no_mail).unwrap()),
            Err(Error::Unsupported)
        ));

        for api in [
            "http://mail.example.test/api",
            "https://mail.example.test:444/api",
            "https://other.example.test/api",
            "https://user@mail.example.test/api",
        ] {
            let session = serde_json::from_value(session(api)).unwrap();
            assert!(matches!(
                Reader::from_session(transport(), session),
                Err(Error::Endpoint)
            ));
        }
    }

    #[test]
    fn a_redirect_uses_exactly_the_configured_https_origin() {
        let transport = transport();
        let origin = &transport.origin;
        assert!(transport.endpoint(origin.join("/session").unwrap()).is_ok());
        for target in [
            "//another.example.test/api",
            "http://mail.example.test/api",
            "https://mail.example.test:8443/api",
        ] {
            assert_eq!(
                transport.endpoint(origin.join(target).unwrap()),
                Err(Error::Endpoint)
            );
        }
    }

    #[test]
    fn folders_are_filtered_by_rights_and_sorted_stably() {
        let mailboxes = serde_json::from_value(json!([
            {"id":"z", "name":"Shared", "sortOrder":1, "myRights":{"mayReadItems":true}},
            {"id":"a", "name":"Shared", "sortOrder":1, "myRights":{"mayReadItems":true}},
            {"id":"hidden", "name":"Hidden", "sortOrder":0, "myRights":{"mayReadItems":false}},
            {"id":"i", "name":"Inbox", "role":"inbox", "sortOrder":2, "myRights":{"mayReadItems":true}}
        ])).unwrap();
        let folders = readable_folders(mailboxes);
        assert_eq!(
            folders
                .iter()
                .map(|folder| folder.id.as_str())
                .collect::<Vec<_>>(),
            ["a", "z", "i"]
        );
        assert!(folders[2].inbox);
        assert!(readable_folders(Vec::new()).is_empty());
    }

    #[test]
    fn method_results_are_correlated_and_errors_are_decoded() {
        let envelope = |value| serde_json::from_value(json!({"methodResponses": value})).unwrap();
        assert_eq!(
            method_result::<Value>(
                envelope(
                    json!([["Email/query", {"ids":[]}, "other"], ["error", {"type":"anchorNotFound"}, "read"]])
                ),
                "Email/query"
            ),
            Err(Error::StalePage)
        );
        assert_eq!(
            method_result::<Value>(
                envelope(json!([["error", {"type":"forbidden"}, "read"]])),
                "Mailbox/get"
            ),
            Err(Error::Authentication)
        );
        assert_eq!(
            method_result::<Value>(
                envelope(json!([
                    ["Email/get", {}, "read"],
                    ["Email/get", {}, "read"]
                ])),
                "Email/get"
            ),
            Err(Error::Response)
        );
    }

    fn email_detail(value: Value) -> Detail {
        let mut email = json!({
            "id": "message",
            "from": [{"name":"Mara Chen", "email":"mara@example.test"}],
            "to": [{"email":"reader@example.test"}],
            "cc": [{"name":"Team", "email":"team@example.test"}],
            "subject": "Field notes",
            "receivedAt": "2026-12-09T00:00:00Z"
        });
        for (key, value) in value.as_object().unwrap() {
            email[key] = value.clone();
        }
        Reader::fixture()
            .decode_detail(
                "message",
                serde_json::from_value(json!({
                    "accountId":"fixture", "list":[email], "notFound":[]
                }))
                .unwrap(),
            )
            .unwrap()
            .unwrap()
    }

    #[test]
    fn detail_uses_the_text_preferred_representation_in_server_part_order() {
        let detail = email_detail(json!({
            "textBody": [
                {"partId":"z", "type":"text/plain"},
                {"partId":"b", "type":"text/html"},
                {"partId":"image", "type":"image/jpeg"},
                {"partId":"a", "type":"text/plain"}
            ],
            "htmlBody": [{"partId":"alt", "type":"text/html"}],
            "bodyValues": {
                "a":{"value":"Third"},
                "alt":{"value":"<p>Alternative</p>"},
                "b":{"value":"<p>Second &amp; last HTML part.</p>"},
                "z":{"value":"First\r\nPlain"}
            }
        }));
        assert_eq!(detail.sender, "Mara Chen <mara@example.test>");
        assert_eq!(
            detail.recipients,
            "To reader@example.test\nCc Team <team@example.test>"
        );
        assert_eq!(
            detail.body.unwrap().text,
            "First\nPlain\n\nSecond & last HTML part.\n\nThird"
        );
    }

    #[test]
    fn html_only_body_extracts_text_and_reports_truncation_and_missing_parts() {
        let body = email_detail(json!({
            "htmlBody": [
                {"partId":"html", "type":"text/html"},
                {"partId":"missing", "type":"text/html"},
                {"partId":"encoding", "type":"text/html"}
            ],
            "bodyValues": {
                "html":{"value": "<head><style>secret</style></head><p>Hello <a href='https://example.test/link'>field team</a>!<br>News &amp; notes <img src='https://example.test/pixel'><script>hidden()</script></p><div hidden>hidden</div><p>Next paragraph", "isTruncated":true},
                "encoding":{"isEncodingProblem":true}
            }
        })).body.unwrap();
        assert_eq!(
            body.text,
            "Hello field team!\nNews & notes\n\nNext paragraph"
        );
        assert!(body.truncated);
        assert!(body.incomplete);

        assert_eq!(
            email_detail(json!({
                "textBody":[{"partId":"missing","type":"text/plain"}]
            }))
            .body,
            None
        );
    }

    #[test]
    fn detail_distinguishes_not_found_from_an_invalid_reply() {
        let reader = Reader::fixture();
        let reply = |account, missing| {
            serde_json::from_value(json!({
                "accountId": account, "list":[], "notFound":missing
            }))
            .unwrap()
        };
        assert_eq!(
            reader.decode_detail("message", reply("fixture", ["message"])),
            Ok(None)
        );
        assert_eq!(
            reader.decode_detail("message", reply("fixture", ["other"])),
            Err(Error::Response)
        );
        assert_eq!(
            reader.decode_detail("message", reply("other", ["message"])),
            Err(Error::Response)
        );
    }

    #[test]
    fn paging_uses_the_server_limit_and_rejects_a_stale_or_repeated_anchor() {
        let query = |state, ids: &[&str]| Query {
            account_id: "account".into(),
            ids: ids.iter().map(|id| (*id).to_owned()).collect(),
            query_state: state,
            limit: Some(2),
        };
        let cursor = next_cursor(&query("s1".into(), &["one", "two"]), None)
            .unwrap()
            .unwrap();
        assert_eq!(cursor.anchor, "two");
        assert_eq!(
            next_cursor(&query("s1".into(), &["three"]), Some(&cursor)),
            Ok(None)
        );
        assert_eq!(
            next_cursor(&query("s2".into(), &["three"]), Some(&cursor)),
            Err(Error::StalePage)
        );
        assert_eq!(
            next_cursor(&query("s1".into(), &["two", "three"]), Some(&cursor)),
            Err(Error::StalePage)
        );
        assert_eq!(
            next_cursor(&query("s1".into(), &["three", "three"]), Some(&cursor)),
            Err(Error::StalePage)
        );
    }
}
