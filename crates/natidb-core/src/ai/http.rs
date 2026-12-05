//! Shared HTTP plumbing for every provider: one client, error mapping that never echoes
//! credentials, and key redaction.

use std::time::Duration;

use serde_json::Value;

use crate::error::CoreError;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(120);

/// One client for all providers (rustls only), built on first use.
pub(crate) fn build_client() -> reqwest::Client {
    // reqwest is built without a bundled crypto provider (keeps one provider in the binary);
    // installing it twice is harmless, the second call just reports it is already set.
    #[allow(deprecated)]
    // ring has no post-quantum suites; the other providers are not enabled here.
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .user_agent(concat!("NatiDB/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("http client")
}

/// A failed provider call: the HTTP status (when one arrived), the provider's error code
/// (when it sent one) and the error to show.
pub(crate) struct HttpFail {
    pub status: Option<u16>,
    pub code: Option<String>,
    pub error: CoreError,
}

impl From<HttpFail> for CoreError {
    fn from(f: HttpFail) -> Self {
        f.error
    }
}

/// Replaces every occurrence of the key so an error string can never carry it.
pub(crate) fn redact(text: &str, key: Option<&str>) -> String {
    match key.filter(|k| k.len() >= 4) {
        Some(k) => text.replace(k, "***"),
        None => text.to_string(),
    }
}

fn provider_message(body: &Value) -> Option<String> {
    let err = body.get("error")?;
    err.get("message")
        .and_then(Value::as_str)
        .or_else(|| err.as_str())
        .map(str::to_string)
}

/// Sends the request and returns the JSON body of a 2xx answer.
pub(crate) async fn send_json(
    req: reqwest::RequestBuilder,
    key: Option<&str>,
) -> Result<Value, HttpFail> {
    let resp = req.send().await.map_err(|e| HttpFail {
        status: None,
        code: None,
        error: CoreError::Other(redact(
            &format!("Could not reach the provider: {}", e.without_url()),
            key,
        )),
    })?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| HttpFail {
        status: Some(status.as_u16()),
        code: None,
        error: CoreError::Other(redact(
            &format!("The provider's answer was cut off: {}", e.without_url()),
            key,
        )),
    })?;
    let body: Option<Value> = serde_json::from_str(&text).ok();
    if status.is_success() {
        return body.ok_or_else(|| HttpFail {
            status: Some(status.as_u16()),
            code: None,
            error: CoreError::Other("The provider sent an answer that is not JSON".into()),
        });
    }
    let code = body
        .as_ref()
        .and_then(|b| b.get("error"))
        .and_then(|e| e.get("code").or_else(|| e.get("type")))
        .and_then(Value::as_str)
        .map(str::to_string);
    let message = if matches!(status.as_u16(), 401 | 403) {
        format!(
            "Invalid API key: the provider rejected it (HTTP {}). Check the key in Settings > AI.",
            status.as_u16()
        )
    } else {
        let detail = body
            .as_ref()
            .and_then(provider_message)
            .unwrap_or_else(|| text.chars().take(300).collect());
        format!("{} (HTTP {})", redact(detail.trim(), key), status.as_u16())
    };
    Err(HttpFail {
        status: Some(status.as_u16()),
        code,
        error: CoreError::Other(message),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_keys() {
        assert_eq!(
            redact("bad sk-abcdef here", Some("sk-abcdef")),
            "bad *** here"
        );
        assert_eq!(redact("same", None), "same");
    }
}
