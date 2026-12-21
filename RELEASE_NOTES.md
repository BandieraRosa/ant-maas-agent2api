## 核心更新

1. 修复：`classify` RPC 改按宿主 `ErrorClass` 封闭四档契约（`quota_limited` / `token_expired` / `content_blocked` / `fatal`）返回，并补全 `message`、`upstream_code`、`reset_at` 字段。此前返回的 `quota` / `rate_limit` / `auth` / `transient` / `upstream` 无法被宿主解析，会导致上游错误原文丢失且额度/限流错误不触发账号冷却轮换。
2. 修复：模型目录 `NON_CHAT` 过滤规则补入 `decision` 与 `medguard`，移出 5 个非对话模型（`lingdt-decision-1.0`、`lingdt-decision-1.1-4b`、`lingdt-decision-1.1-27b`、`lingdt-decision-vl-1.0-4b`、`lingsante-medguard-4b`）；同系 `lingdt-3.0-flash` 与 `lingsante-3.1-*` 不受影响。

## 其他更新

1. 修复：`detail()` 兼容宿主传入的纯字符串非 JSON 错误体；`upstream_code()` 兼容 `upstreamCode` / `upstream_code` / 数字字符串 `code`；`reset_at()` 仅透传合法毫秒时间戳。
2. 修复：收紧额度关键词判定（避免 `403 Insufficient permissions` 或参数不足被误判为额度错误），并补齐三条内容策略拦截文案的 `content_blocked` 判定与 `200` 流式错误帧归类。
3. 更新：README 错误分类与过滤说明同步；单测覆盖四档契约与非对话模型过滤。
4. 版本：0.2.0 → 0.2.1
