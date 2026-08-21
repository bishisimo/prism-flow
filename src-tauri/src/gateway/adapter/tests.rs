use serde_json::{json, Value};

use crate::gateway::adapter::ir::{ClientShape, Role, StreamEvent};
use crate::gateway::adapter::sse::{SseBuffer, SseDataLine};
use crate::gateway::adapter::stream::{
    AnthropicStreamDecoder, ChatStreamEncoder, OpenAiStreamDecoder, ResponsesStreamEncoder,
};
use crate::gateway::adapter::{
    inbound_for_shape, outbound_for_protocol, StreamDecoder, StreamEncoder,
};
use crate::models::ProviderProtocol;

#[test]
fn responses_developer_becomes_instruction_then_openai_system() {
    let inbound = inbound_for_shape(ClientShape::Responses);
    let body = json!({
        "model": "gpt-4o",
        "input": [
            {
                "type": "message",
                "role": "developer",
                "content": [{"type": "input_text", "text": "be concise"}]
            },
            {
                "type": "message",
                "role": "user",
                "content": [{"type": "input_text", "text": "hello"}]
            }
        ]
    });
    let ir = inbound.decode_request(&body).unwrap();
    assert_eq!(ir.messages[0].role, Role::Instruction);
    assert_eq!(ir.messages[0].content.as_text(), "be concise");
    assert_eq!(ir.messages[1].role, Role::User);

    let outbound = outbound_for_protocol(&ProviderProtocol::OpenAiCompatible);
    let upstream = outbound
        .encode_request(&ir, "https://api.example.com/v1", "key")
        .unwrap();
    let parsed: Value = serde_json::from_slice(&upstream.body).unwrap();
    assert_eq!(parsed["messages"][0]["role"], "system");
    assert_eq!(parsed["messages"][0]["content"], "be concise");
    assert_eq!(parsed["messages"][1]["role"], "user");
}

#[test]
fn responses_developer_becomes_anthropic_top_level_system() {
    let inbound = inbound_for_shape(ClientShape::Responses);
    let body = json!({
        "model": "gpt-4o",
        "input": [
            {
                "type": "message",
                "role": "developer",
                "content": [{"type": "input_text", "text": "follow the rules"}]
            },
            {
                "type": "message",
                "role": "user",
                "content": "hi"
            }
        ]
    });
    let mut ir = inbound.decode_request(&body).unwrap();
    ir.model = "claude-sonnet-4".into();

    let outbound = outbound_for_protocol(&ProviderProtocol::AnthropicCompatible);
    let upstream = outbound
        .encode_request(&ir, "https://api.anthropic.com", "key")
        .unwrap();
    let parsed: Value = serde_json::from_slice(&upstream.body).unwrap();
    assert_eq!(parsed["system"], "follow the rules");
    let messages = parsed["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["role"], "user");
    assert!(messages
        .iter()
        .all(|m| m["role"] != "developer" && m["role"] != "system"));
}

#[test]
fn chat_developer_role_decodes_to_instruction() {
    let inbound = inbound_for_shape(ClientShape::ChatCompletions);
    let body = json!({
        "model": "gpt-4o",
        "messages": [
            {"role": "developer", "content": "rules"},
            {"role": "user", "content": "hi"}
        ]
    });
    let ir = inbound.decode_request(&body).unwrap();
    assert_eq!(ir.messages[0].role, Role::Instruction);

    let outbound = outbound_for_protocol(&ProviderProtocol::OpenAiCompatible);
    let upstream = outbound
        .encode_request(&ir, "https://api.example.com/v1", "key")
        .unwrap();
    let parsed: Value = serde_json::from_slice(&upstream.body).unwrap();
    assert_eq!(parsed["messages"][0]["role"], "system");
}

#[test]
fn anthropic_system_field_decodes_to_instruction() {
    let inbound = inbound_for_shape(ClientShape::AnthropicMessages);
    let body = json!({
        "model": "claude-sonnet-4",
        "max_tokens": 1024,
        "system": "be helpful",
        "messages": [{"role": "user", "content": "hi"}]
    });
    let ir = inbound.decode_request(&body).unwrap();
    assert_eq!(ir.messages[0].role, Role::Instruction);
    assert_eq!(ir.messages[0].content.as_text(), "be helpful");
}

#[test]
fn anthropic_tool_result_roundtrip_via_openai_outbound() {
    let inbound = inbound_for_shape(ClientShape::AnthropicMessages);
    let body = json!({
        "model": "claude-sonnet-4",
        "max_tokens": 1024,
        "messages": [{
            "role": "user",
            "content": [{
                "type": "tool_result",
                "tool_use_id": "toolu_123",
                "content": "ok"
            }]
        }]
    });
    let ir = inbound.decode_request(&body).unwrap();
    assert_eq!(ir.messages[0].role, Role::Tool);
    assert_eq!(ir.messages[0].tool_call_id.as_deref(), Some("toolu_123"));

    let outbound = outbound_for_protocol(&ProviderProtocol::OpenAiCompatible);
    let upstream = outbound
        .encode_request(&ir, "https://api.example.com/v1", "key")
        .unwrap();
    let parsed: Value = serde_json::from_slice(&upstream.body).unwrap();
    assert_eq!(parsed["messages"][0]["role"], "tool");
    assert_eq!(parsed["messages"][0]["tool_call_id"], "toolu_123");
}

#[test]
fn response_ir_encodes_to_responses_shape() {
    use crate::gateway::adapter::ir::{ContentIr, FinishReason, ResponseIr, UsageIr};

    let inbound = inbound_for_shape(ClientShape::Responses);
    let resp = ResponseIr {
        id: "chatcmpl-abc".into(),
        model: "gpt-4o".into(),
        content: ContentIr::Text("hello from chat".into()),
        tool_calls: Vec::new(),
        finish_reason: FinishReason::Stop,
        usage: UsageIr {
            input_tokens: 3,
            output_tokens: 5,
        },
    };
    let out = inbound.encode_response(&resp).unwrap();
    let parsed: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(parsed["object"], "response");
    assert_eq!(parsed["output"][0]["type"], "message");
    assert_eq!(parsed["output"][0]["content"][0]["text"], "hello from chat");
}

#[test]
fn openai_response_encodes_to_anthropic_shape() {
    use crate::gateway::adapter::inbound::chat::response_ir_from_openai;

    let openai = json!({
        "id": "chatcmpl-abc",
        "choices": [{
            "message": {"role": "assistant", "content": "hello"},
            "finish_reason": "stop"
        }],
        "usage": {"prompt_tokens": 10, "completion_tokens": 5}
    });
    let ir = response_ir_from_openai(openai.to_string().as_bytes(), "gpt-4o").unwrap();
    let inbound = inbound_for_shape(ClientShape::AnthropicMessages);
    let out = inbound.encode_response(&ir).unwrap();
    let parsed: Value = serde_json::from_slice(&out).unwrap();
    assert_eq!(parsed["type"], "message");
    assert_eq!(parsed["content"][0]["text"], "hello");
}

#[test]
fn sse_buffer_handles_partial_lines() {
    let mut buf = SseBuffer::default();
    let a = buf.push(b"data: {\"a\":");
    assert!(a.is_empty());
    let b = buf.push(b"1}\n\n");
    assert_eq!(b.len(), 1);
}

#[test]
fn openai_stream_to_anthropic_via_stream_events() {
    let mut decoder = OpenAiStreamDecoder::new("gpt-4o".into());
    let mut encoder = ChatStreamEncoder::new("gpt-4o".into());
    // smoke: OpenAI chunk → events → chat frames still work
    let chunk = b"data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\n";
    let events = decoder.push_chunk(chunk);
    let mut frames = Vec::new();
    for ev in &events {
        frames.extend(encoder.encode(ev));
    }
    assert!(frames.iter().any(|e| e.contains("Hi")));
}

#[test]
fn openai_stream_to_anthropic_client_frames() {
    use crate::gateway::adapter::stream::AnthropicStreamEncoder;

    let mut decoder = OpenAiStreamDecoder::new("gpt-4o".into());
    let mut encoder = AnthropicStreamEncoder::new("gpt-4o".into());
    let chunk = b"data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\n";
    let events = decoder.push_chunk(chunk);
    let mut frames = Vec::new();
    for ev in &events {
        frames.extend(encoder.encode(ev));
    }
    assert!(frames.iter().any(|e| e.contains("message_start")));
    assert!(frames.iter().any(|e| e.contains("text_delta")));
}

#[test]
fn anthropic_stream_to_responses_via_stream_events() {
    let mut decoder = AnthropicStreamDecoder::new("claude".into());
    let mut encoder = ResponsesStreamEncoder::new("claude".into());
    let start =
        br#"data: {"type":"message_start","message":{"id":"msg_1","role":"assistant","content":[]}}

"#;
    let delta = br#"data: {"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"Hi"}}

"#;
    let mut frames = Vec::new();
    for ev in decoder.push_chunk(start) {
        frames.extend(encoder.encode(&ev));
    }
    for ev in decoder.push_chunk(delta) {
        frames.extend(encoder.encode(&ev));
    }
    assert!(frames.iter().any(|e| e.contains("response.created")));
    assert!(frames
        .iter()
        .any(|e| e.contains("response.output_text.delta")));
}

#[test]
fn responses_to_openai_strips_responses_only_extras() {
    let inbound = inbound_for_shape(ClientShape::Responses);
    let body = json!({
        "model": "gpt-4o",
        "input": "hi",
        "previous_response_id": "resp_old",
        "store": false,
        "temperature": 0.2
    });
    let ir = inbound.decode_request(&body).unwrap();
    let outbound = outbound_for_protocol(&ProviderProtocol::OpenAiCompatible);
    let upstream = outbound
        .encode_request(&ir, "http://127.0.0.1:3000", "key")
        .unwrap();
    assert_eq!(upstream.url, "http://127.0.0.1:3000/v1/chat/completions");
    let parsed: Value = serde_json::from_slice(&upstream.body).unwrap();
    assert!(parsed.get("previous_response_id").is_none());
    assert!(parsed.get("store").is_none());
    assert_eq!(parsed["temperature"], 0.2);
}

#[test]
fn anthropic_merges_consecutive_tool_results_into_one_user() {
    let inbound = inbound_for_shape(ClientShape::Responses);
    let body = json!({
        "model": "claude",
        "input": [
            {"type": "function_call_output", "call_id": "c1", "output": "one"},
            {"type": "function_call_output", "call_id": "c2", "output": "two"},
            {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "continue"}]}
        ]
    });
    let ir = inbound.decode_request(&body).unwrap();
    let outbound = outbound_for_protocol(&ProviderProtocol::AnthropicCompatible);
    let upstream = outbound
        .encode_request(&ir, "http://host:3000", "key")
        .unwrap();
    assert_eq!(upstream.url, "http://host:3000/v1/messages");
    let parsed: Value = serde_json::from_slice(&upstream.body).unwrap();
    let messages = parsed["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0]["role"], "user");
    let content = messages[0]["content"].as_array().unwrap();
    assert_eq!(content.len(), 3);
    assert_eq!(content[0]["type"], "tool_result");
    assert_eq!(content[1]["type"], "tool_result");
    assert_eq!(content[2]["type"], "text");
}

#[test]
fn responses_stream_completed_includes_output_text() {
    let mut encoder = ResponsesStreamEncoder::new("m".into());
    let mut frames = Vec::new();
    for ev in [
        StreamEvent::MessageStart,
        StreamEvent::TextDelta("hi".into()),
        StreamEvent::MessageEnd {
            finish_reason: crate::gateway::adapter::ir::FinishReason::Stop,
        },
    ] {
        frames.extend(encoder.encode(&ev));
    }
    assert!(frames
        .iter()
        .any(|f| f.contains("response.output_text.done")));
    assert!(frames
        .iter()
        .any(|f| f.contains("response.output_item.done")));
    let completed = frames
        .iter()
        .find(|f| f.contains("response.completed"))
        .expect("completed");
    assert!(completed.contains("\"text\":\"hi\""));
    assert!(!completed.contains("\"output\":[]"));
}

#[test]
fn responses_to_anthropic_merges_consecutive_function_calls() {
    let inbound = inbound_for_shape(ClientShape::Responses);
    let body = json!({
        "model": "gpt-5.6-sol",
        "instructions": "be a coding agent",
        "input": [
            {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "hi"}]},
            {"type": "function_call", "call_id": "call_1", "name": "shell", "arguments": "{\"cmd\":\"ls\"}"},
            {"type": "function_call", "call_id": "call_2", "name": "apply_patch", "arguments": "{}"},
            {"type": "function_call_output", "call_id": "call_1", "output": "ok"},
            {"type": "function_call_output", "call_id": "call_2", "output": "ok"},
            {"type": "message", "role": "user", "content": [{"type": "input_text", "text": "next"}]}
        ],
        "store": false,
        "reasoning": {"effort": "medium"},
        "parallel_tool_calls": true
    });
    let mut ir = inbound.decode_request(&body).unwrap();
    ir.model = "claude-sonnet".into();
    let outbound = outbound_for_protocol(&ProviderProtocol::AnthropicCompatible);
    let upstream = outbound
        .encode_request(&ir, "https://api.anthropic.com", "key")
        .unwrap();
    let parsed: Value = serde_json::from_slice(&upstream.body).unwrap();
    assert!(parsed.get("store").is_none());
    assert!(parsed.get("reasoning").is_none());
    assert_eq!(parsed["system"], "be a coding agent");
    let messages = parsed["messages"].as_array().unwrap();
    assert_eq!(messages[0]["role"], "user");
    let assistant = messages
        .iter()
        .find(|m| m["role"] == "assistant")
        .expect("assistant");
    let blocks = assistant["content"].as_array().unwrap();
    assert_eq!(blocks.iter().filter(|b| b["type"] == "tool_use").count(), 2);
    assert!(messages.windows(2).all(|w| w[0]["role"] != w[1]["role"]));
}

#[test]
fn anthropic_thinking_delta_becomes_text_when_no_output() {
    let mut decoder = AnthropicStreamDecoder::new("claude".into());
    let mut encoder = ResponsesStreamEncoder::new("claude".into());
    let start =
        br#"data: {"type":"message_start","message":{"id":"msg_1","role":"assistant","content":[]}}

"#;
    let think = br#"data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"plan"}}

"#;
    let stop = br#"data: {"type":"message_stop"}

"#;
    let mut frames = Vec::new();
    for chunk in [start.as_slice(), think.as_slice(), stop.as_slice()] {
        for ev in decoder.push_chunk(chunk) {
            frames.extend(encoder.encode(&ev));
        }
    }
    assert!(frames.iter().any(|e| e.contains("response.created")));
    assert!(frames.iter().any(|e| e.contains("plan")));
}

#[test]
fn same_protocol_chat_rewrites_model_and_developer_role() {
    let body = json!({
        "model": "gpt-4o",
        "messages": [
            {"role": "developer", "content": "rules"},
            {"role": "user", "content": "hi"}
        ],
        "temperature": 0.2
    });
    let out = crate::gateway::adapter::pipeline::prepare_same_protocol_body(
        ClientShape::ChatCompletions,
        &body,
        "deepseek-chat",
        true,
    );
    assert_eq!(out["model"], "deepseek-chat");
    assert_eq!(out["stream"], true);
    assert_eq!(out["messages"][0]["role"], "system");
    assert_eq!(out["messages"][1]["role"], "user");
    assert_eq!(out["temperature"], 0.2);
    assert_eq!(out["stream_options"]["include_usage"], true);
}

#[test]
fn same_protocol_anthropic_only_rewrites_model_and_stream() {
    let body = json!({
        "model": "claude-sonnet",
        "max_tokens": 1024,
        "system": "be helpful",
        "messages": [{"role": "user", "content": "hi"}]
    });
    let out = crate::gateway::adapter::pipeline::prepare_same_protocol_body(
        ClientShape::AnthropicMessages,
        &body,
        "claude-sonnet-4-20250514",
        false,
    );
    assert_eq!(out["model"], "claude-sonnet-4-20250514");
    assert_eq!(out["stream"], false);
    assert_eq!(out["system"], "be helpful");
    assert_eq!(out["messages"][0]["content"], "hi");
    assert!(out.get("stream_options").is_none());
}

#[test]
fn sse_buffer_splits_many_lines_in_one_chunk() {
    let mut buf = SseBuffer::default();
    let chunk = b"data: {\"a\":1}\n\ndata: {\"b\":2}\n\ndata: [DONE]\n\n";
    let lines = buf.push(chunk);
    assert_eq!(lines.len(), 3);
    assert!(matches!(&lines[0], SseDataLine::Json(s) if s.contains("\"a\"")));
    assert!(matches!(&lines[2], SseDataLine::Done));
}
