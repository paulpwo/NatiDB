//! Raw HTTP conversations with the model: Anthropic Messages and OpenAI-compatible chat
//! completions. Each keeps its own message history and exposes the same two steps: send the
//! history and get the tool calls back, then append the tool results.

use serde_json::{json, Value};

use super::http::{redact, send_json};
use crate::error::{CoreError, CoreResult};

pub(crate) const MAX_TOKENS: u32 = 16000;

/// Models that get the server-side fallback beta.
const FALLBACK_MODELS: [&str; 5] = [
    "claude-opus-5-5",
    "claude-opus-5",
    "claude-sonnet-5-5",
    "claude-fable-5-1",
    "claude-fable-5-2",
];

pub(crate) struct ToolSpec {
    pub name: &'static str,
    pub description: String,
    pub schema: Value,
}

/// One tool call asked by the model; `input` is Err when the arguments were not valid JSON.
pub(crate) struct ToolCall {
    pub id: String,
    pub name: String,
    pub input: Result<Value, String>,
}

pub(crate) struct ToolResult {
    pub id: String,
    pub content: String,
    pub is_error: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Anthropic,
    OpenAi,
}

pub(crate) struct Conversation {
    kind: Kind,
    http: reqwest::Client,
    /// Provider base URL without a trailing slash.
    base: String,
    key: Option<String>,
    model: String,
    tools: Value,
    messages: Vec<Value>,
    system: String,
}

impl Conversation {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        kind: Kind,
        http: reqwest::Client,
        base: String,
        key: Option<String>,
        model: String,
        system: String,
        prompt: &str,
        tools: &[ToolSpec],
    ) -> Self {
        let tools = match kind {
            Kind::Anthropic => tools
                .iter()
                .map(|t| json!({"name": t.name, "description": t.description, "input_schema": t.schema}))
                .collect(),
            Kind::OpenAi => tools
                .iter()
                .map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.schema}}))
                .collect(),
        };
        let mut messages = Vec::new();
        if kind == Kind::OpenAi {
            messages.push(json!({"role": "system", "content": system}));
        }
        messages.push(json!({"role": "user", "content": prompt}));
        Conversation {
            kind,
            http,
            base,
            key,
            model,
            tools: Value::Array(tools),
            messages,
            system,
        }
    }

    pub fn push_user_text(&mut self, text: &str) {
        self.messages.push(json!({"role": "user", "content": text}));
    }

    /// Appends the results of one turn: Anthropic wants a single user message holding every
    /// tool_result, OpenAI one "tool" message per call.
    pub fn push_results(&mut self, results: Vec<ToolResult>) {
        match self.kind {
            Kind::Anthropic => {
                let blocks: Vec<Value> = results
                    .into_iter()
                    .map(|r| {
                        let mut b = json!({"type": "tool_result", "tool_use_id": r.id, "content": r.content});
                        if r.is_error {
                            b["is_error"] = json!(true);
                        }
                        b
                    })
                    .collect();
                self.messages
                    .push(json!({"role": "user", "content": blocks}));
            }
            Kind::OpenAi => {
                for r in results {
                    self.messages
                        .push(json!({"role": "tool", "tool_call_id": r.id, "content": r.content}));
                }
            }
        }
    }

    /// One model turn. An empty list means the model ended without asking for a tool.
    pub async fn step(&mut self) -> CoreResult<Vec<ToolCall>> {
        match self.kind {
            Kind::Anthropic => self.step_anthropic().await,
            Kind::OpenAi => self.step_openai().await,
        }
    }

    async fn step_anthropic(&mut self) -> CoreResult<Vec<ToolCall>> {
        let fallback = FALLBACK_MODELS.contains(&self.model.as_str());
        // No thinking, temperature, top_p or top_k: current models answer 400 to them, and a
        // forced tool_choice is refused too.
        let mut body = json!({
            "model": self.model,
            "max_tokens": MAX_TOKENS,
            "system": self.system,
            "tools": self.tools,
            "tool_choice": {"type": "auto"},
            "messages": self.messages,
        });
        let mut req = self
            .http
            .post(format!("{}/messages", self.base))
            .header("x-api-key", self.key.as_deref().unwrap_or_default())
            .header("anthropic-version", "2023-06-01");
        if fallback {
            req = req.header("anthropic-beta", "server-side-fallback-2026-07-01");
            body["fallbacks"] = json!("default");
        }
        let resp = send_json(req.json(&body), self.key.as_deref()).await?;
        let stop = resp
            .get("stop_reason")
            .and_then(Value::as_str)
            .unwrap_or("");
        if stop == "refusal" {
            let why = resp
                .pointer("/stop_details/explanation")
                .and_then(Value::as_str)
                .unwrap_or("no explanation given");
            return Err(CoreError::Other(format!(
                "The model refused this request: {}",
                redact(why, self.key.as_deref())
            )));
        }
        if stop == "max_tokens" {
            return Err(CoreError::Other(
                "The model ran out of output space before it finished. Try a narrower request."
                    .into(),
            ));
        }
        let content = resp.get("content").cloned().unwrap_or_else(|| json!([]));
        let calls = content
            .as_array()
            .map(|blocks| {
                blocks
                    .iter()
                    .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))
                    .map(|b| ToolCall {
                        id: b["id"].as_str().unwrap_or_default().to_string(),
                        name: b["name"].as_str().unwrap_or_default().to_string(),
                        input: Ok(b.get("input").cloned().unwrap_or_else(|| json!({}))),
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        // Replayed as received: thinking blocks must come back untouched.
        // An empty assistant message is rejected by the API when it is not the last one.
        if content.as_array().is_some_and(|a| !a.is_empty()) {
            self.messages
                .push(json!({"role": "assistant", "content": content}));
        }
        Ok(calls)
    }

    async fn step_openai(&mut self) -> CoreResult<Vec<ToolCall>> {
        let body = json!({
            "model": self.model,
            "tools": self.tools,
            "tool_choice": "auto",
            "messages": self.messages,
        });
        let mut req = self.http.post(format!("{}/chat/completions", self.base));
        if let Some(k) = &self.key {
            req = req.bearer_auth(k);
        }
        let resp = send_json(req.json(&body), self.key.as_deref()).await?;
        let choice = resp
            .pointer("/choices/0")
            .ok_or_else(|| CoreError::Other("The provider answered without a choice".into()))?;
        let msg = choice.get("message").cloned().unwrap_or_else(|| json!({}));
        if let Some(r) = msg
            .get("refusal")
            .and_then(Value::as_str)
            .filter(|r| !r.is_empty())
        {
            return Err(CoreError::Other(format!(
                "The model refused this request: {}",
                redact(r, self.key.as_deref())
            )));
        }
        match choice.get("finish_reason").and_then(Value::as_str) {
            Some("length") => {
                return Err(CoreError::Other(
                    "The model ran out of output space before it finished. Try a narrower request."
                        .into(),
                ))
            }
            Some("content_filter") => {
                return Err(CoreError::Other(
                    "The provider's content filter stopped the answer".into(),
                ))
            }
            _ => {}
        }
        let calls = msg
            .get("tool_calls")
            .and_then(Value::as_array)
            .map(|calls| {
                calls
                    .iter()
                    .map(|c| ToolCall {
                        id: c["id"].as_str().unwrap_or_default().to_string(),
                        name: c
                            .pointer("/function/name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string(),
                        input: serde_json::from_str(
                            c.pointer("/function/arguments")
                                .and_then(Value::as_str)
                                .unwrap_or("{}"),
                        )
                        .map_err(|e| format!("arguments are not valid JSON: {e}")),
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        // Echo the assistant message back, tool_calls included.
        let mut echo = json!({"role": "assistant", "content": msg.get("content").cloned().unwrap_or(Value::Null)});
        if let Some(tc) = msg.get("tool_calls") {
            echo["tool_calls"] = tc.clone();
        }
        self.messages.push(echo);
        Ok(calls)
    }
}
