//! Settings commands: the provider's models and voices to choose from.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use mika_core::config::{
    Config, LlmConfig, ProviderKind, ReasoningSetting, EMBEDDING_SECRET_KEY, IMAGE_SECRET_KEY,
    SPEECH_SECRET_KEY,
};
use mika_core::secrets::Secret;
use mika_providers::catalog::{self, ModelInfo, Purpose};
use mika_providers::reasoning::{self, ReasoningInfo};
use parking_lot::Mutex;

use crate::app::Ctx;

/// A model list is asked again only after this long.
const CACHE_FOR: Duration = Duration::from_secs(600);

#[derive(serde::Serialize)]
pub struct ModelList {
    models: Vec<ModelInfo>,
    /// `₽`, `$` or empty when the provider is not known.
    currency: &'static str,
    /// `false`: the provider gave no abilities, so the whole list is shown.
    filtered: bool,
}

#[derive(serde::Serialize)]
pub struct VoiceList {
    voices: Vec<String>,
    /// `provider`: the provider listed them; `known`: documented for the model family.
    source: &'static str,
}

/// Address and key used for `purpose`: the section's own, or the LLM's.
fn endpoint(
    cfg: &Config,
    ctx: &Ctx,
    purpose: Purpose,
    base_url: Option<String>,
    kind: ProviderKind,
) -> (String, Option<Secret>, bool) {
    let section = match purpose {
        Purpose::Chat | Purpose::Vision => cfg.llm.base_url.clone(),
        Purpose::Image => cfg.image.base_url.clone(),
        Purpose::Embedding => cfg.embedding.base_url.clone(),
        Purpose::Speech | Purpose::Transcription => cfg.voice.speech_base_url.clone(),
    };
    let own = base_url
        .filter(|b| !b.trim().is_empty())
        .or(Some(section).filter(|b| !b.trim().is_empty()));
    let llm_like = matches!(purpose, Purpose::Chat | Purpose::Vision);
    let base = match own {
        Some(b) => b.trim().trim_end_matches('/').to_string(),
        None if llm_like => kind.default_base_url().trim_end_matches('/').to_string(),
        None => cfg.llm.effective_base_url(),
    };
    let own_key = match purpose {
        Purpose::Image => Some(IMAGE_SECRET_KEY),
        Purpose::Embedding => Some(EMBEDDING_SECRET_KEY),
        Purpose::Speech | Purpose::Transcription => Some(SPEECH_SECRET_KEY),
        Purpose::Chat | Purpose::Vision => None,
    };
    let llm_key = kind.secret_key();
    let key = own_key
        .into_iter()
        .chain(std::iter::once(llm_key.as_str()))
        .find_map(|k| ctx.secrets.get(k).ok().flatten().filter(|s| !s.is_empty()));
    let anthropic = llm_like && kind == ProviderKind::Anthropic;
    (base, key, anthropic)
}

/// Model lists by provider address, with the time they were fetched.
type Cache = Mutex<HashMap<String, (Instant, Vec<ModelInfo>)>>;

fn cache() -> &'static Cache {
    static CACHE: std::sync::OnceLock<Cache> = std::sync::OnceLock::new();
    CACHE.get_or_init(Default::default)
}

type EffortCache = Mutex<HashMap<(String, String), (Instant, ReasoningInfo)>>;

fn controls() -> &'static EffortCache {
    static CACHE: std::sync::OnceLock<EffortCache> = std::sync::OnceLock::new();
    CACHE.get_or_init(Default::default)
}

fn model_key(kind: ProviderKind, base: &str) -> String {
    format!("{}:{base}", kind.as_str())
}

fn normalized(kind: ProviderKind, base: &str) -> String {
    let base = base.trim().trim_end_matches('/');
    if base.is_empty() {
        kind.default_base_url().to_owned()
    } else {
        base.to_owned()
    }
}

fn current_options(
    config: &LlmConfig,
    kind: ProviderKind,
    base: &str,
    model: &str,
) -> ReasoningInfo {
    let key = model_key(kind, base);
    let item = controls()
        .lock()
        .get(&(key.clone(), model.to_string()))
        .filter(|(at, _)| at.elapsed() < CACHE_FOR)
        .map(|(_, info)| info.clone())
        .or_else(|| {
            cache()
                .lock()
                .get(&key)
                .filter(|(at, _)| at.elapsed() < CACHE_FOR)
                .and_then(|(_, models)| {
                    models
                        .iter()
                        .find(|m| m.id == model)
                        .map(|m| m.reasoning.clone())
                })
        });
    let info = reasoning::resolve(kind, base, model, item);
    if info.supported.is_none()
        && config.kind == kind
        && config.effective_base_url() == base
        && config.model == model
    {
        if let Some(saved) = config.active_reasoning() {
            return ReasoningInfo::saved(saved);
        }
    }
    info
}

pub(crate) fn selected_effort(
    config: &LlmConfig,
    kind: ProviderKind,
    base: &str,
    model: &str,
    effort: Option<String>,
) -> Result<Option<ReasoningSetting>, String> {
    let Some(effort) = effort.filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    let info = current_options(config, kind, &normalized(kind, base), model.trim());
    info.setting(model, &effort).map(Some).ok_or_else(|| {
        "Выбранный уровень рассуждения недоступен. Обновите сведения о модели.".to_owned()
    })
}

/// No network on typing. A manual refresh reads metadata only. Never send
/// the saved key to a different URL supplied by the settings form.
#[tauri::command]
pub async fn model_reasoning(
    ctx: tauri::State<'_, Arc<Ctx>>,
    kind: ProviderKind,
    base_url: String,
    model: String,
    refresh: bool,
    api_key: Option<String>,
) -> Result<ReasoningInfo, String> {
    let config = ctx.config.lock().llm.clone();
    let model = model.trim();
    let base = normalized(kind, &base_url);
    if model.is_empty() {
        return Ok(ReasoningInfo::default());
    }
    if !refresh {
        return Ok(current_options(&config, kind, &base, model));
    }
    let key = match api_key.filter(|k| !k.trim().is_empty()) {
        Some(key) => Some(Secret::new(key.trim())),
        None if kind == config.kind && config.effective_base_url() == base => ctx
            .secrets
            .get(&kind.secret_key())
            .map_err(|e| e.to_string())?,
        None => None,
    };
    let id = model_key(kind, &base);
    let info = if kind == ProviderKind::Ollama {
        catalog::ollama_reasoning(&base, key.as_ref(), model).await?
    } else {
        let models =
            catalog::fetch_models(&base, key.as_ref(), kind == ProviderKind::Anthropic).await?;
        let info = models
            .iter()
            .find(|m| m.id == model)
            .map(|m| m.reasoning.clone());
        cache().lock().insert(id.clone(), (Instant::now(), models));
        info.ok_or_else(|| "Модель не найдена в каталоге провайдера.".to_owned())?
    };
    controls()
        .lock()
        .insert((id, model.to_owned()), (Instant::now(), info.clone()));
    Ok(reasoning::resolve(kind, &base, model, Some(info)))
}

/// Models of the provider that suit `purpose` (`chat`, `vision`, `image`,
/// `embedding`, `tts`, `stt`). `base_url` and `kind` come from the form being
/// edited, so the list follows unsaved changes; the stored key is used.
#[tauri::command]
pub async fn list_models(
    ctx: tauri::State<'_, Arc<Ctx>>,
    purpose: String,
    base_url: Option<String>,
    kind: Option<String>,
) -> Result<ModelList, String> {
    let purpose = Purpose::parse(&purpose).ok_or("неизвестное назначение модели")?;
    let cfg = ctx.config.lock().clone();
    let kind = kind
        .and_then(|k| serde_json::from_value::<ProviderKind>(serde_json::Value::String(k)).ok())
        .unwrap_or(cfg.llm.kind);
    let (base, key, anthropic) = if purpose == Purpose::Chat {
        let base = normalized(kind, base_url.as_deref().unwrap_or_default());
        let key = if cfg.llm.kind == kind && cfg.llm.effective_base_url() == base {
            ctx.secrets
                .get(&kind.secret_key())
                .map_err(|e| e.to_string())?
        } else {
            None
        };
        (base, key, kind == ProviderKind::Anthropic)
    } else {
        endpoint(&cfg, &ctx, purpose, base_url, kind)
    };
    let id = model_key(kind, &base);
    let cached = cache()
        .lock()
        .get(&id)
        .filter(|(at, _)| at.elapsed() < CACHE_FOR)
        .map(|(_, list)| list.clone());
    let mut all = match cached {
        Some(list) => list,
        None => {
            let list = catalog::fetch_models(&base, key.as_ref(), anthropic).await?;
            cache().lock().insert(id, (Instant::now(), list.clone()));
            list
        }
    };
    if purpose == Purpose::Chat {
        for m in &mut all {
            m.reasoning =
                reasoning::resolve(kind, &base, &m.id, Some(std::mem::take(&mut m.reasoning)));
        }
    }
    let fit: Vec<ModelInfo> = all
        .iter()
        .filter(|m| catalog::fits(m, purpose))
        .cloned()
        .collect();
    let filtered = !fit.is_empty();
    Ok(ModelList {
        models: if filtered { fit } else { all },
        currency: catalog::currency(&base),
        filtered,
    })
}

/// Voices for a speech model: the provider's list when it has one, else the
/// voices documented for the model family.
#[tauri::command]
pub async fn list_voices(
    ctx: tauri::State<'_, Arc<Ctx>>,
    model: String,
    base_url: Option<String>,
) -> Result<VoiceList, String> {
    let cfg = ctx.config.lock().clone();
    let (base, key, _) = endpoint(&cfg, &ctx, Purpose::Speech, base_url, cfg.llm.kind);
    let voices = catalog::fetch_voices(&base, key.as_ref(), model.trim()).await;
    if !voices.is_empty() {
        return Ok(VoiceList {
            voices,
            source: "provider",
        });
    }
    Ok(match catalog::known_voices(&model) {
        Some(list) => VoiceList {
            voices: list.iter().map(|v| v.to_string()).collect(),
            source: "known",
        },
        None => VoiceList {
            voices: Vec::new(),
            source: "none",
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mika_core::config::ReasoningApi;

    #[test]
    fn level_is_verified_for_the_exact_service_and_model_before_saving() {
        let cfg = LlmConfig::default();
        let select = |kind, base, name, effort: &str| {
            selected_effort(&cfg, kind, base, name, Some(effort.into()))
        };
        let luna = select(ProviderKind::Openai, "", "gpt-6-luna", "max")
            .unwrap()
            .unwrap();
        assert_eq!(luna.api, ReasoningApi::Responses);
        assert!(select(ProviderKind::Openai, "", "gpt-6.3-astra", "none").is_err());
        assert!(select(ProviderKind::Openai, "", "gpt-4o-mini", "high").is_err());
        assert!(select(ProviderKind::Ollama, "", "gpt-6-luna", "high").is_err());
        let base = "https://test-catalog.invalid/v1";
        assert!(select(ProviderKind::Openai, base, "gpt-6-luna", "max").is_err());
        let id = model_key(ProviderKind::Openai, base);
        let models = catalog::parse_models(&serde_json::json!({"data":[{"id":"other","reasoning":{
            "supported_efforts":["medium","high"], "mandatory":true
        }}]}));
        cache().lock().insert(id.clone(), (Instant::now(), models));
        assert!(select(ProviderKind::Openai, base, "other", "low").is_err());
        assert_eq!(
            select(ProviderKind::Openai, base, "other", "medium")
                .unwrap()
                .unwrap()
                .api,
            ReasoningApi::Router
        );
        assert!(select(ProviderKind::Anthropic, base, "other", "medium").is_err());
        cache().lock().remove(&id);
        assert!(select(ProviderKind::Openai, base, "other", "medium").is_err());
    }
}
