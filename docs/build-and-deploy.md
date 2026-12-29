# 构建与发布清单（墨宝）

## 1. 工具链
- cargo / rustup：`E:/bald/tools/rust/cargo/bin`（`wasm32-unknown-unknown` target 已安装）。
- SDK：仓库根共享 `vendor/agent2api-wasm-sdk`（`../../vendor/agent2api-wasm-sdk`）。

## 2. 版本号三处同步
- `Cargo.toml` `version`
- `pack.json` `version`
- `docs/changelog.md` 与 `README.md`

## 3. 编译与自检
```bash
cd "E:/project/agent2api-plugin"
CARGO_TARGET_DIR=D:/a2a_build/mobook-target   cargo build --release --target wasm32-unknown-unknown -p agent2api-wasm-mobook
```
产物：`D:/a2a_build/mobook-target/wasm32-unknown-unknown/release/agent2api_wasm_mobook.wasm`

自检（`wasi` 计数须为 0，`a2a_call` 计数须为 1）：
```bash
python -c "d=open(r'D:/a2a_build/mobook-target/wasm32-unknown-unknown/release/agent2api_wasm_mobook.wasm','rb').read(); print(len(d), d.count(b'wasi'), d.count(b'a2a_call'))"
```

## 4. 打包
1. `dist/` 下准备 `pkg/`：`pack.json`、`wasm.json`、`mobook.wasm`（由上述产物改名复制）、`assets/logo.png`、`licenses/agent2api-wasm-sdk-AGPL-3.0.txt`。
2. 将 `pkg/` 内全部文件按相对路径压入 ZIP 根（不套外层目录）：
   `dist/agent2api-wasm-mobook-<version>-wasm32-unknown-unknown.zip`
3. 生成同名 `.sha256` 文件（`<sha256_hex>  <zip文件名>
`）。

## 5. 发布标签（供自动收录与更新）
- GitHub 仓库根需含 `pack.json` / `wasm.json`，仓库公开并带 Topic `agent2api-plugin`。
- 发布 tag：`v<version>`（例如 `v0.0.1`），GitHub Release 附件上传上述 `.zip`（及 `.sha256`）。
- 安装时插件包名附件匹配规则：`*-wasm32-unknown-unknown.zip`（包体 ≤ 24 MiB、wasm ≤ 16 MiB、零 WASI 导入）。
