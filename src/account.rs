//! 账号：MaaS API Key（对话，必填）+ 控制台 Cookie（额度，可选），都只存在 secret 里；公开视图只带尾号。

use agent2api_wasm_sdk::{self as sdk, http, json, Error, Result, Value};
use sha2::{Digest, Sha256};

use crate::{console, util, API_BASE};

const KEY_FIELDS: &[&str] = &["apiKey", "api_key", "key"];
const COOKIE_FIELDS: &[&str] = &["cookie", "webCookie"];
const TRIM: [char; 5] = ['"', '\'', ',', ';', '\u{0060}'];

/// 表单值可能出现在几种信封里：宿主的手工表单在 source.payload，账号编辑 / 导入在 secret，
/// 旧信封在 payload / inputs。逐个找，不认「只会有一种形状」。
pub fn form(params: &Value, keys: &[&str]) -> String {
    let envelopes: [&Value; 5] = [
        &params["source"]["payload"],
        &params["payload"],
        &params["inputs"],
        &params["secret"],
        params,
    ];
    for envelope in envelopes {
        if !envelope.is_object() {
            continue;
        }
        for nested in ["inputs", "payload"] {
            if envelope[nested].is_object() {
                let value = util::text(&envelope[nested], keys);
                if !value.is_empty() {
                    return value;
                }
            }
        }
        let value = util::text(envelope, keys);
        if !value.is_empty() {
            return value;
        }
    }
    String::new()
}

pub fn cookie(secret: &Value) -> String {
    util::text(secret, COOKIE_FIELDS)
}

pub fn api_key(secret: &Value) -> Result<String> {
    let key = util::text(secret, KEY_FIELDS);
    if key.is_empty() {
        return Err(
            Error::http(401, "蚂蚁数科 MaaS 账号缺少 API Key，请重新添加")
                .with_code("login_required"),
        );
    }
    Ok(key)
}

pub fn identity(secret: &Value) -> Result<String> {
    let key = api_key(secret)?;
    Ok(format!(
        "ant-maas-{}",
        &format!("{:x}", Sha256::digest(key.as_bytes()))[..16]
    ))
}

pub fn view(secret: &Value) -> Value {
    let key = util::text(secret, KEY_FIELDS);
    let cookie = cookie(secret);
    let mut name = util::text(secret, &["name"]);
    if name.is_empty() {
        name = if key.is_empty() {
            "蚂蚁数科 MaaS".into()
        } else {
            format!("蚂蚁数科 MaaS {}", util::tail(&key, 4))
        };
    }
    json!({
        "name": name,
        "tokenTail": util::tail(&key, 4),
        "hasApiKey": !key.is_empty(),
        "hasCookie": !cookie.is_empty(),
        "longLived": true,
        "canRefresh": false,
        "available": !key.is_empty(),
    })
}

pub fn normalize(params: &Value) -> Result<Value> {
    let key = form(params, KEY_FIELDS);
    let key = key.trim_matches(TRIM).trim().to_string();
    if key.is_empty() {
        return Err(Error::http(
            400,
            "请粘贴蚂蚁数科 MaaS 的 API Key（DTMaaS 控制台 → API Key）",
        ));
    }
    if key.len() > 512 || key.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return Err(Error::http(
            400,
            "蚂蚁数科 MaaS API Key 格式无效：不应含空格或换行",
        ));
    }

    // 尽力校验：只有上游明确拒绝才判定 Key 无效；网络失败不拦着添加。
    let probe = http::open_timeout(
        "GET",
        &format!("{API_BASE}/models?limit=1"),
        json!({ "authorization": format!("Bearer {key}"), "accept": "application/json" }),
        None,
        8_000,
    );
    match probe {
        Ok(response) if matches!(response.status, 401 | 403) => {
            let _ = response.bytes(64 * 1024);
            return Err(Error::http(
                401,
                "蚂蚁数科 MaaS API Key 无效或已被禁用，请在控制台重新复制或启用",
            )
            .with_code("login_required"));
        }
        Ok(_) => {}
        Err(ref error) if util::host_failure(error) && error.code.as_deref() != Some("timeout") => {
            return Err(error.clone())
        }
        Err(_) => {}
    }

    let cookie = clean_cookie(&form(params, COOKIE_FIELDS))?;
    if !cookie.is_empty() {
        // 尽力校验：只有控制台明确拒绝才判定 Cookie 失效；网络失败不拦着添加。
        match console::user_info(&cookie) {
            Ok(_) => {}
            Err(ref error) if console::is_expired(error) => {
                return Err(Error::http(
                    401,
                    "蚂蚁数科 MaaS 控制台 Cookie 已失效，请重新登录 maas.antdigital.com 后复制",
                )
                .with_code("login_required"))
            }
            Err(ref error) if util::host_failure(error) => return Err(error.clone()),
            Err(_) => {}
        }
    }

    let explicit = util::text(params, &["name"]);
    let name = if !explicit.is_empty() {
        explicit
    } else {
        format!("蚂蚁数科 MaaS {}", util::tail(&key, 4))
    };
    if name.chars().count() > 100
        || name.chars().any(char::is_control)
        || name.contains(&key)
        || (!cookie.is_empty() && name.contains(&cookie))
    {
        return Err(Error::http(400, "账号备注过长、包含控制字符或凭据本体"));
    }

    let secret = json!({ "apiKey": key, "cookie": cookie, "name": name });
    Ok(
        json!({ "identity": identity(&secret)?, "secret": secret, "public": view(&secret), "desktop": false }),
    )
}

/// 操作期间账号被改过就放弃本次结果，不把旧凭据的结果写回新账号。
pub fn unchanged(before: &Value) -> Result<()> {
    let after = sdk::account()?;
    if ["id", "provider", "identity", "secret"]
        .iter()
        .any(|key| before[*key] != after[*key])
    {
        return Err(
            Error::http(409, "蚂蚁数科 MaaS 账号在操作期间已变化，请重试")
                .with_code("account_changed"),
        );
    }
    Ok(())
}

pub fn ensure() -> Result<String> {
    let record = sdk::account()?;
    let key = api_key(&record["secret"])?;
    unchanged(&record)?;
    Ok(key)
}

pub fn methods(locale: &str) -> Value {
    let (label, key_label, cookie_label, instructions) = match locale {
        "en" => (
            "Paste MaaS API Key",
            "MaaS API Key",
            "Console Cookie (optional, for Credits quota)",
            "Copy the API Key from the DTMaaS console (API Key page). To show Credits quota, sign in to maas.antdigital.com in a browser and paste the Cookie header of a request to that site.",
        ),
        "zh-Hant" => (
            "貼上 MaaS API Key",
            "MaaS API Key",
            "控制台 Cookie（可選，用於查詢 Credits 額度）",
            "從 DTMaaS 控制台「API Key」頁複製 Key。要顯示 Credits 額度，請先在瀏覽器登入 maas.antdigital.com，再把請求頭裡 Cookie: 後面的整行貼進來。",
        ),
        _ => (
            "粘贴 MaaS API Key",
            "MaaS API Key",
            "控制台 Cookie（可选，用于查询 Credits 额度）",
            "从 DTMaaS 控制台「API Key」页面复制 Key。要显示 Credits 额度，请先在浏览器登录 maas.antdigital.com，再把请求头里 Cookie: 后面的整行贴进来。",
        ),
    };
    json!({ "methods": [{
        "methodIndex": 0, "type": "api", "label": label,
        "prompts": [
            { "key": "apiKey", "type": "text", "label": key_label, "secret": true },
            { "key": "cookie", "type": "text", "label": cookie_label, "secret": true, "optional": true }
        ],
        "instructions": instructions
    }] })
}

fn clean_cookie(raw: &str) -> Result<String> {
    let mut text = raw.trim().trim_start_matches('\u{feff}').trim();
    for prefix in ["Cookie:", "cookie:"] {
        if let Some(rest) = text.strip_prefix(prefix) {
            text = rest.trim();
        }
    }
    let joined: String = text
        .chars()
        .filter(|ch| !matches!(ch, '\r' | '\n'))
        .collect();
    let text = joined.trim().to_string();
    if text.is_empty() {
        return Ok(String::new());
    }
    if text.len() > 32 * 1024 || text.chars().any(char::is_control) || !text.contains('=') {
        return Err(Error::http(
            400,
            "控制台 Cookie 格式无效：请在浏览器开发者工具里复制请求头中 Cookie: 后面的整行内容",
        ));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn form_finds_key_in_supported_envelopes() {
        assert_eq!(
            form(
                &json!({ "source": { "payload": { "apiKey": " sk-a " } } }),
                KEY_FIELDS
            ),
            "sk-a"
        );
        assert_eq!(
            form(&json!({ "secret": { "api_key": "sk-b" } }), KEY_FIELDS),
            "sk-b"
        );
        assert_eq!(
            form(&json!({ "inputs": { "key": "sk-c" } }), KEY_FIELDS),
            "sk-c"
        );
        assert_eq!(form(&json!({}), KEY_FIELDS), "");
    }

    #[test]
    fn identity_is_stable_and_not_the_key() {
        let secret = json!({ "apiKey": "sk-secret-0123456789" });
        let id = identity(&secret).unwrap();
        assert!(id.starts_with("ant-maas-"));
        assert_eq!(id.len(), "ant-maas-".len() + 16);
        assert!(!id.contains("sk-secret"));
        assert_eq!(id, identity(&secret).unwrap());
        assert!(identity(&json!({})).is_err());
    }

    #[test]
    fn view_never_exposes_key() {
        let view = view(&json!({ "apiKey": "sk-abcdefghijklmnop" }));
        assert_eq!(view["tokenTail"], "mnop");
        assert_eq!(view["hasApiKey"], true);
        assert_eq!(view["hasCookie"], false);
        assert!(!view.to_string().contains("sk-abcdefghijkl"));
    }

    #[test]
    fn view_reports_cookie_presence_without_value() {
        let view = view(
            &json!({ "apiKey": "sk-abcdefghijklmnop", "cookie": "ALIPAYJSESSIONID=secret-cookie-value" }),
        );
        assert_eq!(view["hasCookie"], true);
        assert!(!view.to_string().contains("secret-cookie-value"));
    }

    #[test]
    fn clean_cookie_strips_prefix_and_newlines() {
        assert_eq!(clean_cookie("Cookie: a=1; b=2").unwrap(), "a=1; b=2");
        assert_eq!(clean_cookie("a=1;\nb=2\r\n").unwrap(), "a=1;b=2");
        assert_eq!(clean_cookie("   ").unwrap(), "");
        assert!(clean_cookie("no-equals-sign").is_err());
        assert!(clean_cookie("a=1\u{0007}").is_err());
    }
}
