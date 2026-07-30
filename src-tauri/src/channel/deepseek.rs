use crate::channel::{generic, ChannelCtx, ChannelDriver};
use crate::error::{AppError, AppResult};
use crate::models::{BalanceEntry, BalanceInfo, ChannelKind, RemoteModel};

/// Claude Code / Anthropic 兼容默认 Base URL。
pub const DEEPSEEK_DEFAULT_BASE_URL: &str = "https://api.deepseek.com/anthropic";

/// OpenAI 兼容与控制面（/models、/user/balance）所用的 API 根。
pub const DEEPSEEK_API_ROOT: &str = "https://api.deepseek.com";

pub struct DeepSeekDriver;

impl ChannelDriver for DeepSeekDriver {
    fn kind(&self) -> ChannelKind {
        ChannelKind::DeepSeek
    }

    fn default_base_url(&self) -> &'static str {
        DEEPSEEK_DEFAULT_BASE_URL
    }

    fn supports_balance(&self) -> bool {
        true
    }
}

/// 从 Provider Base URL 还原 DeepSeek API 根（去掉 `/anthropic`、`/v1` 等后缀）。
pub fn api_root(base_url: &str) -> String {
    let mut s = base_url.trim().trim_end_matches('/');
    if s.is_empty() {
        return DEEPSEEK_API_ROOT.to_string();
    }
    loop {
        let next = s
            .strip_suffix("/anthropic")
            .or_else(|| s.strip_suffix("/v1"))
            .map(|x| x.trim_end_matches('/'));
        match next {
            Some(n) if n != s && !n.is_empty() => s = n,
            _ => break,
        }
    }
    if s.is_empty() {
        DEEPSEEK_API_ROOT.to_string()
    } else {
        s.to_string()
    }
}

/// `GET {api_root}/models`
pub async fn list_models(ctx: &ChannelCtx<'_>) -> AppResult<Vec<RemoteModel>> {
    let url = format!("{}/models", api_root(&ctx.provider.base_url));
    generic::list_openai_models_at(ctx.http, &url, ctx.api_key).await
}

/// `GET {api_root}/user/balance`
pub async fn fetch_balance(ctx: &ChannelCtx<'_>) -> AppResult<BalanceInfo> {
    let url = format!("{}/user/balance", api_root(&ctx.provider.base_url));
    let resp = ctx
        .http
        .get(&url)
        .bearer_auth(ctx.api_key)
        .send()
        .await
        .map_err(|e| AppError::Message(format!("DeepSeek 余额请求失败: {e}")))?;

    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| AppError::Message(format!("读取余额响应失败: {e}")))?;

    if !status.is_success() {
        return Err(AppError::Message(format!(
            "DeepSeek 余额查询 HTTP {status}: {text}"
        )));
    }

    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| AppError::Message(format!("解析余额 JSON 失败: {e}")))?;

    let is_available = value
        .get("is_available")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    let mut balances = Vec::new();
    if let Some(arr) = value.get("balance_infos").and_then(|v| v.as_array()) {
        for item in arr {
            balances.push(BalanceEntry {
                currency: item
                    .get("currency")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                total_balance: item
                    .get("total_balance")
                    .and_then(|v| v.as_str())
                    .unwrap_or("0")
                    .to_string(),
                granted_balance: item
                    .get("granted_balance")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                topped_up_balance: item
                    .get("topped_up_balance")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
            });
        }
    }

    Ok(BalanceInfo {
        is_available,
        balances,
        raw_message: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn api_root_strips_anthropic_and_v1() {
        assert_eq!(
            api_root("https://api.deepseek.com/anthropic"),
            "https://api.deepseek.com"
        );
        assert_eq!(
            api_root("https://api.deepseek.com/anthropic/"),
            "https://api.deepseek.com"
        );
        assert_eq!(
            api_root("https://api.deepseek.com/anthropic/v1"),
            "https://api.deepseek.com"
        );
        assert_eq!(
            api_root("https://api.deepseek.com/v1"),
            "https://api.deepseek.com"
        );
        assert_eq!(
            api_root("https://api.deepseek.com"),
            "https://api.deepseek.com"
        );
        assert_eq!(api_root(""), DEEPSEEK_API_ROOT);
    }
}
