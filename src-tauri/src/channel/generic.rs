use super::ChannelCtx;
use crate::error::{AppError, AppResult};
use crate::models::RemoteModel;

/// 按完整 models URL 拉取并解析 OpenAI 兼容模型列表。
pub async fn list_openai_models_at(ctx: &ChannelCtx<'_>, url: &str) -> AppResult<Vec<RemoteModel>> {
    let resp = ctx
        .http
        .get(url)
        .bearer_auth(ctx.api_key)
        .headers(super::request_headers(&ctx.provider.request_headers, None)?)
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
            if matches!(
                ctx.provider.channel_kind,
                Some(
                    crate::models::ChannelKind::OpencodeGo
                        | crate::models::ChannelKind::OpencodeZen
                )
            ) && item
                .get("type")
                .and_then(|v| v.as_str())
                .is_some_and(|kind| kind != "chat")
            {
                continue;
            }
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
