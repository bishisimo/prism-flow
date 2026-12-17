# Prism Flow

本地 AI 编码工具代理与控制平面（Tauri 2 + Vue 3 + Rust）。

统一管理 Claude Code、Codex 等客户端对 LLM 的调用，支持多 Provider 配置、OpenAI / Anthropic 协议代理、模型代理选路，以及 Chat / Responses API 双向整流。

## 环境准备

- [Rust](https://rustup.rs/)（stable）
- [Bun](https://bun.sh/)
- macOS：Xcode Command Line Tools（`xcode-select --install`）

## 开发

```bash
bun install
bun tauri dev
```

## 安装

```bash
bun tauri build
```

产物在 `src-tauri/target/release/bundle/`（如 `.app` / `.dmg`）。

## 功能

- 本地 Gateway（默认 `http://127.0.0.1:8787`）
- Provider 增删改查、连通性测试
- **模型代理**：公开模型 ID → 上游 Provider / 型号候选（可主备）
- **客户端门面**：按 Codex / Claude Code 映射可见模型名
- API Key 存于本机 Stronghold 加密快照（可选：主密码记入系统钥匙串以便自动解锁）
- OpenAI `/v1/chat/completions` 直通或整流至 Anthropic 上游
- **Codex `/v1/responses`**：Responses API ↔ Chat Completions 整流（含流式）
- Anthropic `/anthropic/v1/messages` 直通或整流至 OpenAI 上游
- **完整流式整流**：OpenAI SSE ↔ Anthropic SSE ↔ Responses SSE 双向转换（含 tool_calls / tool_use）
- 请求日志（含 workspace / token 用量）
- **Token 用量统计**：按 Provider / 模型 / Client / 日汇总
- **客户端集成**：控制台提供安装按钮，自动写入 Claude Code / Codex 本地配置

## 客户端接入

打开控制台 →「客户端集成」，点击对应安装按钮即可自动完成接入：

- **安装 Claude Code 集成**：写入 `~/.claude/settings.json`（Gateway 地址与认证）
- **安装 Codex 集成**：写入 `~/.codex/config.toml` 的 `[model_providers.prism-flow]`，并将 `model_provider` 指向它

页面会显示已安装状态；Gateway 地址变更后可点「重新安装」更新配置。接入后在「模型代理」配置客户端可见模型与上游候选。

## 模型代理选路

在 UI「模型代理」页分别为 Codex 和 Claude Code 配置可见名：指向一个注册表模型，或一个用于回退的混合组。每个客户端只列出自己已绑定并发布的名字。

选路依据：

1. 请求体中的 `model` 命中该客户端的可见名
2. 可见名绑定的注册表模型，或其混合组里的目标（按优先级）
3. 未命中时，若设置里指定了透传渠道，则把请求模型名原样交给该 Provider

客户端可通过 HTTP Header 传递观测上下文（大小写不敏感，不参与选路）：

```http
X-Prism-Flow-Client: claude-code
X-Prism-Flow-Workspace: /Users/you/src/my-project
```

`Client` 取值：`codex`、`claude-code`。

## Gateway 自检

**应用内**：控制台 →「运行自检」，可选「包含上游 Provider 连通性测试」。

**终端**：

```bash
# 基础自检（Gateway、端点、配置、路由）
curl -sS http://127.0.0.1:8787/v1/diagnostics | jq .

# 含上游 Provider 连通性
curl -sS 'http://127.0.0.1:8787/v1/diagnostics?upstream=true' | jq .

# 健康检查
curl -sS http://127.0.0.1:8787/health | jq .
```

控制台「复制 curl 命令」可一次性复制全部探针命令（含路由探针，会实际调用 LLM，请谨慎使用）。

## Gateway 端点

| 端点 | 说明 |
|------|------|
| `GET /health` | 健康检查 |
| `GET /v1/diagnostics` | 自检报告（`?upstream=true` 含上游连通性） |
| `GET /v1/models` | Codex 门面里已发布的可见模型 |
| `POST /v1/chat/completions` | OpenAI Chat Completions |
| `POST /v1/responses` | OpenAI Responses API（Codex） |
| `POST /anthropic/v1/messages` | Anthropic Messages（Claude Code） |
