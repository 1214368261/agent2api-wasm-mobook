## 0.0.3

- 移除内置默认渠道参数；渠道参数改为纯用户可选设置，默认留空，留空时登录请求不携带任何渠道参数。

## 0.0.2

- 清理插件商店展示文案，发布首个公开版本 `v0.0.2`。

# 版本记录

工程：`agent2api-wasm-mobook`　插件包 ID：`agent2api-wasm-mobook`　Provider ID：`mobook-claw`

---

## 0.0.1

首个社区自维护版本（承接已删库原作者的 `0.1.57` 归档源码重建，独立版本线从 `0.0.1` 开始）。

- **修复签到报错 `Illegal authorization`（`checkin_query_failed`）**：
  - 根因：上游网关 `/activity/getUserCheckinActivity` 与 `/activity/dailyCheckin` 校验请求体（body）中的 `_userId` 与会话 token 的归属关系；0.1.57 在 `checkin_claim()` 中通过无签名的 `gateway_post()` 调用这两个接口时，只在 URL query 中带了 `_userId`，body 里只有 `userId`（camelCase，无下划线前缀）而缺少 `_userId`，上游返回 HTTP 200、`code: 401`、`message: "Illegal authorization"`。
  - 修复：在 `checkin_claim()` 的查询请求体和 `dailyCheckin` 领取请求体中都补上 `"_userId": user`（保留原有 `userId` 字段兼容）。
- 其余对话、模型目录、每日活跃对话与成长任务领奖逻辑与 0.1.57 保持一致。
- 调整插件配置默认值。
- 图标替换为官方 SVG（`assets/logo.svg`）。
