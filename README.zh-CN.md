# 蚂蚁数科 MaaS for Agent2API

把蚂蚁数科大模型服务平台（DTMaaS，https://maas.antdigital.com）接入 Agent2API 的独立 **WASM 提供商插件**：MaaS API Key 登录、OpenAI 兼容对话透传、在线模型目录，以及可选的控制台 Cookie 额度查询（Credits）。

## 功能

- **API Key 账号**：声明式登录表单。Key 只存入账号的加密 `secret`，且只会发送到 `https://maas-api.antdigital.com`。
- **OpenAI 兼容对话**：请求体原样转发到 `POST /v1/chat/completions`，SSE 帧原样回传（流式与非流式）；仅当上游流已给出 `finish_reason`、无错误帧且省略末尾 `data: [DONE]` 时在 EOF 补发 `data: [DONE]`（中断或报错的流绝不伪造成功终态）。`provider`、`models` 等平台扩展参数随请求体自然透传。
- **在线模型目录**：主源为 Anthropic 兼容的 `GET /v1/models`（含展示名、输入 Token 上限，游标分页），回落 OpenAI 兼容的 `GET /compatible-mode/v1/models`。两者都带 `withPrice=true`；阶梯定价只作上游元数据保留，**不冒充网关定价**。图像、视频、语音、向量、重排序、决策（`decision`）与医疗安全护栏（`medguard`）模型按 ID 剔除；ID 不含已知关键词的文生图模型（如 `wan2.6-t2i`）另按计价码 `GENERATED_COUNT`（按张数计价）剔除——上游 `capabilities` 恒为 `null`，这是接口里唯一可靠的模态信号。
- **错误分类**：同时解析 OpenAI 与 Anthropic 两种错误体，严格按宿主封闭四档 `ErrorClass` 契约返回：401/403 → `token_expired`、402/429/额度不足 → `quota_limited`、内容策略拦截 → `content_blocked`、其余 → `fatal`（保留上游错误原文与 `upstream_code`）。
- **额度（可选）**：DTMaaS 没有用 API Key 查询 Credits 的接口，额度只能从控制台登录态读取。在账号里补填 **控制台 Cookie** 后，插件会读取 Credits 总额 / 剩余 / 已用与生效套餐（Token Plan for Agent），并在 DSH 额度圆环显示比例；未填 Cookie 或 Cookie 失效时如实说明，**不会把余额当作 0**，对话不受影响。这是未文档化的控制台内部接口，可能随控制台改版失效。
- **不实现**签到、活动领取、生图、凭据续期或可执行网页；不使用 WASI、本机进程或宿主文件系统。

## 安装

在 Agent2API 中打开 **插件 → 更多操作 → 从 GitHub 仓库安装沙箱插件**，输入：

```text
BandieraRosa/ant-maas-agent2api
```

也可以从 [Releases](https://github.com/BandieraRosa/ant-maas-agent2api/releases) 下载 `ant-maas-agent2api-<版本>-wasm32-unknown-unknown.zip`，使用 **插件 → 更多操作 → 从文件安装**。

## 添加账号

1. 登录 DTMaaS 控制台，在 **API Key** 页面复制 Key。*Token Plan for Agent* 类型的 Key 扣减套餐 Credits；*按量付费* 类型的 Key 直接计费。
2. 在 Agent2API 中为 **蚂蚁数科 MaaS** 添加账号并粘贴 Key。插件会用 `GET /v1/models` 校验 Key；无效或已禁用的 Key 会以 HTTP 401 拒绝。
3. （可选，用于额度）在浏览器登录 `maas.antdigital.com`，按 F12 → Network，点任意一个发往该站点的 `/api/v1/...` 请求，复制 Request Headers 里 `Cookie:` 后面的整行，填进账号的「控制台 Cookie」字段。Cookie 只存在账号的加密 `secret` 中，且只会发往 `https://maas.antdigital.com`。

不得把 API Key 或 Cookie 提交到本仓库、Issue 或日志。

## 能力与限制

- 工具调用、思考与图片输入取决于所选上游模型；Anthropic / Responses 协议的请求会先由网关归一成 Chat Completions 再交给插件转发。
- 额度接口（`/onexapi/common/spi/userInfo`、`/api/v1/tenants/{tenantId}/credit/plan/overview`、`/api/v1/tenants/{tenantId}/balance`）是控制台登录态内部接口，非官方文档 API；Cookie 过期后额度会读不到（提示重新登录），对话照常。没有生效 Credits 套餐时回落到按量付费账户余额（CNY，无总量，因此不显示比例）。
- `wasm.json` 保持 `"verified": false`：安装包已用真实账号在隔离网关上完成单模型（`deepseek-v4.1-flash-1214`）全链路验收 —— 安装、Key 校验、目录刷新，以及 OpenAI / Anthropic / Responses 三种协议的对话。尚未验证：其余模型、套餐 Credits 耗尽时的错误形态、限流响应头。
- 本插件是独立社区插件，与蚂蚁数科、Agent2API 官方均无关联，未使用官方签名密钥。

## 从源码构建

```bash
rustup target add wasm32-unknown-unknown
cargo test --locked
cargo build --locked --release --target wasm32-unknown-unknown
```

编译模块位于 `target/wasm32-unknown-unknown/release/ant_maas_agent2api.wasm`。发行 ZIP 包含 `pack.json`、`wasm.json`、`ant_maas.wasm`、`assets/`、`licenses/` 与许可声明。推送 `v*` tag 会触发[发布工作流](.github/workflows/wasm-release.yml)。

## 清单

- 包 ID：`ant-maas-agent2api`
- Provider ID：`ant-maas`
- ABI：`1`，protocol：`1`
- 网络白名单：`https://maas-api.antdigital.com`、`https://maas.antdigital.com`

## 许可证与第三方声明

本插件按 **AGPL-3.0-only** 分发。详见 [LICENSE](LICENSE)、[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) 与 [licenses/](licenses/)。

[English](README.md)
