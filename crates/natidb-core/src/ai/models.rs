//! Model listing and the "Test key" check.

use serde_json::Value;

use super::http::send_json;
use super::providers::Kind;
use crate::error::CoreResult;

const MAX_PAGES: usize = 3;

/// Sorted model ids the key can use.
pub(crate) async fn list(
    http: &reqwest::Client,
    kind: Kind,
    base: &str,
    key: Option<&str>,
) -> CoreResult<Vec<String>> {
    let mut ids: Vec<String> = Vec::new();
    match kind {
        Kind::Anthropic => {
            let mut after: Option<String> = None;
            for _ in 0..MAX_PAGES {
                let mut url = format!("{base}/models?limit=100");
                if let Some(a) = &after {
                    // Ids are opaque tokens; keep only URL-safe characters.
                    let safe: String = a
                        .chars()
                        .filter(|c| c.is_ascii_alphanumeric() || "-_".contains(*c))
                        .collect();
                    url.push_str(&format!("&after_id={safe}"));
                }
                let req = http
                    .get(url)
                    .header("x-api-key", key.unwrap_or_default())
                    .header("anthropic-version", "2023-06-01");
                let body = send_json(req, key).await?;
                collect_ids(&body, &mut ids);
                let more = body
                    .get("has_more")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                after = body
                    .get("last_id")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                if !more || after.is_none() {
                    break;
                }
            }
        }
        Kind::OpenAi => {
            let mut req = http.get(format!("{base}/models"));
            if let Some(k) = key {
                req = req.bearer_auth(k);
            }
            collect_ids(&send_json(req, key).await?, &mut ids);
        }
    }
    ids.sort();
    ids.dedup();
    Ok(ids)
}

fn collect_ids(body: &Value, out: &mut Vec<String>) {
    if let Some(items) = body.get("data").and_then(Value::as_array) {
        out.extend(
            items
                .iter()
                .filter_map(|m| m.get("id").and_then(Value::as_str).map(str::to_string)),
        );
    }
}
