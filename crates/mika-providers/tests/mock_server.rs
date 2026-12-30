//! Adapters against a fake HTTP server on 127.0.0.1.

use futures::StreamExt;
use mika_core::llm::{ChatMessage, LlmChunk, LlmError, LlmProvider, LlmRequest, ToolCall};
use mika_core::secrets::Secret;
use mika_providers::anthropic::AnthropicProvider;
use mika_providers::openai::OpenAiProvider;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::oneshot;

/// Serves one request. Returns the base URL and the raw request text.
async fn serve(response: String) -> (String, oneshot::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let (tx, rx) = oneshot::channel();
    tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = Vec::new();
        let mut tmp = [0u8; 4096];
        loop {
            let n = sock.read(&mut tmp).await.unwrap();
            buf.extend_from_slice(&tmp[..n]);
            let text = String::from_utf8_lossy(&buf).to_string();
            if let Some(end) = text.find("\r\n\r\n") {
                let len = text[..end]
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .map(|v| v.trim().parse::<usize>().unwrap())
                    })
                    .unwrap_or(0);
                if buf.len() >= end + 4 + len {
                    let _ = tx.send(text);
                    break;
                }
            }
            if n == 0 {
                break;
            }
        }
        sock.write_all(response.as_bytes()).await.unwrap();
        sock.shutdown().await.ok();
    });
    (format!("http://{addr}"), rx)
}

fn sse_response(events: &[&str]) -> String {
    let body: String = events.iter().map(|e| format!("{e}\n\n")).collect();
    format!("HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n{body}")
}

fn request() -> LlmRequest {
    LlmRequest {
        messages: vec![ChatMessage::user("привет")],
        tools: vec![],
    }
}

async fn collect(p: &dyn LlmProvider) -> Vec<Result<LlmChunk, LlmError>> {
    p.stream(request()).await.unwrap().collect().await
}

fn request_json(raw: &str) -> serde_json::Value {
    serde_json::from_str(raw.split_once("\r\n\r\n").unwrap().1).unwrap()
}

#[tokio::test]
async fn luna_probe_includes_a_function_and_sets_none_on_chat_completions() {
    let (base, seen) = serve(sse_response(&[
        r#"data: {"choices":[{"delta":{"content":"ok"}}]}"#,
        "data: [DONE]",
    ]))
    .await;
    let p = OpenAiProvider::new(format!("{base}/v1"), "gpt-6-luna".into(), None);
    mika_providers::probe(&p).await.unwrap();
    let raw = seen.await.unwrap();
    assert!(raw.starts_with("POST /v1/chat/completions "));
    let body = request_json(&raw);
    assert_eq!(body["model"], "gpt-6-luna");
    assert_eq!(body["reasoning_effort"], "none");
    assert_eq!(body["tools"][0]["function"]["name"], "connection_check");
    assert_eq!(body["tools"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn explicit_effort_uses_responses_stream_without_repeating_text_or_exposing_reasoning() {
    use mika_core::config::{LlmConfig, ReasoningApi, ReasoningSetting};
    use mika_core::secrets::MemorySecretStore;
    let (url,seen)=serve(sse_response(&[
        r#"data: {"type":"response.reasoning_summary_text.delta","delta":"internal"}"#,
        r#"data: {"type":"response.output_text.delta","delta":"При"}"#,
        r#"data: {"type":"response.output_text.delta","delta":"вет"}"#,
        r#"data: {"type":"response.completed","response":{"status":"completed","output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Привет"}]}],"usage":{"input_tokens":20,"output_tokens":3}}}"#
    ])).await;
    let mut cfg = LlmConfig {
        base_url: format!("{url}/v1/"),
        model: "gpt-6-luna".into(),
        reasoning: Some(ReasoningSetting {
            model: "gpt-6-luna".into(),
            api: ReasoningApi::Responses,
            effort: "high".into(),
        }),
        ..Default::default()
    };
    let p = mika_providers::build_provider(&cfg, &MemorySecretStore::default()).unwrap();
    assert_eq!(
        collect(&*p).await,
        vec![
            Ok(LlmChunk::Text("При".into())),
            Ok(LlmChunk::Text("вет".into()))
        ]
    );
    let raw = seen.await.unwrap();
    assert!(raw.starts_with("POST /v1/responses "));
    let b = request_json(&raw);
    assert_eq!(b["reasoning"]["effort"], "high");
    assert_eq!(b["input"][0]["content"], "привет");
    assert_eq!(b["store"], false);
    assert!(b.get("stream_options").is_none());
    cfg.model = "gpt-4o-mini".into();
    assert!(cfg.active_reasoning().is_none());
}

#[tokio::test]
async fn responses_calls_are_committed_once_and_only_on_completion() {
    use mika_core::config::{ReasoningApi, ReasoningSetting};
    for status in ["completed", "failed", "incomplete"] {
        let end = format!(
            r#"data: {{"type":"response.{status}","response":{{"status":"{status}","error":null}}}}"#
        );
        let (url,_)=serve(sse_response(&[
            r#"data: {"type":"response.function_call_arguments.delta","delta":"{\"text\":"}"#,
            r#"data: {"type":"response.output_item.done","output_index":0,"item":{"type":"function_call","name":"echo","arguments":"{\"text\":\"hi\"}","call_id":"c1","id":"fc_1"}}"#,
            &end
        ])).await;
        let p = OpenAiProvider::new(url, "gpt-6-luna".into(), None).with_reasoning(Some(
            &ReasoningSetting {
                model: "gpt-6-luna".into(),
                api: ReasoningApi::Responses,
                effort: "low".into(),
            },
        ));
        let parts = collect(&p).await;
        if status == "completed" {
            assert_eq!(
                parts[0],
                Ok(LlmChunk::ToolCall(ToolCall {
                    id: "c1".into(),
                    name: "echo".into(),
                    arguments: json!({"text":"hi"})
                }))
            );
            assert!(matches!(&parts[1], Ok(LlmChunk::Continuation(_))));
            assert_eq!(parts.len(), 2);
        } else {
            assert!(matches!(parts.as_slice(), [Err(LlmError::Provider(_))]));
        }
    }
}

#[tokio::test]
async fn provider_specific_controls_use_their_own_wire_format() {
    use mika_core::config::{LlmConfig, ProviderKind, ReasoningApi, ReasoningSetting};
    use mika_core::secrets::MemorySecretStore;
    for (kind, api, effort, path, expected) in [
        (
            ProviderKind::Openai,
            ReasoningApi::Router,
            "low",
            "/reasoning/effort",
            "low",
        ),
        (
            ProviderKind::Openai,
            ReasoningApi::Chat,
            "high",
            "/reasoning_effort",
            "high",
        ),
        (
            ProviderKind::Ollama,
            ReasoningApi::Ollama,
            "off",
            "/reasoning_effort",
            "none",
        ),
        (
            ProviderKind::Ollama,
            ReasoningApi::Ollama,
            "on",
            "/reasoning_effort",
            "medium",
        ),
        (
            ProviderKind::Anthropic,
            ReasoningApi::Anthropic,
            "xhigh",
            "/output_config/effort",
            "xhigh",
        ),
    ] {
        let (base_url, seen) = serve(sse_response(&[if kind == ProviderKind::Anthropic {
            r#"data: {"type":"message_stop"}"#
        } else {
            "data: [DONE]"
        }]))
        .await;
        let cfg = LlmConfig {
            kind,
            base_url,
            model: "example".into(),
            reasoning: Some(ReasoningSetting {
                model: "example".into(),
                api,
                effort: effort.into(),
            }),
            ..Default::default()
        };
        let p = mika_providers::build_provider(&cfg, &MemorySecretStore::default()).unwrap();
        assert!(collect(&*p).await.iter().all(Result::is_ok));
        let raw = seen.await.unwrap();
        assert!(!raw.starts_with("POST /responses "));
        assert_eq!(request_json(&raw).pointer(path).unwrap(), expected);
    }
}

#[tokio::test]
async fn signed_tool_context_is_not_visible_text_or_a_second_tool_call() {
    let (url,_) = serve(sse_response(&[
        r#"data: {"choices":[{"delta":{"reasoning_details":[{"type":"reasoning.encrypted","data":"masked-test"}]}}]}"#,
        r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"clock","arguments":"{}"}}]},"finish_reason":"tool_calls"}]}"#,
        "data: [DONE]",
    ])).await;
    let openai = OpenAiProvider::new(url, "proxy".into(), None);
    let (url,_) = serve(sse_response(&[
        r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}"#,
        r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"masked-test"}}"#,
        r#"data: {"type":"content_block_stop","index":0}"#,
        r#"data: {"type":"content_block_start","index":1,"content_block":{"type":"tool_use","name":"clock","id":"call_1"}}"#,
        r#"data: {"type":"content_block_stop","index":1}"#,
        r#"data: {"type":"message_stop"}"#,
    ])).await;
    let claude = AnthropicProvider::new(url, "claude".into(), None);
    for p in [&openai as &dyn LlmProvider, &claude] {
        let chunks = collect(p).await;
        assert!(matches!(
            chunks.as_slice(),
            [Ok(LlmChunk::ToolCall(_)), Ok(LlmChunk::Continuation(_))]
        ));
        assert!(!format!("{chunks:?}").contains("masked-test"));
    }
}

#[tokio::test]
async fn ollama_thinking_is_read_from_show_without_a_completion() {
    let body = r#"{"thinking":{"values":["low","medium","high"],"default":"medium"}}"#;
    let (base,seen)=serve(format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",body.len()
    )).await;
    let caps = mika_providers::catalog::ollama_reasoning(&format!("{base}/v1/"), None, "gpt-oss")
        .await
        .unwrap();
    let raw = seen.await.unwrap();
    assert!(raw.starts_with("POST /api/show "));
    assert_eq!(request_json(&raw), json!({"model":"gpt-oss"}));
    assert_eq!(caps.levels, ["low", "medium", "high"]);
    assert_eq!(caps.default.as_deref(), Some("medium"));
}

#[tokio::test]
async fn openai_streams_text_deltas() {
    let (url, req) = serve(sse_response(&[
        r#"data: {"choices":[{"index":0,"delta":{"role":"assistant","content":""}}]}"#,
        r#"data: {"choices":[{"index":0,"delta":{"content":"При"}}]}"#,
        r#"data: {"choices":[{"index":0,"delta":{"content":"вет"},"finish_reason":"stop"}]}"#,
        "data: [DONE]",
    ]))
    .await;
    let p = OpenAiProvider::new(url, "m".into(), Some(Secret::new("sk-1")));
    let chunks = collect(&p).await;
    assert_eq!(
        chunks,
        vec![
            Ok(LlmChunk::Text("При".into())),
            Ok(LlmChunk::Text("вет".into()))
        ]
    );
    let raw = req.await.unwrap();
    assert!(raw.starts_with("POST /chat/completions"));
    assert!(raw
        .to_ascii_lowercase()
        .contains("authorization: bearer sk-1"));
    assert!(raw.contains("\"stream\":true"));
    // No tracker of paid calls is installed in this test program: nothing is
    // added to the request for the sake of counting.
    assert!(!raw.contains("stream_options"), "{raw}");
}

#[tokio::test]
async fn openai_assembles_tool_call_from_fragments() {
    let (url, _req) = serve(sse_response(&[
        r#"data: {"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"call_9","type":"function","function":{"name":"echo","arguments":""}}]}}]}"#,
        r#"data: {"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"text\":"}}]}}]}"#,
        r#"data: {"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"hi\"}"}}]}}]}"#,
        r#"data: {"choices":[{"index":0,"delta":{},"finish_reason":"tool_calls"}]}"#,
        "data: [DONE]",
    ]))
    .await;
    let p = OpenAiProvider::new(url, "m".into(), None);
    assert_eq!(
        collect(&p).await,
        vec![Ok(LlmChunk::ToolCall(ToolCall {
            id: "call_9".into(),
            name: "echo".into(),
            arguments: json!({"text": "hi"}),
        }))]
    );
}

#[tokio::test]
async fn openai_http_401_is_redacted() {
    let body = r#"{"error":{"message":"Incorrect API key provided: sk-very-secret"}}"#;
    let (url, _req) = serve(format!(
        "HTTP/1.1 401 Unauthorized\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
        body.len()
    ))
    .await;
    let p = OpenAiProvider::new(url, "m".into(), Some(Secret::new("sk-very-secret")));
    let err = match p.stream(request()).await {
        Err(e) => e,
        Ok(_) => panic!("expected error"),
    };
    let text = err.to_string();
    assert!(matches!(err, LlmError::Http { status: 401, .. }));
    assert!(!text.contains("sk-very-secret"), "{text}");
    assert!(text.contains("***"));
}

#[tokio::test]
async fn openai_disconnect_mid_stream_yields_network_error() {
    let resp = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\nconnection: close\r\n\r\n"
        .to_string()
        + "data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"Нача\"}}]}\n\n";
    let (url, _req) = serve(resp).await;
    let p = OpenAiProvider::new(url, "m".into(), None);
    let chunks = collect(&p).await;
    assert_eq!(chunks[0], Ok(LlmChunk::Text("Нача".into())));
    assert!(matches!(chunks.last(), Some(Err(LlmError::Network(_)))));
}

#[tokio::test]
async fn openai_unreachable_server_is_network_error() {
    let p = OpenAiProvider::new("http://127.0.0.1:1".into(), "m".into(), None);
    assert!(matches!(
        p.stream(request()).await,
        Err(LlmError::Network(_))
    ));
}

#[tokio::test]
async fn anthropic_streams_text() {
    let (url, req) = serve(sse_response(&[
        "event: message_start\ndata: {\"type\":\"message_start\",\"message\":{}}",
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}",
        "event: ping\ndata: {\"type\":\"ping\"}",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"Хай\"}}",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":0}",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}",
    ]))
    .await;
    let p = AnthropicProvider::new(url, "claude".into(), Some(Secret::new("ak")));
    assert_eq!(collect(&p).await, vec![Ok(LlmChunk::Text("Хай".into()))]);
    let raw = req.await.unwrap().to_ascii_lowercase();
    assert!(raw.starts_with("post /v1/messages"));
    assert!(raw.contains("x-api-key: ak"));
    assert!(raw.contains("anthropic-version: 2023-06-01"));
}

#[tokio::test]
async fn anthropic_assembles_tool_use() {
    let (url, _req) = serve(sse_response(&[
        "event: content_block_start\ndata: {\"type\":\"content_block_start\",\"index\":1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"toolu_1\",\"name\":\"echo\",\"input\":{}}}",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"{\\\"text\\\": \"}}",
        "event: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"\\\"a\\\"}\"}}",
        "event: content_block_stop\ndata: {\"type\":\"content_block_stop\",\"index\":1}",
        "event: message_stop\ndata: {\"type\":\"message_stop\"}",
    ]))
    .await;
    let p = AnthropicProvider::new(url, "claude".into(), None);
    assert_eq!(
        collect(&p).await,
        vec![Ok(LlmChunk::ToolCall(ToolCall {
            id: "toolu_1".into(),
            name: "echo".into(),
            arguments: json!({"text": "a"}),
        }))]
    );
}

#[tokio::test]
async fn anthropic_error_event_is_reported() {
    let (url, _req) = serve(sse_response(&[
        "event: error\ndata: {\"type\":\"error\",\"error\":{\"type\":\"overloaded_error\",\"message\":\"Overloaded\"}}",
    ]))
    .await;
    let p = AnthropicProvider::new(url, "claude".into(), None);
    assert!(matches!(
        collect(&p).await.last(),
        Some(Err(LlmError::Provider(said))) if said.contains("overloaded_error")
    ));
}
