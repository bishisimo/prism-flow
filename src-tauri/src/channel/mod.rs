//! 渠道控制面：拉模型、查余额。请求转发不经过这里。

mod deepseek;
mod generic;
mod headers;
mod opencode;
pub use headers::request_headers;

use reqwest::Client;

use crate::error::{AppError, AppResult};
use crate::gateway::adapter::url::normalize_openai_base;
use crate::models::{AccountInfo, ChannelKind, Provider, ProviderProtocol, RemoteModel};

pub use deepseek::DEEPSEEK_DEFAULT_BASE_URL;

pub struct ChannelCtx<'a> {
    pub provider: &'a Provider,
    pub api_key: &'a str,
    pub http: &'a Client,
}

enum Channel {
    DeepSeek,
    OpenAi,
}

impl Channel {
    fn detect(provider: &Provider) -> Option<Self> {
        match (provider.channel_kind.as_ref(), &provider.protocol) {
            (Some(ChannelKind::DeepSeek), _) => Some(Self::DeepSeek),
            (Some(ChannelKind::OpencodeGo | ChannelKind::OpencodeZen), _)
            | (_, ProviderProtocol::OpenAiCompatible | ProviderProtocol::OpenAiResponses) => {
                Some(Self::OpenAi)
            }
            _ => None,
        }
    }

    async fn list_models(self, ctx: &ChannelCtx<'_>) -> AppResult<Vec<RemoteModel>> {
        match self {
            Self::DeepSeek => deepseek::list_models(ctx).await,
            Self::OpenAi => {
                let url = models_url(ctx.provider);
                generic::list_openai_models_at(ctx, &url).await
            }
        }
    }
}

fn models_url(provider: &Provider) -> String {
    let base = match provider.channel_kind {
        Some(ChannelKind::OpencodeGo | ChannelKind::OpencodeZen) => {
            opencode::control_base(&provider.base_url)
        }
        _ => normalize_openai_base(&provider.base_url),
    };
    format!("{base}/models")
}

pub fn default_base_url(kind: ChannelKind) -> &'static str {
    match kind {
        ChannelKind::DeepSeek => DEEPSEEK_DEFAULT_BASE_URL,
        ChannelKind::Minimax => "https://api.minimax.cn/v1",
        ChannelKind::Kimi => "https://api.moonshot.cn/v1",
        ChannelKind::Mimo => "https://api.xiaomimimo.com/v1",
        ChannelKind::Bailian => "https://dashscope.aliyuncs.com/compatible-mode/v1",
        ChannelKind::Siliconflow => "https://api.siliconflow.cn/v1",
        ChannelKind::OpencodeGo => "https://opencode.ai/inference/go/openai/v1",
        ChannelKind::OpencodeZen => "https://opencode.ai/inference/openai/v1",
        ChannelKind::OpenAi => "https://api.openai.com/v1",
        ChannelKind::OpenRouter => "https://openrouter.ai/api/v1",
        ChannelKind::Anthropic => "https://api.anthropic.com/v1",
    }
}

pub fn supports_model_sync(provider: &Provider) -> bool {
    Channel::detect(provider).is_some()
}

pub fn supports_model_sync_kind(kind: Option<&ChannelKind>, protocol: &ProviderProtocol) -> bool {
    match (kind, protocol) {
        (Some(ChannelKind::DeepSeek | ChannelKind::OpencodeGo | ChannelKind::OpencodeZen), _) => {
            true
        }
        (_, ProviderProtocol::OpenAiCompatible | ProviderProtocol::OpenAiResponses) => true,
        _ => false,
    }
}

pub async fn list_remote_models(ctx: &ChannelCtx<'_>) -> AppResult<Vec<RemoteModel>> {
    let Some(channel) = Channel::detect(ctx.provider) else {
        return Err(AppError::Message("当前渠道不支持同步上游模型".into()));
    };
    channel.list_models(ctx).await
}

/// Billing capabilities are independent of the model protocol.
pub async fn account_info(ctx: &ChannelCtx<'_>) -> AppResult<Option<AccountInfo>> {
    match ctx.provider.channel_kind {
        Some(ChannelKind::DeepSeek) => Ok(Some(AccountInfo::Balance(
            deepseek::fetch_balance(ctx).await?,
        ))),
        Some(ChannelKind::OpencodeGo) => Ok(Some(AccountInfo::Quota {
            meters: opencode::go_usage(ctx).await?,
        })),
        _ => Ok(None),
    }
}

#[cfg(test)]
mod preset_tests {
    use super::*;

    #[test]
    fn domestic_presets_use_openai_model_discovery() {
        for id in ["minimax", "kimi", "mimo", "bailian", "siliconflow"] {
            let kind: ChannelKind = serde_json::from_value(serde_json::json!(id)).unwrap();
            assert_eq!(serde_json::to_value(&kind).unwrap(), id);
            assert!(supports_model_sync_kind(
                Some(&kind),
                &ProviderProtocol::OpenAiCompatible
            ));
            let base = default_base_url(kind);
            assert!(base.starts_with("https://"));
            assert_eq!(normalize_openai_base(base), base);
        }
    }
}
