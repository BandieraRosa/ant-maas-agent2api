## 核心更新

1. 新增：额度查询（可选）—— 在账号里补填 maas.antdigital.com 的**控制台 Cookie** 后，插件读取 Token Plan for Agent 的 Credits 总额 / 剩余 / 已用与生效套餐，网关与 DSH 额度圆环因此能显示比例；没有生效 Credits 套餐时回落到按量付费账户余额（CNY，无总量）。
2. 修复：未填 Cookie 或 Cookie 失效时如实说明「读不到额度」，不把余额当作 0；Cookie 失效只影响额度，对话照常。

## 其他更新

1. 更新：登录表单增加可选的「控制台 Cookie」字段（只存账号 secret，只发往 `https://maas.antdigital.com`）；`wasm.json` 网络白名单新增 `https://maas.antdigital.com`。
2. 更新：Cookie 校验走 `/onexapi/common/spi/userInfo`，失效（HTTP 403 / errorCode 10002）时提示重新登录；额度接口是未文档化的控制台登录态接口，已在 README 如实说明。
3. 更新：新增 10 项单测（额度结构、Cookie 清洗、错误码映射、租户标识校验等），共 26 项。
4. 版本：0.1.0 → 0.2.0
