//! Keep the decision next to the actual outbound request. Never derive
//! authority from having a key, a provider name or an action permission.
use mika_core::disclosure::{Category, Disclosure, Need, Source, Ticket};
use mika_core::llm::{LlmRequest, Role};
use std::future::Future;
use std::net::IpAddr;

pub(crate) struct Transfer(Option<Ticket>);

fn destination(endpoint: &str, service: &str) -> Result<Option<String>, String> {
    let invalid = "Проверь адрес модели. Нужен HTTP или HTTPS без логина и пароля.";
    let url = reqwest::Url::parse(endpoint).map_err(|_| invalid)?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(invalid.into());
    }
    let host = url.host_str().ok_or(invalid)?;
    if host == "localhost"
        || host
            .trim_matches(['[', ']'])
            .parse::<IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
    {
        return Ok(None);
    }
    let label = format!("{} · {}", service, url.origin().ascii_serialization());
    // A cropped host is not an adequate description of the destination.
    if label.chars().count() > 140 {
        return Err("Слишком длинное имя сервера модели".into());
    }
    Ok(Some(label))
}

pub(crate) fn is_remote(url: &str) -> bool {
    !matches!(destination(url, ""), Ok(None))
}

pub(crate) fn chat_routes(
    config: &mika_core::config::Config,
) -> Option<mika_core::disclosure::ChatRoutes> {
    use mika_core::config::TtsEngine;
    let base = config.llm.effective_base_url();
    let chat = destination(&base, config.llm.kind.as_str()).ok()??;
    let voice = &config.voice;
    let speech = if voice.speak_replies
        && voice.tts == TtsEngine::Provider
        && !voice.tts_model.trim().is_empty()
    {
        let own = voice.speech_base_url.trim().trim_end_matches('/');
        destination(if own.is_empty() { &base } else { own }, "Синтез речи")
            .ok()
            .flatten()
    } else {
        None
    };
    Some(mika_core::disclosure::ChatRoutes { chat, speech })
}

impl Transfer {
    pub(crate) async fn authorize(
        access: &Disclosure,
        endpoint: &str,
        service: &str,
        needs: Vec<Need>,
    ) -> Result<Self, String> {
        let Some(provider) = destination(endpoint, service)? else {
            return Ok(Self(None));
        };
        let ticket = access.authorize(&provider, needs).await?;
        Ok(Self(Some(ticket)))
    }

    pub(crate) async fn receive<T>(
        &self,
        work: impl Future<Output = Option<T>>,
    ) -> Result<Option<T>, String> {
        match &self.0 {
            Some(ticket) => ticket.receive(work).await,
            None => Ok(work.await),
        }
    }

    pub(crate) async fn guard<T>(&self, work: impl Future<Output = T>) -> Result<T, String> {
        match &self.0 {
            Some(ticket) => ticket.guard(work).await,
            None => Ok(work.await),
        }
    }
}

/// Every untagged message is conversational text except untrusted legacy
/// tool output. An image cannot piggyback on an existing text permission.
pub(crate) fn model_needs(req: &LlmRequest) -> Vec<Need> {
    let mut needs = Vec::new();
    let mut push = |n| {
        if !needs.contains(&n) {
            needs.push(n)
        }
    };
    for m in &req.messages {
        if !m.needs.iter().any(|n| n.kind == Category::Text) {
            let source = if m.role == Role::Tool {
                Source::Tool("результат инструмента".into())
            } else {
                Source::Conversation
            };
            push(Need::text(source));
        }
        for need in &m.needs {
            push(need.clone());
        }
        if m.images.len() > m.needs.iter().filter(|n| n.kind == Category::Image).count() {
            push(Need::image(Source::Screen));
        }
    }
    for entry in mika_core::disclosure::source_needs(Category::Text, Source::Conversation) {
        if entry.source != Source::Conversation {
            push(entry);
        }
    }
    needs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_configured_remote_speech_is_offered_with_the_chat() {
        use mika_core::config::{Config, TtsEngine};
        let mut c = Config::default();
        c.llm.base_url = "https://chat.example/v1".into();
        c.voice.tts = TtsEngine::Provider;
        c.voice.speak_replies = true;
        c.voice.tts_model = "voice-model".into();
        c.voice.speech_base_url = "https://other.example/api/token/private".into();
        let r = chat_routes(&c).unwrap();
        assert_eq!(r.chat, "openai · https://chat.example");
        assert_eq!(
            r.speech.as_deref(),
            Some("Синтез речи · https://other.example")
        );
        c.voice.speech_base_url.clear();
        assert_eq!(
            chat_routes(&c).unwrap().speech.unwrap(),
            "Синтез речи · https://chat.example"
        );
        c.voice.speak_replies = false;
        assert!(chat_routes(&c).unwrap().speech.is_none());
        c.voice.speak_replies = true;
        c.voice.speech_base_url = "http://localhost:8000/v1".into();
        assert!(chat_routes(&c).unwrap().speech.is_none());
        c.llm.base_url = "http://127.0.0.1:11434/v1".into();
        assert!(chat_routes(&c).is_none());
    }
    #[test]
    fn local_means_literal_loopback_and_remote_labels_do_not_disclose_secrets() {
        for url in [
            "http://localhost:2244/v1",
            "http://127.0.0.1",
            "http://[::1]:2001/v1",
        ] {
            assert_eq!(destination(url, "a"), Ok(None));
        }
        for url in [
            "https://localhost.example.org",
            "http://127.0.0.1.test",
            "https://192.168.1.2",
            "http://[::2]",
        ] {
            assert!(destination(url, "a").unwrap().is_some());
        }
        for url in [
            "file:///tmp/local",
            "https://localhost:abc@other.example",
            "http:?!",
        ] {
            assert!(destination(url, "a").is_err());
        }
        assert_eq!(
            destination("https://M.Example:8244/secret/token?key=hidden", "a")
                .unwrap()
                .unwrap(),
            "a · https://m.example:8244"
        );
    }
}
