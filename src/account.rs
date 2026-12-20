//! 账号：只有一份凭据 —— MaaS API Key，存在 secret 里；公开视图只带尾号。

use agent2api_wasm_sdk::{self as sdk, http, json, Error, Result, Value};
use sha2::{Digest, Sha256};

use crate::{util, API_BASE};

const KEY_FIELDS: &[&str] = &["apiKey", "api_key", "key"];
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

    let explicit = util::text(params, &["name"]);
    let name = if !explicit.is_empty() {
        explicit
    } else {
        format!("蚂蚁数科 MaaS {}", util::tail(&key, 4))
    };
    if name.chars().count() > 100 || name.chars().any(char::is_control) || name.contains(&key) {
        return Err(Error::http(400, "账号备注过长、包含控制字符或凭据本体"));
    }

    let secret = json!({ "apiKey": key, "name": name });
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
    let (label, key_label, instructions) = match locale {
        "en" => (
            "Paste MaaS API Key",
            "MaaS API Key",
            "Copy the API Key from the DTMaaS console (API Key page). A Token Plan for Agent key spends plan Credits; a pay-as-you-go key is billed per usage. The plugin cannot show Credits.",
        ),
        "zh-Hant" => (
            "貼上 MaaS API Key",
            "MaaS API Key",
            "從 DTMaaS 控制台「API Key」頁複製 Key。Token Plan for Agent 類型的 Key 扣減套餐 Credits；按量付費類型的 Key 直接計費。外掛無法顯示 Credits 餘額。",
        ),
        _ => (
            "粘贴 MaaS API Key",
            "MaaS API Key",
            "从 DTMaaS 控制台「API Key」页面复制 Key。Token Plan for Agent 类型的 Key 扣减套餐 Credits；按量付费类型的 Key 直接计费。插件无法显示 Credits 余额。",
        ),
    };
    json!({ "methods": [{
        "methodIndex": 0, "type": "api", "label": label,
        "prompts": [{ "key": "apiKey", "type": "text", "label": key_label, "secret": true }],
        "instructions": instructions
    }] })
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
        assert!(!view.to_string().contains("sk-abcdefghijkl"));
    }
}
