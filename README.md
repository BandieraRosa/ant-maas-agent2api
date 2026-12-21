# Ant Digital MaaS for Agent2API

An independent **WASM provider plugin** that connects Ant Digital Technologies' MaaS platform (DTMaaS, https://maas.antdigital.com) to Agent2API: MaaS API Key login, OpenAI-compatible chat passthrough, an online model catalog and an optional console-Cookie Credits quota reading.

## Features

- **API Key account** via a declarative login form. The key is stored in the account's encrypted `secret` and is only ever sent to `https://maas-api.antdigital.com`.
- **OpenAI-compatible chat**: request bodies are forwarded as-is to `POST /v1/chat/completions`; SSE frames are passed through untouched (streaming and non-streaming). If an upstream stream delivers a `finish_reason` with no error frame and omits the trailing `data: [DONE]`, the plugin appends `data: [DONE]` at EOF (truncated or errored streams are never given a synthetic terminal frame). Platform extensions such as `provider` and `models` pass through naturally.
- **Online model catalog**: primary source is the Anthropic-compatible `GET /v1/models` (display names, input token limits, cursor pagination); fallback is the OpenAI-compatible `GET /compatible-mode/v1/models`. Both are queried with `withPrice=true`; tiered pricing is kept as upstream metadata only and is **not** presented as gateway pricing. Image, video, speech, embedding, rerank, decision (`decision`) and medical safety guardrail (`medguard`) models are filtered out by ID; text-to-image models whose ID carries no known keyword (e.g. `wan2.6-t2i`) are additionally dropped by the `GENERATED_COUNT` (per-image) price code, which is the only reliable modality signal in the API because upstream `capabilities` is always `null`.
- **Error classification** for both OpenAI-style and Anthropic-style error bodies using the host's four-variant `ErrorClass` contract: 401/403 → `token_expired`, 402/429/quota → `quota_limited`, content policy blocks → `content_blocked`, others → `fatal` (preserving the upstream message and `upstream_code`).
- **Quota (optional)**: DTMaaS has no API for querying Credits with an API Key, so the quota can only be read from a console session. Add the **console Cookie** to the account and the plugin reads total / remaining / used Credits and active plans (Token Plan for Agent), which drives the DSH quota ring; without a Cookie (or with an expired one) it says so explicitly and **never treats the balance as zero** — chat keeps working. This is an undocumented console-internal API and may break if the console changes.
- **No check-in, claims, image generation, token refresh or executable web pages.** No WASI, no host processes, no host file-system access.

## Install

In Agent2API open **Plugins → More actions → Install from GitHub repository** and enter:

```text
BandieraRosa/ant-maas-agent2api
```

Alternatively download `ant-maas-agent2api-<version>-wasm32-unknown-unknown.zip` from [Releases](https://github.com/BandieraRosa/ant-maas-agent2api/releases) and use **Plugins → More actions → Install from file**.

## Add an account

1. Sign in to the DTMaaS console and copy an API Key from the **API Key** page. A *Token Plan for Agent* key spends plan Credits; a *pay-as-you-go* key is billed per usage.
2. In Agent2API add an account for **蚂蚁数科 MaaS** and paste the key. The plugin verifies the key against `GET /v1/models`; an invalid or disabled key is rejected with HTTP 401.
3. (Optional, for quota) Sign in to `maas.antdigital.com`, open DevTools → Network, click any `/api/v1/...` request to that site and copy the whole `Cookie:` header value into the account's "Console Cookie" field. The Cookie is stored only in the account's encrypted `secret` and is only sent to `https://maas.antdigital.com`.

Never commit API Keys or Cookies to this repository, issues or logs.

## Capabilities and limits

- Tool calling, reasoning and image input depend on the selected upstream model; the gateway normalises Anthropic / Responses requests to Chat Completions before the plugin forwards them.
- The quota endpoints (`/onexapi/common/spi/userInfo`, `/api/v1/tenants/{tenantId}/credit/plan/overview`, `/api/v1/tenants/{tenantId}/balance`) are console-session internal APIs, not documented API-Key endpoints. An expired Cookie only stops the quota reading (and asks for a fresh login); chat is unaffected. Without an active Credits plan the plugin falls back to the pay-as-you-go cash balance (CNY, no total, so no ratio).
- `wasm.json` keeps `"verified": false`: the package has been validated end to end with a real account on one model (`deepseek-v4.1-flash-1214`) through an isolated gateway — install, key check, catalog refresh and chat over the OpenAI, Anthropic and Responses protocols. Not yet verified: the other models, the error shape when plan Credits run out, and rate-limit response headers.
- This is an independent community plugin, not affiliated with Ant Digital Technologies or Agent2API, and is not signed with any official key.

## Build from source

```bash
rustup target add wasm32-unknown-unknown
cargo test --locked
cargo build --locked --release --target wasm32-unknown-unknown
```

The module is written to `target/wasm32-unknown-unknown/release/ant_maas_agent2api.wasm`. A release ZIP contains `pack.json`, `wasm.json`, `ant_maas.wasm`, `assets/`, `licenses/` and the license notices. Pushing a `v*` tag runs [the release workflow](.github/workflows/wasm-release.yml).

## Manifests

- Pack ID: `ant-maas-agent2api`
- Provider ID: `ant-maas`
- ABI: `1`, protocol: `1`
- Network allow-list: `https://maas-api.antdigital.com`, `https://maas.antdigital.com`

## License

AGPL-3.0-only. See [LICENSE](LICENSE), [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) and [licenses/](licenses/).

[简体中文](README.zh-CN.md)
