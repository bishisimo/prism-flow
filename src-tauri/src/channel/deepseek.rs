use crate::channel::{ChannelCtx, ChannelDriver};
use crate::error::{AppError, AppResult};
use crate::models::{BalanceEntry, BalanceInfo, ChannelKind};

pub const DEEPSEEK_DEFAULT_BASE_URL: &str = "https://api.deepseek.com";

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

fn root_base(base_url: &str) -> String {
    let trimmed = base_url.trim_end_matches('/');
    trimmed
        .strip_suffix("/v1")
        .unwrap_or(trimmed)
        .to_string()
}

/// `GET {root}/user/balance`
pub async fn fetch_balance(ctx: &ChannelCtx<'_>) -> AppResult<BalanceInfo> {
    let url = format!("{}/user/balance", root_base(&ctx.provider.base_url));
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
