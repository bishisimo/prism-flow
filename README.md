# Prism Flow

本地 AI 编码工具代理与控制平面（Tauri 2 + Vue 3 + Rust）。

统一管理 Claude Code、Codex 等客户端对 LLM 的调用，支持多 Provider 配置、OpenAI / Anthropic 协议代理、项目级路由，以及 Chat / Responses API 双向整流。

## 开发

```bash
bun install
bun tauri dev
```

## 功能

- 本地 Gateway（默认 `http://127.0.0.1:8787`）
- Provider 增删改查、默认 Provider、连通性测试
- **项目级路由**：按 workspace 路径 / Git remote 匹配，为不同 client 绑定 Provider + 模型
- API Key 存储在系统钥匙串
- OpenAI `/v1/chat/completions` 直通或整流至 Anthropic 上游
- **Codex `/v1/responses`**：Responses API ↔ Chat Completions 整流（含流式）
- Anthropic `/anthropic/v1/messages` 直通或整流至 OpenAI 上游
- **完整流式整流**：OpenAI SSE ↔ Anthropic SSE ↔ Responses SSE 双向转换（含 tool_calls / tool_use）
- 请求日志（含 workspace / profile / token 用量）与客户端环境变量一键复制
- **Token 用量统计**：按 Provider / 模型 / Client / 日汇总

## 客户端接入

**Claude Code**

```bash
export ANTHROPIC_BASE_URL="http://127.0.0.1:8787/anthropic"
export ANTHROPIC_API_KEY="prism-flow-local"
```

**Codex / OpenAI 兼容客户端**

```bash
export OPENAI_BASE_URL="http://127.0.0.1:8787/v1"
export OPENAI_API_KEY="prism-flow-local"
```

Codex 默认调用 `POST /v1/responses`，Gateway 会自动整流到上游 Chat Completions 或 Anthropic Messages。

## 项目级路由

在 UI「项目路由」页配置 Profile，或通过 `config.json` 中的 `project_profiles` 定义。

匹配优先级：

1. 手动覆盖（UI「强制使用」→ `manual_profile_id`）
2. **Profile Header**（`X-Prism-Flow-Profile`，值为项目配置的 `id`，推荐）
3. 精确路径（`exact_path`）
4. 路径前缀（`path_prefix`）
5. Git remote 正则（`git_remote`，执行 `git -C {workspace} remote get-url origin`）
6. 全局默认 Provider

客户端可通过 HTTP Header 传递上下文（大小写不敏感）：

```http
X-Prism-Flow-Profile: project-a
X-Prism-Flow-Client: claude-code
```

Claude Code 可在项目 `.claude/settings.json` 中通过 `ANTHROPIC_CUSTOM_HEADERS` 注入上述 Header；在 Prism Flow「项目路由」页选择项目目录并保存后，会**自动写入**该文件。路径匹配为可选兜底：

```http
X-Prism-Flow-Workspace: /Users/you/src/my-project
```

`Client` 取值：`codex`、`claude-code`、`default`（Profile 内 `bindings` 的 key）。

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
| `GET /v1/models` | 聚合已启用 Provider 的模型列表 |
| `POST /v1/chat/completions` | OpenAI Chat Completions |
| `POST /v1/responses` | OpenAI Responses API（Codex） |
| `POST /anthropic/v1/messages` | Anthropic Messages（Claude Code） |

## 设计文档

详见 [`doc/html/design.html`](doc/html/design.html)。

## 技术栈

- 前端：Vue 3、TypeScript、Vite、Bun
- 后端：Tauri 2、axum、reqwest、keyring
- 配置：`~/.config/com.aiden.prism-flow/config.json`（macOS 路径因平台而异）
