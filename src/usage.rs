//! 额度：可选的控制台 Cookie 读取 Credits 余额（Token Plan for Agent 套餐）。
//!
//! 平台没有用 MaaS API Key 查 Credits 的接口；控制台额度接口靠用户会话 Cookie。
//! 未填 Cookie 或 Cookie 失效时如实说明，不把余额当作 0。

use agent2api_wasm_sdk::{self as sdk, json, Error, Result, Value};

use crate::{account, console, util, PROVIDER_ID};

const UNIT: &str = "Credits";
const NO_COOKIE: &str = "未填写控制台 Cookie，读不到 Credits 额度：蚂蚁数科 MaaS 没有用 API Key 查询 Credits 的接口，请在账号里补上 maas.antdigital.com 的控制台 Cookie";

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn fmt(value: f64) -> String {
    let text = format!("{:.2}", value);
    let trimmed = text.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() {
        "0".into()
    } else {
        trimmed.to_string()
    }
}

fn percent(left: f64, total: f64) -> Option<f64> {
    (total > 0.0).then(|| ((left / total * 100.0).clamp(0.0, 100.0) * 100.0).round() / 100.0)
}

pub fn no_cookie() -> Value {
    json!({
        "provider": PROVIDER_ID, "unit": UNIT, "windows": [], "available": null,
        "note": NO_COOKIE, "warnings": [NO_COOKIE],
    })
}

/// 控制台 credit/plan/overview → 网关归一化额度结构（Credits）。
pub fn credits_usage(overview: &Value) -> Value {
    let total = util::number(&overview["totalCredit"]).unwrap_or(0.0);
    let remaining = util::number(&overview["totalRemainingCredit"]).unwrap_or(0.0);
    let consumed = util::number(&overview["totalConsumedCredit"])
        .unwrap_or_else(|| (total - remaining).max(0.0));
    let packages: Vec<Value> = overview["activePackages"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| {
            json!({
                "name": item["packageDisplayName"].as_str().or_else(|| item["packageName"].as_str()).unwrap_or(""),
                "total": round2(util::number(&item["totalCredit"]).unwrap_or(0.0)),
                "remaining": round2(util::number(&item["remainingCredit"]).unwrap_or(0.0)),
                "expireDays": item["expireDays"],
            })
        })
        .collect();
    let plan = overview["nearestExpirePackageName"]
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or("Token Plan for Agent");
    let mut usage = json!({
        "provider": PROVIDER_ID,
        "unit": UNIT,
        "available": round2(remaining),
        "windows": [{
            "label": "Token Plan for Agent", "window": "credits", "key": "credits", "unit": UNIT,
            "amount": round2(consumed), "remaining": round2(remaining), "limit": round2(total),
            "remainingPercent": percent(remaining, total), "resetsAt": null,
            "display": format!("剩余 {} / 共 {} Credits（已用 {}）", fmt(remaining), fmt(total), fmt(consumed)),
        }],
        "quotaSources": [{
            "id": "credits", "provider": PROVIDER_ID, "label": "Token Plan for Agent", "unit": UNIT,
            "remaining": round2(remaining), "total": round2(total), "used": round2(consumed),
        }],
        "subscription": { "planName": plan, "status": "active" },
        "packages": packages,
        "warnings": [],
    });
    if let Some(days) = overview["nearestExpireDays"]
        .as_i64()
        .filter(|days| *days > 0)
    {
        usage["expiresInDays"] = json!(days);
    }
    usage
}

/// 按量付费账户余额（CNY）。没有「总量」，所以 ratio 会是 null。
pub fn balance_usage(amount: f64, warnings: Vec<String>) -> Value {
    json!({
        "provider": PROVIDER_ID, "unit": "CNY", "available": round2(amount),
        "windows": [{
            "label": "账户余额", "window": "balance", "key": "balance", "unit": "CNY",
            "remaining": round2(amount), "limit": null, "remainingPercent": null, "resetsAt": null,
            "display": format!("账户余额 ¥{}", fmt(amount)),
        }],
        "quotaSources": [{
            "id": "balance", "provider": PROVIDER_ID, "label": "账户余额", "unit": "CNY",
            "remaining": round2(amount), "total": null,
        }],
        "subscription": { "planName": "按量付费", "status": "active" },
        "warnings": warnings,
    })
}

fn with_warnings(mut usage: Value, warnings: Vec<String>) -> Value {
    if !warnings.is_empty() {
        usage["warnings"] = json!(warnings);
    }
    usage
}

pub fn query() -> Result<Value> {
    let record = sdk::account()?;
    let _key = account::api_key(&record["secret"])?;
    let cookie = account::cookie(&record["secret"]);
    if cookie.is_empty() {
        return Ok(no_cookie());
    }

    let tenant = console::tenant(&cookie)?;
    account::unchanged(&record)?;
    let mut warnings: Vec<String> = Vec::new();

    let mut credits: Option<Value> = None;
    match console::credit_overview(&cookie, &tenant) {
        Ok(overview) => credits = Some(credits_usage(&overview)),
        Err(error) if console::is_expired(&error) => return Err(error),
        Err(error) if util::host_failure(&error) => return Err(error),
        Err(error) => warnings.push(util::redact_text(
            &format!("Credits 额度暂未读取：{}", error.message),
            &[&cookie],
        )),
    }
    account::unchanged(&record)?;

    let has_credits = credits.as_ref().is_some_and(|usage| {
        usage["available"].as_f64().unwrap_or(0.0) > 0.0
            || usage["quotaSources"][0]["total"].as_f64().unwrap_or(0.0) > 0.0
    });
    if let Some(usage) = credits.as_ref().filter(|_| has_credits) {
        return Ok(with_warnings(usage.clone(), warnings));
    }

    let mut balance: Option<f64> = None;
    match console::balance(&cookie, &tenant) {
        Ok(payload) => balance = util::number(&payload["balance"]),
        Err(error) if console::is_expired(&error) => return Err(error),
        Err(error) if util::host_failure(&error) => return Err(error),
        Err(error) => warnings.push(util::redact_text(
            &format!("账户余额暂未读取：{}", error.message),
            &[&cookie],
        )),
    }
    account::unchanged(&record)?;

    if let Some(amount) = balance.filter(|value| *value > 0.0) {
        return Ok(balance_usage(amount, warnings));
    }
    if let Some(usage) = credits {
        // 读取成功但当前没有生效的 Credits 套餐：如实给 0，不把「读不到」当 0。
        return Ok(with_warnings(usage, warnings));
    }
    if let Some(amount) = balance {
        return Ok(balance_usage(amount, warnings));
    }
    Err(Error::http(
        502,
        "蚂蚁数科 MaaS 未返回可用额度读数，未当成零额度",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn credits_usage_reports_remaining_total_and_packages() {
        let overview = json!({
            "totalCredit": 3000.0, "totalRemainingCredit": 2999.8434, "totalConsumedCredit": 0.1566,
            "nearestExpireDays": 29, "nearestExpirePackageName": "邀请奖励(被推荐人)",
            "activePackages": [
                { "packageDisplayName": "邀请奖励(被推荐人)", "totalCredit": 2000.0, "remainingCredit": 1999.8434, "expireDays": 29 },
                { "packageDisplayName": "免费版", "totalCredit": 1000.0, "remainingCredit": 1000.0, "expireDays": 31 }
            ],
        });
        let usage = credits_usage(&overview);
        assert_eq!(usage["unit"], "Credits");
        assert_eq!(usage["available"], 2999.84);
        assert_eq!(usage["quotaSources"][0]["total"], 3000.0);
        assert_eq!(usage["quotaSources"][0]["remaining"], 2999.84);
        assert_eq!(usage["windows"][0]["remainingPercent"], 99.99);
        assert_eq!(usage["packages"][0]["name"], "邀请奖励(被推荐人)");
        assert_eq!(usage["packages"].as_array().unwrap().len(), 2);
        assert_eq!(usage["expiresInDays"], 29);
        assert_eq!(usage["subscription"]["planName"], "邀请奖励(被推荐人)");
    }

    #[test]
    fn credits_usage_without_plan_is_zero_not_missing() {
        let usage = credits_usage(&json!({
            "totalCredit": 0, "totalRemainingCredit": 0, "totalConsumedCredit": 0, "activePackages": []
        }));
        assert_eq!(usage["available"], 0.0);
        assert_eq!(usage["quotaSources"][0]["total"], 0.0);
        assert!(usage["windows"][0]["remainingPercent"].is_null());
    }

    #[test]
    fn balance_usage_has_no_ratio() {
        let usage = balance_usage(156.0, vec![]);
        assert_eq!(usage["unit"], "CNY");
        assert_eq!(usage["available"], 156.0);
        assert!(usage["quotaSources"][0]["total"].is_null());
        assert!(usage["windows"][0]["remainingPercent"].is_null());
    }

    #[test]
    fn no_cookie_is_not_zero() {
        let usage = no_cookie();
        assert!(usage["available"].is_null());
        assert!(usage["windows"].as_array().unwrap().is_empty());
        assert!(usage["note"].as_str().unwrap().contains("控制台 Cookie"));
    }

    #[test]
    fn fmt_trims_trailing_zeros() {
        assert_eq!(fmt(3000.0), "3000");
        assert_eq!(fmt(0.1566), "0.16");
        assert_eq!(fmt(0.0), "0");
        assert_eq!(fmt(2999.8434), "2999.84");
    }
}
