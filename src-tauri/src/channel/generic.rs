use crate::channel::ChannelCtx;
use crate::error::{AppError, AppResult};
use crate::models::RemoteModel;
use reqwest::Client;

fn models_url(base_url: &str) -> String {
    let trimmed = base_url.trim_end_matches('/');
    format!("{trimmed}/models")
}

/// 通用 OpenAI 兼容 `GET .../models`。
pub async fn list_openai_models(ctx: &ChannelCtx<'_>) -> AppResult<Vec<RemoteModel>> {
    list_openai_models_at(ctx.http, &models_url(&ctx.provider.base_url), ctx.api_key).await
}

/// 按完整 models URL 拉取并解析 OpenAI 兼容模型列表。
pub async fn list_openai_models_at(
    http: &Client,
    url: &str,
    api_key: &str,
) -> AppResult<Vec<RemoteModel>> {
    let resp = http
        .get(url)
        .bearer_auth(api_key)
        .send()
        .await
        .map_err(|e| AppError::Message(format!("拉取上游模型失败: {e}")))?;

    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| AppError::Message(format!("读取模型列表失败: {e}")))?;

    if !status.is_success() {
        return Err(AppError::Message(format!(
            "上游模型列表 HTTP {status}: {text}"
        )));
    }

    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| AppError::Message(format!("解析模型列表 JSON 失败: {e}")))?;

    let mut models = Vec::new();
    if let Some(arr) = value.get("data").and_then(|v| v.as_array()) {
        for item in arr {
            let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
                continue;
            };
            models.push(RemoteModel {
                id: id.to_string(),
                owned_by: item
                    .get("owned_by")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
            });
        }
    }

    Ok(models)
}
