# 墨宝（mobook）Agent2API 插件（社区自维护版）

上游原作者已删库停止维护，本仓库承接 `agent2api-wasm-mobook`（Provider ID：`mobook-claw`）的后续维护。
基于原作者归档代码 `0.1.57` 重建，本地自维护版本号从 **`0.0.1`** 起独立演进。

## 当前版本：0.0.1

- **修复每日签到报 `Illegal authorization`**：上游网关校验请求体（body）里的 `_userId` 用于核对会话归属，原 0.1.57 只在 URL query 里带 `_userId`、请求体里漏了 `_userId`，导致 `getUserCheckinActivity` 与 `dailyCheckin` 全部返回 HTTP 200 + `code:401 Illegal authorization`（宿主报 `checkin_query_failed`）。已在 `checkin_claim()` 的查询与领取请求体中补上 `_userId`。
- 包含 0.1.57 原有全部能力：OpenAI 兼容对话透传、模型目录、每日签到领墨滴、每日活跃对话与成长任务领奖。
- 上游基址：`https://api-gateway.shuwenda.com`（对话默认 `https://autoroute.mobook.me/v1`）。

## 目录结构

- `Cargo.toml` / `pack.json` / `wasm.json`：版本号保持三处同步（当前 `0.0.1`）。
- `src/`：Rust WASM 插件源码（自带 `reasoning_replay.rs` / `upstream_error.rs` / `growth_actions.rs`）。
- `assets/logo.svg`：插件图标。
- `dist/`：编译产物与发布安装包 `agent2api-wasm-mobook-<version>-wasm32-unknown-unknown.zip`（附 `.sha256`）。
- `docs/build-and-deploy.md`、`docs/changelog.md`：构建发布清单与版本记录。

## 构建与打包

参考 [`docs/build-and-deploy.md`](docs/build-and-deploy.md)。在仓库根 workspace 内执行：

```bash
CARGO_TARGET_DIR=D:/a2a_build/mobook-target   cargo build --release --target wasm32-unknown-unknown -p agent2api-wasm-mobook
```

打包后的 zip 根目录平铺放 `pack.json`、`wasm.json`、`mobook.wasm`、`assets/logo.svg`、`licenses/`。

## 自动收录与安装

本仓库按社区插件约定发布：
- 仓库根包含 `pack.json` / `wasm.json`；
- 添加 GitHub Topic `agent2api-plugin`；
- 发布 GitHub Release，tag 命名 `v0.0.1`（`v` + 版本号），并上传资产 `agent2api-wasm-mobook-0.0.1-wasm32-unknown-unknown.zip` 与 `.sha256`。

在 Agent2API 中可通过「插件 → 更多操作 → 从 GitHub 仓库安装」填写本仓库地址安装，或通过本地 zip 导入。若本机曾安装过旧版 `0.1.57`，从本地 zip 导入 `0.0.1` 可直接覆盖并保留原有账号数据（Provider ID `mobook-claw` 未变）。

## 许可证

`AGPL-3.0-only`，与宿主共享 SDK `vendor/agent2api-wasm-sdk` 保持一致。
