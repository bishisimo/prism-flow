use crate::channel::ChannelCtx;
use crate::error::{AppError, AppResult};
use crate::models::RemoteModel;

fn models_url(base_url: &str) -> String {
    let trimmed = base_url.trim_end_matches('/');
    if trimmed.ends_with("/v1") {
        format!("{trimmed}/models")
    } else {
        // DeepSeek 等根路径也提供 /models；同时兼容已带 /v1 的配置
        format!("{trimmed}/models")
    }
}

/// 通用 OpenAI 兼容 `GET .../models`。
pub async fn list_openai_models(ctx: &ChannelCtx<'_>) -> AppResult<Vec<RemoteModel>> {
    let url = models_url(&ctx.provider.base_url);
    let resp = ctx
        .http
        .get(&url)
        .bearer_auth(ctx.api_key)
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
