## 核心更新

1. 新增：蚂蚁数科 MaaS（DTMaaS）提供商插件 —— MaaS API Key 登录，OpenAI 兼容 Chat Completions 对话原样透传（流式 / 非流式）；Anthropic 与 Responses 协议的请求由网关归一后转发。
2. 新增：在线模型目录 —— 主源 Anthropic 兼容 `GET /v1/models`（展示名、输入 Token 上限、游标分页），回落 OpenAI 兼容 `GET /compatible-mode/v1/models`；阶梯定价只作上游元数据保留，不冒充网关定价。
3. 新增：错误分类兼容 OpenAI 与 Anthropic 两种错误体 —— 401/403 需重新登录，429 限流，5xx 可重试。
4. 优化：模型目录过滤补上按张数计价判据（`GENERATED_COUNT`），ID 规则补 `t2i` —— 真实账号验收时发现文生图模型 `wan2.6-t2i` 被当作对话模型保留；上游 `capabilities` 恒为 `null`，计价码是接口里唯一可靠的模态信号。

## 其他更新

1. 更新：模型目录按 ID 剔除图像 / 视频 / 语音 / 向量 / 重排序模型；真实账号目录（80 个）实测保留 48 个对话模型。
2. 更新：平台没有用 API Key 查询 Credits 的接口，插件不提供额度读数、也不补零；不实现签到、活动领取、生图与凭据续期。
3. 更新：网络白名单仅 `https://maas-api.antdigital.com`；已用真实账号完成单模型全链路验收（安装、账号校验、目录刷新、OpenAI / Anthropic / Responses 三种协议对话），`wasm.json` 仍保持 `verified: false`。
4. 版本：首次发布 0.1.0
