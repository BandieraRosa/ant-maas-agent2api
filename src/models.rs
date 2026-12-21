//! 模型目录：主源 Anthropic 兼容 GET /v1/models（带展示名与输入 Token 上限，游标分页），
//! 失败时回落 OpenAI 兼容 GET /compatible-mode/v1/models（一次全量）。
//! 两者都带 withPrice=true，阶梯定价只作上游元数据保留，不冒充网关定价；都失败则保留宿主上一份缓存。

use agent2api_wasm_sdk::{self as sdk, http, json, Error, Result, Value};

use crate::{account, util, API_BASE};

const PAGE_LIMIT: usize = 100;
const MAX_PAGES: usize = 10;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const DEFAULT_CONTEXT: i64 = 1_000_000;
const TIMEOUT_MS: u64 = 15_000;
/// OpenAI 兼容模型列表端点（与 Anthropic 兼容的 `/v1/models` 不同，在 `/compatible-mode/v1` 下）。
const COMPAT_BASE: &str = "https://maas-api.antdigital.com/compatible-mode/v1";

/// 按 ID 剔除非对话模型：图像、视频、语音、向量、重排序、决策与医疗安全护栏。
const NON_CHAT: &[&str] = &[
    "image",
    "video",
    "t2v",
    "t2i",
    "i2v",
    "r2v",
    "tts",
    "asr",
    "rerank",
    "embedding",
    "happyhorse",
    "happywan",
    "-h3",
    "h3-",
    "decision",
    "medguard",
];

pub fn is_chat_model(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    !NON_CHAT.iter().any(|token| lower.contains(token))
}

/// 按张数计价的模型（`priceInfo.prices[].price[].priceCode` 含 `GENERATED_COUNT`）是文生图，
/// 不是对话模型。上游 `capabilities` 恒为 `null`，没有模态字段，这是接口里唯一可靠的模态信号。
pub fn is_count_priced(item: &Value) -> bool {
    item["priceInfo"]["prices"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|stage| stage["price"].as_array())
        .flatten()
        .any(|price| price["priceCode"].as_str() == Some("GENERATED_COUNT"))
}

pub fn supports_images(id: &str) -> bool {
    let lower = id.to_ascii_lowercase();
    ["vl", "vision", "omni"]
        .iter()
        .any(|token| lower.contains(token))
}

/// 单个上游模型对象 → 网关目录项。`display` 为真时用 Anthropic 兼容的 `display_name` 作展示名。
pub fn map_model(item: &Value, source: &str, display: bool) -> Option<Value> {
    let id = item["id"].as_str()?.trim();
    if id.is_empty() || !is_chat_model(id) || is_count_priced(item) {
        return None;
    }
    let name = if display {
        item["display_name"]
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .unwrap_or(id)
    } else {
        id
    };
    let context = item["max_input_tokens"]
        .as_i64()
        .filter(|value| *value > 0)
        .unwrap_or(DEFAULT_CONTEXT);
    let created = if item["created_at"].is_null() {
        &item["created"]
    } else {
        &item["created_at"]
    };
    Some(json!({
        "id": id, "name": name, "context_length": context, "maxInputTokens": context,
        "supportsToolCall": true, "supportsReasoning": true, "supportsImages": supports_images(id),
        "upstream": {
            "source": source,
            "priceInfo": item["priceInfo"],
            "maxOutputTokens": item["max_tokens"],
            "created": created,
            "ownedBy": item["owned_by"]
        }
    }))
}

/// 合并 Anthropic 兼容接口的多页结果：去重、剔除非对话模型、保持上游顺序。
pub fn collect_anthropic(pages: &[Value]) -> Vec<Value> {
    let mut seen: Vec<String> = Vec::new();
    let mut models = Vec::new();
    for item in pages
        .iter()
        .filter_map(|page| page["data"].as_array())
        .flatten()
    {
        let Some(id) = item["id"].as_str().map(str::trim) else {
            continue;
        };
        if id.is_empty() || seen.iter().any(|known| known == id) {
            continue;
        }
        if let Some(model) = map_model(item, "anthropic", true) {
            seen.push(id.to_string());
            models.push(model);
        }
    }
    models
}

pub fn collect_openai(value: &Value) -> Vec<Value> {
    value["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| map_model(item, "openai", false))
        .collect()
}

pub fn cached() -> Result<Value> {
    let list = sdk::catalog::cached()?;
    Ok(if list.is_object() {
        list
    } else {
        json!({ "models": [], "meta": { "remote": false, "refreshed_at": 0 } })
    })
}

fn headers(key: &str) -> Value {
    json!({ "authorization": format!("Bearer {key}"), "accept": "application/json" })
}

/// 主源：按 after_id 翻页，直到 has_more=false；游标不前进就停，最多 MAX_PAGES 页。
fn anthropic_models(key: &str) -> Result<Vec<Value>> {
    let mut pages: Vec<Value> = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let url = match &after {
            Some(id) => {
                format!("{API_BASE}/models?withPrice=true&limit={PAGE_LIMIT}&after_id={id}")
            }
            None => format!("{API_BASE}/models?withPrice=true&limit={PAGE_LIMIT}"),
        };
        let response = http::open_timeout("GET", &url, headers(key), None, TIMEOUT_MS)?;
        let status = response.status;
        let bytes = response.bytes(MAX_BYTES)?;
        if !(200..300).contains(&status) {
            let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
            let mut error = util::http_error(status, &body);
            util::redact(&mut error, &[key]);
            if matches!(status, 401 | 403) {
                error.code = Some("login_required".into());
            }
            return Err(error);
        }
        let page: Value = serde_json::from_slice(&bytes).map_err(|_| {
            Error::http(502, "蚂蚁数科 MaaS 模型目录不是有效 JSON").with_code("protocol_error")
        })?;
        let has_more = page["has_more"].as_bool().unwrap_or(false);
        let last = page["last_id"]
            .as_str()
            .map(str::trim)
            .filter(|id| !id.is_empty())
            .map(str::to_string);
        pages.push(page);
        if !has_more {
            break;
        }
        match last {
            // 游标没前进：防止上游异常时无限翻页。
            Some(next) if after.as_deref() != Some(next.as_str()) => after = Some(next),
            _ => break,
        }
    }
    Ok(collect_anthropic(&pages))
}

/// 回落：OpenAI 兼容接口一次返回全量。
fn openai_models(key: &str) -> Result<Vec<Value>> {
    let response = http::open_timeout(
        "GET",
        &format!("{COMPAT_BASE}/models?withPrice=true"),
        headers(key),
        None,
        TIMEOUT_MS,
    )?;
    let status = response.status;
    let bytes = response.bytes(MAX_BYTES)?;
    if !(200..300).contains(&status) {
        let body: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        let mut error = util::http_error(status, &body);
        util::redact(&mut error, &[key]);
        if matches!(status, 401 | 403) {
            error.code = Some("login_required".into());
        }
        return Err(error);
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| {
        Error::http(502, "蚂蚁数科 MaaS 模型目录不是有效 JSON").with_code("protocol_error")
    })?;
    Ok(collect_openai(&value))
}

pub fn refresh() -> Result<Value> {
    let key = account::ensure()?;
    let primary = anthropic_models(&key);
    let models = match &primary {
        Ok(models) if !models.is_empty() => return Ok(sdk::catalog::refreshed(models.clone())),
        _ => openai_models(&key).unwrap_or_default(),
    };
    if models.is_empty() {
        return match primary {
            Ok(_) => Ok(sdk::catalog::failed("蚂蚁数科 MaaS 模型目录为空")),
            Err(error) => Err(error),
        };
    }
    Ok(sdk::catalog::refreshed(models))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn drops_count_priced_image_models() {
        // 真实用例：wan2.6-t2i 是文生图（公开目录 typeList = IMAGE_GENERATE，按张数计价）。
        assert!(!is_chat_model("wan2.6-t2i"));
        // 计价码判据独立生效：ID 不含任何关键词时，按张数计价仍应被剔除。
        let count_priced = json!({ "id": "wan2.6-zzz", "priceInfo": { "prices": [ { "stage": null, "price": [ { "priceCode": "GENERATED_COUNT", "priceValue": "0.025000" } ] } ] } });
        assert!(is_chat_model("wan2.6-zzz"));
        assert!(is_count_priced(&count_priced));
        assert!(map_model(&count_priced, "anthropic", true).is_none());
        // 文本模型按 INPUT/OUTPUT 计价，不能被误删（含缓存写入类计价码）。
        let chat = json!({ "id": "deepseek-v4.1-flash-1214", "priceInfo": { "prices": [ { "stage": "闲时", "price": [ { "priceCode": "INPUT", "priceValue": "1.00" }, { "priceCode": "OUTPUT", "priceValue": "2.00" }, { "priceCode": "CACHE_WRITE_5MIN", "priceValue": "0.10" } ] } ] } });
        assert!(!is_count_priced(&chat));
        assert!(map_model(&chat, "anthropic", true).is_some());
        // 缺 priceInfo（回落端点未带定价）时不做判断，交回 ID 规则。
        assert!(!is_count_priced(&json!({ "id": "glm-5.4" })));
    }

    #[test]
    fn filters_non_chat_models_by_id() {
        for id in [
            "ling-3.2-air",
            "qwen3-vl-plus",
            "lingdt-3.0-flash",
            "lingsante-3.1-air-vl",
            "lingsante-3.1-flash",
            "kimi-k2.7-code",
        ] {
            assert!(is_chat_model(id), "{id} should be a chat model");
        }
        for id in [
            "qwen-image-2.0",
            "wan2.7-image",
            "wan3.0-video",
            "happyhorse-1.1-i2v",
            "minimax-h3",
            "minimax-h3-fast",
            "qwen-audio-3.1-tts-next",
            "qwen3-asr-flash",
            "text-embedding-v4",
            "qwen3-rerank",
            "lingdt-decision-1.0",
            "lingdt-decision-1.1-4b",
            "lingdt-decision-1.1-27b",
            "lingdt-decision-vl-1.0-4b",
            "lingsante-medguard-4b",
        ] {
            assert!(!is_chat_model(id), "{id} should be filtered");
        }
    }

    #[test]
    fn images_flag_follows_vl_marker() {
        assert!(supports_images("qwen3-vl-plus"));
        assert!(supports_images("lingsante-3.1-air-vl"));
        assert!(!supports_images("qwen3.7-plus"));
    }

    #[test]
    fn maps_anthropic_shape_with_display_name_and_limits() {
        let item = json!({ "type": "model", "id": "qwen3.7-plus", "display_name": "Qwen3.7 Plus", "max_input_tokens": 1000000, "max_tokens": 65536, "capabilities": null, "priceInfo": { "prices": [] } });
        let model = map_model(&item, "anthropic", true).unwrap();
        assert_eq!(model["id"], "qwen3.7-plus");
        assert_eq!(model["name"], "Qwen3.7 Plus");
        assert_eq!(model["context_length"], 1_000_000);
        assert_eq!(model["upstream"]["source"], "anthropic");
        assert_eq!(model["upstream"]["maxOutputTokens"], 65536);
        assert_eq!(
            model["upstream"]["priceInfo"]["prices"]
                .as_array()
                .unwrap()
                .len(),
            0
        );
    }

    #[test]
    fn maps_openai_shape_with_defaults() {
        let item = json!({ "id": "glm-5.4", "object": "model", "created": 1785542400, "owned_by": "system" });
        let model = map_model(&item, "openai", false).unwrap();
        assert_eq!(model["name"], "glm-5.4");
        assert_eq!(model["context_length"], DEFAULT_CONTEXT);
        assert_eq!(model["upstream"]["created"], 1785542400);
        assert_eq!(model["upstream"]["ownedBy"], "system");
        assert!(map_model(&json!({ "id": "wan2.7-image" }), "openai", false).is_none());
        assert!(map_model(&json!({ "id": "" }), "openai", false).is_none());
    }

    #[test]
    fn collect_anthropic_dedupes_and_keeps_order() {
        let pages = vec![
            json!({ "data": [ { "id": "a", "display_name": "A" }, { "id": "wan2.7-image" } ], "last_id": "wan2.7-image", "has_more": true }),
            json!({ "data": [ { "id": "a" }, { "id": "b", "display_name": "B" } ], "last_id": "b", "has_more": false }),
        ];
        let models = collect_anthropic(&pages);
        let ids: Vec<&str> = models.iter().map(|m| m["id"].as_str().unwrap()).collect();
        assert_eq!(ids, vec!["a", "b"]);
    }

    #[test]
    fn collect_openai_skips_non_chat() {
        let value = json!({ "object": "list", "data": [ { "id": "kimi-k3.1-pro" }, { "id": "qwen-image-2.0" } ], "has_more": false });
        assert_eq!(collect_openai(&value).len(), 1);
    }

    #[test]
    fn endpoints_are_distinct() {
        assert_eq!(API_BASE, "https://maas-api.antdigital.com/v1");
        assert_eq!(
            COMPAT_BASE,
            "https://maas-api.antdigital.com/compatible-mode/v1"
        );
    }
}
