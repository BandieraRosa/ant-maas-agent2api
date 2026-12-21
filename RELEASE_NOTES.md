## 核心更新

1. 修复：部分上游对话模型（如 `ling-3.2-air`、`minimax-m3`、`minimax-m2.7`）在 SSE 末尾返回 `finish_reason` 与 `usage` 后省略 `data: [DONE]`，导致经网关报 `502 plugin_response_started`（`辅助程序流缺少真实 [DONE]，未补成功终态`）。现在插件会跨分片只读跟踪 `finish_reason`、`[DONE]` 与错误帧，仅在**已见到 `finish_reason`、无错误帧且缺 `[DONE]`** 时补发 `data: [DONE]\n\n`（对真正中断或带错误帧的流绝不伪造成功终态）。

## 其他更新

1. 更新：SSE 状态嗅探兼容 `data:{...}` 与 `data: {...}`、`CRLF` / `LF` 跨分片截断及末尾换行不足情形，且对单个事件做 1 MiB 上界保护；`event: error` 与含 `error` 字段的 JSON 帧均阻止补发。
2. 更新：新增 4 项 SSE 终态补发单测（共 30 项）；同步中英文 README 说明。
3. 版本：0.2.1 → 0.2.2
