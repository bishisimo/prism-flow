use serde_json::{Map, Value};

/// 语义角色：不绑定任何厂商 API 的 role 字面量。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Role {
    /// 对应 OpenAI `developer`/`system`；Anthropic 顶层 `system`。
    Instruction,
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone)]
pub enum ContentPart {
    Text(String),
    ImageUrl(String),
}

#[derive(Debug, Clone)]
pub enum ContentIr {
    Text(String),
    Parts(Vec<ContentPart>),
    Null,
}

impl ContentIr {
    pub fn as_text(&self) -> String {
        match self {
            ContentIr::Text(s) => s.clone(),
            ContentIr::Null => String::new(),
            ContentIr::Parts(parts) => parts
                .iter()
                .filter_map(|p| match p {
                    ContentPart::Text(t) => Some(t.as_str()),
                    ContentPart::ImageUrl(_) => None,
                })
                .collect::<Vec<_>>()
                .join(""),
        }
    }

    pub fn is_empty(&self) -> bool {
        match self {
            ContentIr::Null => true,
            ContentIr::Text(s) => s.is_empty(),
            ContentIr::Parts(parts) => parts.iter().all(|p| match p {
                ContentPart::Text(t) => t.is_empty(),
                ContentPart::ImageUrl(u) => u.is_empty(),
            }),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ToolCallIr {
    pub id: String,
    pub name: String,
    pub arguments: String,
}

#[derive(Debug, Clone)]
pub struct MessageIr {
    pub role: Role,
    pub content: ContentIr,
    pub tool_calls: Vec<ToolCallIr>,
    pub tool_call_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ToolIr {
    pub name: String,
    pub description: String,
    pub parameters: Value,
}

#[derive(Debug, Clone)]
pub struct RequestIr {
    pub model: String,
    pub messages: Vec<MessageIr>,
    pub tools: Vec<ToolIr>,
    pub stream: bool,
    pub max_tokens: Option<u64>,
    pub extras: Map<String, Value>,
}

#[derive(Debug, Clone, Default)]
pub struct UsageIr {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FinishReason {
    Stop,
    Length,
    ToolCalls,
    Other(String),
}

#[derive(Debug, Clone)]
pub struct ResponseIr {
    pub id: String,
    pub model: String,
    pub content: ContentIr,
    pub tool_calls: Vec<ToolCallIr>,
    pub finish_reason: FinishReason,
    pub usage: UsageIr,
}

/// 流式语义事件：出站解码 → 入站编码，避免协议间字节双跳。
#[derive(Debug, Clone)]
pub enum StreamEvent {
    MessageStart,
    TextDelta(String),
    ToolCallStart {
        index: u32,
        id: String,
        name: String,
    },
    ToolCallArgumentsDelta {
        index: u32,
        arguments: String,
    },
    MessageEnd {
        finish_reason: FinishReason,
    },
    Usage(UsageIr),
    #[allow(dead_code)]
    Error {
        message: String,
    },
}

/// 发给上游的 HTTP 请求。
#[derive(Debug, Clone)]
pub struct UpstreamRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// 客户端入站协议形状（决定响应/错误格式）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientShape {
    ChatCompletions,
    Responses,
    AnthropicMessages,
}
