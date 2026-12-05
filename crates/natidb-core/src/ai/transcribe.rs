//! Voice notes: multipart upload to an OpenAI-compatible /audio/transcriptions endpoint.

use base64::Engine as _;
use reqwest::multipart::{Form, Part};

use super::http::send_json;
use crate::error::{CoreError, CoreResult};
use crate::model::AiTranscribeRequest;

const MAX_AUDIO_BYTES: usize = 25 * 1024 * 1024;

pub(crate) fn file_name(mime: &str) -> String {
    let m = mime.to_lowercase();
    let ext = if m.contains("webm") {
        "webm"
    } else if m.contains("mp4") || m.contains("m4a") || m.contains("aac") {
        "m4a"
    } else if m.contains("ogg") {
        "ogg"
    } else if m.contains("wav") {
        "wav"
    } else if m.contains("mpeg") || m.contains("mp3") {
        "mp3"
    } else if m.contains("flac") {
        "flac"
    } else {
        "webm"
    };
    format!("voice.{ext}")
}

async fn upload(
    http: &reqwest::Client,
    base: &str,
    key: &str,
    model: &str,
    audio: &[u8],
    req: &AiTranscribeRequest,
) -> Result<String, super::http::HttpFail> {
    let mut part = Part::bytes(audio.to_vec()).file_name(file_name(&req.mime));
    if let Ok(p) = part.mime_str(req.mime.split(';').next().unwrap_or("audio/webm").trim()) {
        part = p;
    } else {
        part = Part::bytes(audio.to_vec()).file_name(file_name(&req.mime));
    }
    let mut form = Form::new()
        .text("model", model.to_string())
        .part("file", part);
    if let Some(l) = req
        .language
        .as_deref()
        .map(str::trim)
        .filter(|l| !l.is_empty())
    {
        form = form.text("language", l.to_string());
    }
    let body = send_json(
        http.post(format!("{base}/audio/transcriptions"))
            .bearer_auth(key)
            .multipart(form),
        Some(key),
    )
    .await?;
    Ok(body
        .get("text")
        .and_then(|t| t.as_str())
        .unwrap_or("")
        .trim()
        .to_string())
}

/// `models` are tried in order; only a 404 model_not_found moves on to the next one.
pub(crate) async fn transcribe(
    http: &reqwest::Client,
    base: &str,
    key: &str,
    models: &[&str],
    req: &AiTranscribeRequest,
) -> CoreResult<String> {
    let audio = base64::engine::general_purpose::STANDARD
        .decode(req.audio_base64.trim())
        .map_err(|_| CoreError::Invalid("the recording is not valid base64 audio".into()))?;
    if audio.is_empty() {
        return Err(CoreError::Invalid("the recording is empty".into()));
    }
    if audio.len() > MAX_AUDIO_BYTES {
        return Err(CoreError::Invalid(
            "the recording is larger than 25 MB".into(),
        ));
    }
    let mut last = None;
    for model in models {
        match upload(http, base, key, model, &audio, req).await {
            Ok(t) => return Ok(t),
            Err(f) if f.status == Some(404) && f.code.as_deref() == Some("model_not_found") => {
                last = Some(f.error)
            }
            Err(f) => return Err(f.error),
        }
    }
    Err(last.unwrap_or_else(|| CoreError::Other("no transcription model available".into())))
}
