//! 小工具：取字段、拼错误、脱敏、错误分类。零 unwrap / expect / panic。
//!
//! 蚂蚁数科 MaaS 的错误体有两种形态：OpenAI 风格 `{ error: { message, type, code } }`
//! 与 Anthropic 风格 `{ type: "error", error: { type, message } }`。解析时两者都认。

use agent2api_wasm_sdk::{json, Error, Value};

pub fn text(value: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| {
            value[*key]
                .as_str()
                .map(str::trim)
                .filter(|text| !text.is_empty())
        })
        .unwrap_or("")
        .to_string()
}

pub fn tail(text: &str, count: usize) -> String {
    text.chars()
        .rev()
        .take(count)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect()
}

/// 数字：JSON 数值或数值字符串；只认有限、非负、量级正常的读数。
pub fn number(value: &Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| {
            value
                .as_str()
                .and_then(|raw| raw.trim().parse::<f64>().ok())
        })
        .filter(|value| value.is_finite() && *value >= 0.0 && *value <= 1e15)
}

fn detail(body: &Value) -> String {
    for candidate in [
        &body["error"]["message"],
        &body["message"],
        &body["msg"],
        &body["error"],
        &body["error_desc"],
        &body["errorMsg"],
    ] {
        if let Some(text) = candidate
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            return text.to_string();
        }
    }
    String::new()
}

/// 上游业务码：OpenAI 风格优先 `error.code`，Anthropic 风格只有 `error.type`；顶层 `code` 兜底。
fn error_code(body: &Value) -> String {
    body["error"]["code"]
        .as_str()
        .or_else(|| body["error"]["type"].as_str())
        .or_else(|| body["code"].as_str())
        .unwrap_or("")
        .trim()
        .to_string()
}

pub fn http_error(status: u16, body: &Value) -> Error {
    let message = detail(body);
    let message = if message.is_empty() {
        format!("蚂蚁数科 MaaS 接口 HTTP {status}")
    } else {
        message.chars().take(300).collect()
    };
    let code = error_code(body);
    let mut error = Error::http(status, message);
    if !code.is_empty() {
        error.code = Some(code);
    }
    error.upstream_code = body["error"]["code"]
        .as_i64()
        .or_else(|| body["code"].as_i64())
        .or_else(|| {
            body["error"]["code"]
                .as_str()
                .and_then(|raw| raw.trim().parse::<i64>().ok())
        });
    error
}

pub fn redact_text(text: &str, secrets: &[&str]) -> String {
    let mut output = text.to_string();
    for secret in secrets.iter().filter(|secret| secret.len() >= 8) {
        output = output.replace(secret, "[redacted]");
    }
    output.chars().take(4096).collect()
}

pub fn redact(error: &mut Error, secrets: &[&str]) {
    error.message = redact_text(&error.message, secrets);
}

/// 宿主侧失败（沙箱、取消、超时、账号变更）：不是上游的回答，原样上抛，不吞。
pub fn host_failure(error: &Error) -> bool {
    matches!(
        error.code.as_deref(),
        Some(
            "forbidden"
                | "aborted"
                | "ABORT_ERR"
                | "cancelled"
                | "timeout"
                | "plugin_unavailable"
                | "plugin_resource_limit"
                | "plugin_protocol_error"
                | "account_changed"
        )
    ) || error.status == Some(499)
}

/// 流式响应 HTTP 200 但帧里带 error：按文本归类出对外的 HTTP 状态。
pub fn stream_status(value: &Value) -> u16 {
    let haystack = format!(
        "{} {} {}",
        value["error"]["code"].as_str().unwrap_or(""),
        value["error"]["type"].as_str().unwrap_or(""),
        value["error"]["message"].as_str().unwrap_or("")
    )
    .to_ascii_lowercase();
    if let Some(code) = value["error"]["code"]
        .as_i64()
        .filter(|code| matches!(code, 400..=599))
    {
        return code as u16;
    }
    if is_quota(&haystack) {
        return 402;
    }
    if is_rate_limit(&haystack) {
        return 429;
    }
    if is_auth(&haystack) {
        return 401;
    }
    502
}

fn is_quota(haystack: &str) -> bool {
    ["insufficient", "quota", "balance", "credit"]
        .iter()
        .any(|word| haystack.contains(word))
}

fn is_rate_limit(haystack: &str) -> bool {
    [
        "rate limit",
        "rate_limit",
        "ratelimit",
        "too many requests",
        "tpm",
        "rpm",
    ]
    .iter()
    .any(|word| haystack.contains(word))
}

fn is_auth(haystack: &str) -> bool {
    [
        "api key",
        "api_key",
        "apikey",
        "unauthor",
        "forbidden",
        "permission",
        "auth",
    ]
    .iter()
    .any(|word| haystack.contains(word))
}

/// 宿主 classify RPC：kind 取宿主封闭集合（与 longcat 插件一致）。
pub fn classify(status: u16, body: &Value) -> Value {
    let haystack = format!("{} {}", detail(body), error_code(body)).to_ascii_lowercase();
    let quota = status == 402 || is_quota(&haystack);
    let (kind, retryable) = if quota {
        ("quota", false)
    } else if status == 429 || (status == 200 && is_rate_limit(&haystack)) {
        ("rate_limit", true)
    } else if status == 401 || status == 403 || (status == 200 && is_auth(&haystack)) {
        ("auth", false)
    } else if status >= 500 || status == 408 {
        ("transient", true)
    } else {
        ("upstream", false)
    };
    json!({ "kind": kind, "status": status, "retryable": retryable })
}

pub fn error_event(error: &Error) -> Value {
    json!({ "error": { "message": error.message, "status": error.status.unwrap_or(502), "type": "upstream_error",
        "code": error.code, "upstreamCode": error.upstream_code } })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn classify_openai_style_errors() {
        assert_eq!(
            classify(
                401,
                &json!({ "error": { "message": "Invalid API key", "type": "invalid_request_error", "code": "invalid_api_key" } })
            )["kind"],
            "auth"
        );
        assert_eq!(
            classify(
                403,
                &json!({ "error": { "type": "invalid_request_error", "code": "api_key_not_available" } })
            )["kind"],
            "auth"
        );
        assert_eq!(
            classify(
                429,
                &json!({ "error": { "message": "rate limit exceeded", "type": "rate_limit" } })
            )["kind"],
            "rate_limit"
        );
        assert_eq!(
            classify(429, &json!({ "error": { "message": "slow down" } }))["retryable"],
            true
        );
        assert_eq!(
            classify(
                400,
                &json!({ "error": { "message": "bad param", "code": "invalid_request_error" } })
            )["kind"],
            "upstream"
        );
        assert_eq!(
            classify(
                500,
                &json!({ "error": { "message": "Internal server error", "code": "internal_error" } })
            )["kind"],
            "transient"
        );
        assert_eq!(classify(402, &json!({}))["kind"], "quota");
    }

    #[test]
    fn classify_anthropic_style_errors() {
        assert_eq!(
            classify(
                401,
                &json!({ "type": "error", "error": { "type": "authentication_error", "message": "Invalid API key" } })
            )["kind"],
            "auth"
        );
        assert_eq!(
            classify(
                403,
                &json!({ "type": "error", "error": { "type": "permission_error", "message": "disabled" } })
            )["kind"],
            "auth"
        );
        assert_eq!(
            classify(
                500,
                &json!({ "type": "error", "error": { "type": "api_error", "message": "boom" } })
            )["kind"],
            "transient"
        );
        // Anthropic 风格的 429 若文案含 rate limit，也应判限流。
        assert_eq!(
            classify(
                429,
                &json!({ "type": "error", "error": { "type": "rate_limit_error", "message": "Too many requests" } })
            )["kind"],
            "rate_limit"
        );
    }

    #[test]
    fn http_error_keeps_upstream_code() {
        let error = http_error(
            403,
            &json!({ "error": { "message": "Key disabled", "type": "invalid_request_error", "code": "api_key_not_available" } }),
        );
        assert_eq!(error.status, Some(403));
        assert_eq!(error.code.as_deref(), Some("api_key_not_available"));
        assert_eq!(error.message, "Key disabled");
    }

    #[test]
    fn stream_status_maps_error_frames() {
        assert_eq!(
            stream_status(
                &json!({ "error": { "type": "invalid_request_error", "code": "invalid_api_key", "message": "Invalid API key" } })
            ),
            401
        );
        assert_eq!(
            stream_status(
                &json!({ "error": { "type": "rate_limit_error", "message": "Too many requests" } })
            ),
            429
        );
        assert_eq!(
            stream_status(&json!({ "error": { "message": "insufficient credits" } })),
            402
        );
        assert_eq!(
            stream_status(&json!({ "error": { "code": 503, "message": "upstream down" } })),
            503
        );
        assert_eq!(
            stream_status(&json!({ "error": { "message": "weird" } })),
            502
        );
    }

    #[test]
    fn redact_hides_key_but_not_short_strings() {
        let key = "sk-ant-0123456789abcdef";
        assert_eq!(
            redact_text(&format!("Authorization: Bearer {key} rejected"), &[key]),
            "Authorization: Bearer [redacted] rejected"
        );
        assert_eq!(redact_text("short abc", &["abc"]), "short abc");
    }
}
