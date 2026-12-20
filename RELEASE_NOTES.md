## 首个版本 0.1.0

1. 新增：蚂蚁数科 MaaS（DTMaaS）提供商插件 —— MaaS API Key 登录、OpenAI 兼容 Chat Completions 对话透传（流式 / 非流式）、在线模型目录。
2. 模型目录：主源 Anthropic 兼容 `GET /v1/models`（展示名、输入 Token 上限、游标分页），回落 OpenAI 兼容 `GET /compatible-mode/v1/models`；两者均带 `withPrice=true`，阶梯定价只作上游元数据保留；按 ID 剔除图像 / 视频 / 语音 / 向量 / 重排序模型。
3. 错误分类：兼容 OpenAI 与 Anthropic 两种错误体，401/403 → 需重新登录，429 → 限流，5xx → 可重试瞬态错误。
4. 额度：平台没有用 API Key 查询 Credits 的接口，插件不提供额度读数，也不补零。
5. 网络白名单仅 `https://maas-api.antdigital.com`；`wasm.json` 保持 `verified: false`，未经真实账号全链路验收。
