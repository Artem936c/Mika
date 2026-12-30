//! Stateless Responses API. Output items only live through the current tool loop.
use super::*;
use mika_core::llm::Continuation;
use std::collections::HashSet;

impl OpenAiProvider {
    fn responses_body(&self, req: &LlmRequest) -> Value {
        let mut input = Vec::new();
        for msg in &req.messages {
            match msg.role {
                Role::System => input.push(json!({"role":"system","content":msg.content})),
                Role::User if msg.images.is_empty() => input.push(json!({"role":"user","content":msg.content})),
                Role::User => {
                    let mut content = vec![json!({"type":"input_text","text":msg.content})];
                    for image in &msg.images {
                        content.push(json!({"type":"input_image","image_url":format!("data:image/png;base64,{image}")}));
                    }
                    input.push(json!({"role":"user","content":content}));
                }
                Role::Assistant => {
                    if let Some(items) = msg.continuation.as_ref().and_then(|c| c.for_owner(&self.replay_owner)) {
                        input.extend_from_slice(items);
                        continue;
                    }
                    if !msg.content.is_empty() {
                        input.push(json!({"role":"assistant","content":msg.content}));
                    }
                    for call in &msg.tool_calls {
                        input.push(json!({"type":"function_call","call_id":call.id,"name":call.name,
                            "arguments":call.arguments.to_string()}));
                    }
                }
                Role::Tool => input.push(json!({"type":"function_call_output",
                    "call_id":msg.tool_call_id.as_deref().unwrap_or_default(),"output":msg.content})),
            }
        }
        let mut body = json!({"model":self.model,"input":input,"stream":true,"store":false});
        if let Some(reasoning) = &self.reasoning {
            body["reasoning"] = json!({"effort":reasoning.effort});
        }
        if !req.tools.is_empty() {
            body["include"] = json!(["reasoning.encrypted_content"]);
            body["tools"] = req
                .tools
                .iter()
                .map(|tool| {
                    json!({
                        "type":"function", "name":tool.name, "description":tool.description,
                        "parameters":tool.parameters, "strict":false
                    })
                })
                .collect();
        }
        body
    }

    pub(super) async fn responses_stream(
        &self,
        req: LlmRequest,
        permit: Transfer,
    ) -> Result<LlmStream, LlmError> {
        let mut http = self
            .http
            .post(format!("{}/responses", self.base_url))
            .json(&self.responses_body(&req));
        if let Some(key) = &self.key {
            http = http.bearer_auth(key.expose());
        }
        let kind = request_kind(&req);
        let mut log = RequestLog::new(&self.name, &self.base_url, &self.model, kind, &req);
        let resp = send(&permit, http, self.key.as_ref())
            .await
            .inspect_err(|e| log.failed(e))?;
        log.answered(resp.status().as_u16());
        let mut meter = StreamMeter::new(kind, &self.base_url, &self.model, false);
        let owner = self.replay_owner.clone();
        let mut state = ResponseState::default();
        let key = self.key.clone();
        Ok(sse_stream(
            permit,
            resp,
            self.key.clone(),
            log,
            move |event, out, log| {
                // Never put an event payload (possibly encrypted replay data) in a journal or UI error.
                let v: Value = serde_json::from_str(&event.data)
                    .map_err(|_| LlmError::Protocol("Responses: неверный формат события".into()))?;
                let event_type = v["type"]
                    .as_str()
                    .or(event.event.as_deref())
                    .unwrap_or_default();
                let response = &v["response"];
                match event_type {
                    "response.output_text.delta" | "response.refusal.delta" => {
                        if let Some(t) = v["delta"].as_str().filter(|t| !t.is_empty()) {
                            state.sent_text = true;
                            out.push(LlmChunk::Text(t.to_owned()));
                        }
                    }
                    "response.output_item.done" => {
                        if let Some(i) = v["output_index"].as_u64() {
                            state.items.insert(i, v["item"].clone());
                        }
                    }
                    "response.completed" | "response.failed" | "response.incomplete" | "error" => {
                        if response["usage"].is_object() {
                            meter.openai(&response["usage"]);
                            log.tokens(meter.tokens());
                        }
                        log.stop(response["status"].as_str().unwrap_or(event_type));
                        if event_type != "response.completed" || response["error"].is_object() {
                            let why = response["error"]["message"]
                                .as_str()
                                .or_else(|| response["incomplete_details"]["reason"].as_str())
                                .or_else(|| v["error"]["message"].as_str())
                                .or_else(|| v["message"].as_str())
                                .unwrap_or(event_type);
                            return Err(LlmError::Provider(crate::redact(why, key.as_ref())));
                        }
                        state.finish(response, &owner, out)?;
                        return Ok(Step::Finished);
                    }
                    _ => {}
                }
                Ok(Step::Continue)
            },
        ))
    }
}

#[derive(Default)]
struct ResponseState {
    sent_text: bool,
    items: BTreeMap<u64, Value>,
}

impl ResponseState {
    // Function arguments can be split across the stream. Only completed
    // items count. No executable call leaves this method on a partial failure.
    fn finish(
        &mut self,
        response: &Value,
        owner: &Arc<()>,
        out: &mut Vec<LlmChunk>,
    ) -> Result<(), LlmError> {
        if response["status"]
            .as_str()
            .is_some_and(|s| s != "completed")
        {
            return Err(LlmError::Protocol("Responses: ответ не завершён".into()));
        }
        let items = response["output"]
            .as_array()
            .filter(|list| !list.is_empty())
            .map(|list| list.iter().collect::<Vec<_>>())
            .unwrap_or_else(|| self.items.values().collect());
        let mut calls = HashSet::new();
        let mut replay = Vec::new();
        let mut complete = Vec::new();
        for item in items {
            match item["type"].as_str() {
                Some("reasoning") if item["encrypted_content"].is_string() => {
                    let mut entry = json!({"type":"reasoning","summary":[],"encrypted_content":item["encrypted_content"]});
                    if item["id"].is_string() {
                        entry["id"] = item["id"].clone();
                    }
                    replay.push(entry);
                }
                Some("message") if item["role"] == "assistant" => {
                    let mut content = Vec::new();
                    for part in item["content"].as_array().into_iter().flatten() {
                        let text = match part["type"].as_str() {
                            Some("output_text") => part["text"].as_str(),
                            Some("refusal") => part["refusal"].as_str(),
                            _ => None,
                        };
                        if let Some(text) = text.filter(|s| !s.is_empty()) {
                            if !self.sent_text {
                                complete.push(LlmChunk::Text(text.to_owned()));
                            }
                            content
                                .push(json!({"type":"output_text","text":text,"annotations":[]}));
                        }
                    }
                    if !content.is_empty() {
                        let mut message =
                            json!({"type":"message","role":"assistant","content":content});
                        if matches!(item["phase"].as_str(), Some("commentary" | "final_answer")) {
                            message["phase"] = item["phase"].clone();
                        }
                        if item["id"].is_string() {
                            message["id"] = item["id"].clone();
                        }
                        replay.push(message);
                    }
                }
                Some("function_call") => {
                    let id = item["call_id"].as_str().unwrap_or_default();
                    let name = item["name"].as_str().unwrap_or_default();
                    let args = item["arguments"].as_str().unwrap_or_default();
                    if id.is_empty()
                        || name.is_empty()
                        || !calls.insert(id)
                        || item["status"].as_str().is_some_and(|s| s != "completed")
                    {
                        return Err(LlmError::Protocol(
                            "Responses: неверный вызов функции".into(),
                        ));
                    }
                    let arguments: Value = serde_json::from_str(args).map_err(|_| {
                        LlmError::Protocol("Responses: неполные аргументы функции".into())
                    })?;
                    if !arguments.is_object() {
                        return Err(LlmError::Protocol(
                            "Responses: ожидался объект аргументов".into(),
                        ));
                    }
                    complete.push(LlmChunk::ToolCall(ToolCall {
                        id: id.to_string(),
                        name: name.to_string(),
                        arguments,
                    }));
                    let mut call =
                        json!({"type":"function_call","call_id":id,"name":name,"arguments":args});
                    if item["id"].is_string() {
                        call["id"] = item["id"].clone();
                    }
                    replay.push(call);
                }
                _ => {}
            }
        }
        if !calls.is_empty() {
            if serde_json::to_vec(&replay).map_or(true, |b| b.len() > 4 * 1024 * 1024) {
                return Err(LlmError::Protocol(
                    "Responses: слишком большой контекст функций".into(),
                ));
            }
            complete.push(LlmChunk::Continuation(Continuation::new(owner, replay)));
        }
        if !self.sent_text && complete.is_empty() {
            return Err(LlmError::Protocol("Responses: пустой ответ".into()));
        }
        out.extend(complete);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mika_core::llm::ToolSpec;

    fn provider() -> OpenAiProvider {
        OpenAiProvider::new(
            "https://api.openai.com/v1".into(),
            "gpt-6-luna".into(),
            None,
        )
        .with_reasoning(Some(&ReasoningSetting {
            model: "gpt-6-luna".into(),
            effort: "high".into(),
            api: ReasoningApi::Responses,
        }))
    }

    #[test]
    fn stateless_tool_roundtrip_keeps_encrypted_items_private_and_bound_to_the_provider() {
        let p = provider();
        let mut req = LlmRequest {
            messages: vec![
                ChatMessage::system("sys"),
                ChatMessage::user_with_image("time?", "AQID"),
            ],
            tools: vec![ToolSpec {
                name: "time".into(),
                description: "time".into(),
                parameters: json!({"type":"object"}),
            }],
        };
        let body = p.responses_body(&req);
        assert_eq!(body["store"], false);
        assert_eq!(body["reasoning"]["effort"], "high");
        assert_eq!(
            body["input"][1]["content"][1]["image_url"],
            "data:image/png;base64,AQID"
        );
        assert_eq!(body["tools"][0]["name"], "time");
        assert_eq!(body["tools"][0]["strict"], false);
        assert!(body.get("messages").is_none() && body.get("stream_options").is_none());

        let mut out = Vec::new();
        let mut state = ResponseState::default();
        let completed = json!({"output":[
            {"type":"reasoning","id":"rs_test","encrypted_content":"opaque-test","summary":[]},
            {"type":"message","id":"msg_test","role":"assistant","phase":"commentary","content":[{"type":"output_text","text":"Checking"}]},
            {"type":"function_call","id":"fc_server","call_id":"call_clock","name":"time","arguments":"{}"}
        ]});
        state.finish(&completed, &p.replay_owner, &mut out).unwrap();
        assert_eq!(out[0], LlmChunk::Text("Checking".into()));
        let LlmChunk::ToolCall(call) = &out[1] else {
            panic!("no tool call")
        };
        assert_eq!(call.id, "call_clock");
        let LlmChunk::Continuation(next) = &out[2] else {
            panic!("no replay items")
        };
        let mut answer = ChatMessage::assistant_with_calls("Checking", vec![call.clone()]);
        answer.continuation = Some(next.clone());
        assert!(!serde_json::to_string(&answer)
            .unwrap()
            .contains("opaque-test"));
        assert!(!format!("{answer:?}").contains("opaque-test"));
        req.messages.push(answer);
        req.messages
            .push(ChatMessage::tool_result("call_clock", "12:00"));
        let resumed = p.responses_body(&req);
        assert_eq!(resumed["input"][2]["encrypted_content"], "opaque-test");
        assert_eq!(resumed["input"][3]["phase"], "commentary");
        assert_eq!(resumed["input"][4]["call_id"], "call_clock");
        assert_eq!(
            resumed["input"][5],
            json!({"type":"function_call_output","call_id":"call_clock","output":"12:00"})
        );
        assert!(!provider()
            .responses_body(&req)
            .to_string()
            .contains("opaque-test"));
    }

    #[test]
    fn response_stream_never_dispatches_an_incomplete_or_duplicate_call() {
        let mut state = ResponseState::default();
        let mut out = Vec::new();
        let item = json!({"type":"function_call","name":"clock","call_id":"abc","arguments":"{}"});
        let owner = Arc::new(());
        state.items.insert(0, item.clone());
        let bad = json!({"status":"incomplete","output":[item.clone()]});
        assert!(state.finish(&bad, &owner, &mut out).is_err());
        assert!(out.is_empty());
        state
            .finish(&json!({"output":[item.clone()]}), &owner, &mut out)
            .unwrap();
        assert_eq!(
            out.iter()
                .filter(|c| matches!(c, LlmChunk::ToolCall(_)))
                .count(),
            1
        );
        out.clear();
        assert!(state
            .finish(&json!({"output":[item.clone(),item]}), &owner, &mut out)
            .is_err());
        assert!(out.is_empty());
    }
}
