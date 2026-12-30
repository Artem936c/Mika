use super::*;
use serde_json::json;
fn folder() -> Endpoint {
    Endpoint::outlook("owner", "f123", "me@ex.org", "Релиз").unwrap()
}
fn message() -> Value {
    json!({"id":"m456","parentFolderId":"f123","changeKey":"1","conversationId":"c",
       "receivedDateTime":"2025-02-21T12:30:00Z","isDraft":false,
       "subject":"REL-24","bodyPreview":"Когда будет готов REL-24?",
       "sender":{"emailAddress":{"address":"a@ex.org"}},"from":{"emailAddress":{"address":"a@ex.org"}},
       "replyTo":[]})
}
#[test]
fn folder_and_identity_are_exact_before_reading_or_replying() {
    let v = message();
    let a = parse(&folder(), "owner", &v).unwrap();
    assert!(a.can_reply);
    assert!(parse(&folder(), "other", &v).is_err());
    for key in [
        "changeKey",
        "conversationId",
        "parentFolderId",
        "id",
        "receivedDateTime",
    ] {
        let mut broken = v.clone();
        broken[key] = Value::Null;
        assert!(parse(&folder(), "owner", &broken).is_err());
    }
    let mut moved = v.clone();
    moved["parentFolderId"] = json!("child");
    assert!(parse(&folder(), "owner", &moved).is_err());
    let mut changed = v.clone();
    changed["replyTo"] = json!([{"emailAddress":{"address":"evil@ex.org"}}]);
    assert!(!parse(&folder(), "owner", &changed).unwrap().can_reply);
    changed["replyTo"] = json!([{"emailAddress":{"address":"a@ex.org"}}]);
    assert!(parse(&folder(), "owner", &changed).unwrap().can_reply);
    changed["sender"]["emailAddress"]["address"] = json!("other@ex.org");
    assert!(!parse(&folder(), "owner", &changed).unwrap().can_reply);
}
#[test]
fn fixed_hosts_and_folder_routes_limit_every_request() {
    let url = route(&["mailFolders", "f123", "messages", "m456", "reply"]).unwrap();
    assert_eq!(
        url.as_str(),
        "https://graph.microsoft.com/v1.0/me/mailFolders/f123/messages/m456/reply"
    );
    for bad in [
        "",
        "..",
        "./",
        "a?b",
        "a%2f",
        "/",
        "../other",
        "https://other.org/f",
        "\n",
    ] {
        assert!(route(&["mailFolders", bad]).is_err(), "{bad:?}");
    }
    assert!(!app_id("not-an-id"));
    assert!(app_id("a43b37a0-208b-4f5a-a9df-47925eae11c4"));
    for host in [
        "http://microsoft.com/devicelogin",
        "https://login.live.com/evil",
        "https://microsoft.com.evil.org/devicelogin",
    ] {
        assert!(!device_page(host));
    }
    assert!(device_page("https://microsoft.com/devicelogin"));
}
