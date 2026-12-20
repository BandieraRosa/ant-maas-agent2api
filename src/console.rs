//! 控制台（maas.antdigital.com）登录态接口：用用户本人粘贴的控制台 Cookie 读取 Credits 额度。
//!
//! 平台没有用 MaaS API Key 查询 Credits 的接口，额度只能从控制台会话读取；
//! 因此 Cookie 只作可选项：没有 Cookie 时对话照常，只是没有额度读数。

use agent2api_wasm_sdk::{http, json, Error, Result, Value};

use crate::util;

pub const CONSOLE_BASE: &str = "https://maas.antdigital.com";
const TIMEOUT_MS: u64 = 12_000;
const MAX_BYTES: usize = 2 * 1024 * 1024;

fn headers(cookie: &str) -> Value {
    json!({
        "cookie": cookie,
        "accept": "application/json",
        "referer": "https://maas.antdigital.com/",
    })
}

pub fn expired() -> Error {
    Error::http(
        401,
        "蚂蚁数科 MaaS 控制台 Cookie 已失效或未登录，请重新登录 maas.antdigital.com 后复制",
    )
    .with_code("login_required")
}

pub fn is_expired(error: &Error) -> bool {
    error.code.as_deref() == Some("login_required") || matches!(error.status, Some(401 | 403))
}

fn error_code(body: &Value) -> Option<i64> {
    body["errorCode"].as_i64().or_else(|| {
        body["errorCode"]
            .as_str()
            .and_then(|raw| raw.trim().parse::<i64>().ok())
    })
}

/// GET 控制台接口，返回 data 字段；errorCode 10001/10002 或 HTTP 401/403 视为 Cookie 失效。
fn get(cookie: &str, path: &str) -> Result<Value> {
    let response = http::open_timeout(
        "GET",
        &format!("{CONSOLE_BASE}{path}"),
        headers(cookie),
        None,
        TIMEOUT_MS,
    )?;
    let status = response.status;
    let bytes = response.bytes(MAX_BYTES)?;
    let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    let code = error_code(&body);
    let success = body["success"].as_bool().unwrap_or(false);
    if matches!(status, 401 | 403) || matches!(code, Some(10001 | 10002)) {
        return Err(expired());
    }
    if !(200..300).contains(&status) || !success {
        let message = body["errorMsg"]
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| format!("蚂蚁数科 MaaS 控制台接口 HTTP {status}"));
        let status_code = if (200..300).contains(&status) {
            502
        } else {
            status
        };
        let mut error = Error::http(status_code, message.chars().take(300).collect::<String>());
        error.upstream_code = code;
        util::redact(&mut error, &[cookie]);
        return Err(error);
    }
    Ok(body["data"].clone())
}

fn tenant_id(user: &Value) -> Option<String> {
    let raw = user["tenantId"]
        .as_str()
        .or_else(|| user["userId"].as_str())?
        .trim();
    if raw.is_empty()
        || !raw
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
    {
        return None;
    }
    Some(raw.to_string())
}

/// 用 Cookie 取当前用户信息（只取租户标识，不把登录名等个人信息带出）。
pub fn user_info(cookie: &str) -> Result<Value> {
    get(cookie, "/onexapi/common/spi/userInfo")
}

pub fn tenant(cookie: &str) -> Result<String> {
    let user = user_info(cookie)?;
    tenant_id(&user).ok_or_else(|| {
        Error::http(502, "蚂蚁数科 MaaS 控制台未返回租户标识").with_code("protocol_error")
    })
}

pub fn credit_overview(cookie: &str, tenant: &str) -> Result<Value> {
    get(
        cookie,
        &format!("/api/v1/tenants/{tenant}/credit/plan/overview"),
    )
}

pub fn balance(cookie: &str, tenant: &str) -> Result<Value> {
    get(cookie, &format!("/api/v1/tenants/{tenant}/balance"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn expired_codes_map_to_login_required() {
        assert!(is_expired(&expired()));
        assert!(is_expired(&Error::http(403, "Forbidden")));
        assert!(!is_expired(&Error::http(500, "boom")));
    }

    #[test]
    fn tenant_id_rejects_unsafe_values() {
        assert_eq!(
            tenant_id(&json!({ "tenantId": "2088042589487308" })).as_deref(),
            Some("2088042589487308")
        );
        assert_eq!(
            tenant_id(&json!({ "userId": "u-1" })).as_deref(),
            Some("u-1")
        );
        assert_eq!(tenant_id(&json!({ "tenantId": "../admin" })), None);
        assert_eq!(tenant_id(&json!({ "tenantId": "  " })), None);
        assert_eq!(tenant_id(&json!({})), None);
    }

    #[test]
    fn error_code_reads_number_or_string() {
        assert_eq!(error_code(&json!({ "errorCode": 10002 })), Some(10002));
        assert_eq!(error_code(&json!({ "errorCode": "10001" })), Some(10001));
        assert_eq!(error_code(&json!({})), None);
    }
}
