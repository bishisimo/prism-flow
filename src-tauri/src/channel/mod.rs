//! 内置渠道驱动：简化预设与控制面能力（同步模型 / 查余额）。
//! 日常请求转发不经过本模块。

mod deepseek;
mod generic;

use reqwest::Client;

use crate::error::AppResult;
use crate::models::{BalanceInfo, ChannelKind, Provider, RemoteModel};

pub use deepseek::DEEPSEEK_DEFAULT_BASE_URL;

pub struct ChannelCtx<'a> {
    pub provider: &'a Provider,
    pub api_key: &'a str,
    pub http: &'a Client,
}

/// 渠道控制面能力。
#[allow(dead_code)]
pub trait ChannelDriver: Send + Sync {
    fn kind(&self) -> ChannelKind;
    fn default_base_url(&self) -> &'static str;
    fn supports_balance(&self) -> bool {
        false
    }
}

pub fn driver_for(kind: ChannelKind) -> &'static dyn ChannelDriver {
    match kind {
        ChannelKind::DeepSeek => &deepseek::DeepSeekDriver,
    }
}

/// 内置渠道的默认 Base URL。
pub fn default_base_url(kind: ChannelKind) -> &'static str {
    driver_for(kind).default_base_url()
}

pub fn supports_balance(kind: Option<&ChannelKind>) -> bool {
    kind.map(|k| driver_for(k.clone()).supports_balance())
        .unwrap_or(false)
}

/// 从上游拉取模型列表。
/// DeepSeek 始终走 API 根 `/models`（与 Anthropic 兼容 Base URL 解耦）。
pub async fn list_remote_models(ctx: &ChannelCtx<'_>) -> AppResult<Vec<RemoteModel>> {
    match ctx.provider.channel_kind {
        Some(ChannelKind::DeepSeek) => deepseek::list_models(ctx).await,
        _ => generic::list_openai_models(ctx).await,
    }
}

/// 查询余额；无 Driver 或不支持时返回 Ok(None)。
pub async fn get_balance(ctx: &ChannelCtx<'_>) -> AppResult<Option<BalanceInfo>> {
    match ctx.provider.channel_kind {
        Some(ChannelKind::DeepSeek) => deepseek::fetch_balance(ctx).await.map(Some),
        None => Ok(None),
    }
}
