//! AI query assistant: provider clients, the agent loop with metadata tools, the read-only gate
//! and voice transcription. The agent has no execute tool; nothing it produces is ever run.

mod agent;
mod format;
mod http;
mod models;
mod providers;
mod tools;
mod transcribe;
mod validate;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use tokio::sync::Notify;

use self::providers::{Conversation, Kind};
use crate::error::{CoreError, CoreResult};
use crate::model::{
    AiConfig, AiGenerateRequest, AiKeyName, AiKeyPresence, AiProgress, AiProvider, AiResult,
    AiTestResult, AiTranscribeRequest, TranscriptionProvider,
};
use crate::Core;

/// Removes a request's cancel entry on every exit path.
struct CancelEntry<'a> {
    cancels: &'a Mutex<HashMap<String, Arc<Notify>>>,
    id: String,
}

impl Drop for CancelEntry<'_> {
    fn drop(&mut self) {
        if let Ok(mut map) = self.cancels.lock() {
            map.remove(&self.id);
        }
    }
}

pub const DEFAULT_ANTHROPIC_MODEL: &str = "claude-opus-5-5";
const MODEL_HINT: &str = "No model is set. Choose a model in Settings > AI";

/// Base URLs of every remote service; tests point them at a local mock.
#[derive(Debug, Clone)]
pub struct AiEndpoints {
    pub anthropic: String,
    pub openai: String,
    pub xai: String,
    pub openai_audio: String,
    pub groq_audio: String,
}

impl Default for AiEndpoints {
    fn default() -> Self {
        AiEndpoints {
            anthropic: "https://api.anthropic.com/v1".into(),
            openai: "https://api.openai.com/v1".into(),
            xai: "https://api.x.ai/v1".into(),
            openai_audio: "https://api.openai.com/v1".into(),
            groq_audio: "https://api.groq.com/openai/v1".into(),
        }
    }
}

impl AiEndpoints {
    /// Every service under `<base>/v1` (for a mock server).
    pub fn all_under(base: &str) -> Self {
        let v1 = format!("{}/v1", base.trim_end_matches('/'));
        AiEndpoints {
            anthropic: v1.clone(),
            openai: v1.clone(),
            xai: v1.clone(),
            openai_audio: v1.clone(),
            groq_audio: v1,
        }
    }
}

/// State of the assistant: endpoints, the shared HTTP client and the cancel registry.
#[derive(Default)]
pub struct AiService {
    pub endpoints: AiEndpoints,
    client: OnceLock<reqwest::Client>,
    cancels: Mutex<HashMap<String, Arc<Notify>>>,
}

impl AiService {
    fn http(&self) -> reqwest::Client {
        self.client.get_or_init(http::build_client).clone()
    }
}

struct Resolved {
    kind: Kind,
    base: String,
    model: String,
    key: Option<String>,
}

fn provider_label(p: AiProvider) -> &'static str {
    match p {
        AiProvider::Anthropic => "Anthropic",
        AiProvider::Openai => "OpenAI",
        AiProvider::Xai => "xAI",
        AiProvider::Compatible => "OpenAI-compatible",
    }
}

impl Core {
    pub async fn ai_key_presence(&self) -> CoreResult<AiKeyPresence> {
        self.secrets.run(|s| s.ai_presence()).await
    }

    /// None or "" deletes the key. Values are never returned.
    pub async fn ai_set_key(&self, name: AiKeyName, value: Option<String>) -> CoreResult<()> {
        self.secrets
            .run(move |s| s.ai_apply(name, value.as_deref()))
            .await
    }

    async fn ai_resolve(&self, config: &AiConfig) -> CoreResult<Resolved> {
        let (key_name, base) = match config.provider {
            AiProvider::Anthropic => (AiKeyName::Anthropic, self.ai.endpoints.anthropic.clone()),
            AiProvider::Openai => (AiKeyName::Openai, self.ai.endpoints.openai.clone()),
            AiProvider::Xai => (AiKeyName::Xai, self.ai.endpoints.xai.clone()),
            AiProvider::Compatible => {
                let url = config
                    .base_url
                    .as_deref()
                    .unwrap_or("")
                    .trim()
                    .trim_end_matches('/');
                if !(url.starts_with("http://") || url.starts_with("https://")) {
                    return Err(CoreError::Other(
                        "Set a base URL (http:// or https://) for the OpenAI-compatible provider in Settings > AI".into(),
                    ));
                }
                (AiKeyName::Compatible, url.to_string())
            }
        };
        let key = self.secrets.run(move |s| s.ai_key(key_name)).await?;
        if key.is_none() && config.provider != AiProvider::Compatible {
            return Err(CoreError::Other(format!(
                "Add your {} API key in Settings > AI",
                provider_label(config.provider)
            )));
        }
        Ok(Resolved {
            kind: if config.provider == AiProvider::Anthropic {
                Kind::Anthropic
            } else {
                Kind::OpenAi
            },
            base: base.trim_end_matches('/').to_string(),
            model: config.model.trim().to_string(),
            key,
        })
    }

    pub async fn ai_list_models(&self, config: AiConfig) -> CoreResult<Vec<String>> {
        let r = self.ai_resolve(&config).await?;
        models::list(&self.ai.http(), r.kind, &r.base, r.key.as_deref()).await
    }

    /// Lists the models with the key; never fails, the outcome is in the result.
    pub async fn ai_test(&self, config: AiConfig) -> CoreResult<AiTestResult> {
        let outcome = async {
            let r = self.ai_resolve(&config).await?;
            let ids = models::list(&self.ai.http(), r.kind, &r.base, r.key.as_deref()).await?;
            Ok::<_, CoreError>((r, ids))
        }
        .await;
        Ok(match outcome {
            Err(e) => AiTestResult {
                ok: false,
                message: e.to_string(),
            },
            Ok((r, ids)) => {
                let model = if r.model.is_empty() && r.kind == Kind::Anthropic {
                    DEFAULT_ANTHROPIC_MODEL.to_string()
                } else {
                    r.model
                };
                if model.is_empty() {
                    AiTestResult {
                        ok: true,
                        message: format!(
                            "Key is valid. {} models available; choose one.",
                            ids.len()
                        ),
                    }
                } else if ids.is_empty() || ids.contains(&model) {
                    AiTestResult {
                        ok: true,
                        message: format!("Key is valid. Model {model} is available."),
                    }
                } else {
                    AiTestResult {
                        ok: false,
                        message: format!(
                            "Key is valid, but model {model} is not in the provider's list."
                        ),
                    }
                }
            }
        })
    }

    /// Cancels a running `ai_generate`; its call rejects with code `cancelled`.
    pub fn ai_cancel(&self, request_id: &str) {
        if let Some(n) = self.ai.cancels.lock().expect("ai cancels").get(request_id) {
            n.notify_one();
        }
    }

    pub async fn ai_generate(
        &self,
        request: AiGenerateRequest,
        progress: impl Fn(AiProgress) + Send + Sync,
    ) -> CoreResult<AiResult> {
        if request.prompt.trim().is_empty() {
            return Err(CoreError::Invalid("write what you need first".into()));
        }
        // Registered before anything slow (the keychain read can wait on a prompt), so a cancel
        // is never lost: notify_one keeps a permit for the select below.
        let cancel = Arc::new(Notify::new());
        self.ai
            .cancels
            .lock()
            .expect("ai cancels")
            .insert(request.request_id.clone(), cancel.clone());
        let _entry = CancelEntry {
            cancels: &self.ai.cancels,
            id: request.request_id.clone(),
        };
        let work = async {
            let client = self.sessions.sql(&request.session_id)?;
            let r = self.ai_resolve(&request.config).await?;
            let model = match (r.model.is_empty(), r.kind) {
                (false, _) => r.model.clone(),
                (true, Kind::Anthropic) => DEFAULT_ANTHROPIC_MODEL.to_string(),
                (true, Kind::OpenAi) => return Err(CoreError::Other(MODEL_HINT.into())),
            };
            let convo = Conversation::new(
                r.kind,
                self.ai.http(),
                r.base,
                r.key,
                model,
                agent::system_prompt(client.engine, request.database.as_deref()),
                &request.prompt,
                &tools::specs(request.allow_samples),
            );
            agent::run(client, &request, convo, &progress).await
        };
        tokio::select! {
            r = work => r,
            _ = cancel.notified() => Err(CoreError::Cancelled),
        }
    }

    pub async fn ai_transcribe(&self, request: AiTranscribeRequest) -> CoreResult<String> {
        let (name, label, base, models): (AiKeyName, &str, String, &[&str]) = match request.provider
        {
            TranscriptionProvider::Openai => (
                AiKeyName::Openai,
                "OpenAI",
                self.ai.endpoints.openai_audio.clone(),
                &["gpt-4o-mini-transcribe", "whisper-1"],
            ),
            TranscriptionProvider::Groq => (
                AiKeyName::Groq,
                "Groq",
                self.ai.endpoints.groq_audio.clone(),
                &["whisper-large-v3-turbo"],
            ),
        };
        let key = self
            .secrets
            .run(move |s| s.ai_key(name))
            .await?
            .ok_or_else(|| {
                CoreError::Other(format!(
                    "Add your {label} API key in Settings > AI to transcribe voice notes"
                ))
            })?;
        transcribe::transcribe(
            &self.ai.http(),
            base.trim_end_matches('/'),
            &key,
            models,
            &request,
        )
        .await
    }
}
