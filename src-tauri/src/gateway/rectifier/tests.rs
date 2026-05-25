#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::gateway::rectifier::openai_to_anthropic_stream::OpenAiToAnthropicStream;
    use crate::gateway::rectifier::request::anthropic_to_openai_request;
    use crate::gateway::rectifier::response::openai_to_anthropic_response;
    use crate::gateway::rectifier::responses_request::responses_to_chat_completions;
    use crate::gateway::rectifier::responses_response::chat_completions_to_responses;
    use crate::gateway::rectifier::responses_stream::ChatToResponsesStream;
    use crate::gateway::rectifier::sse::SseBuffer;

    #[test]
    fn anthropic_request_converts_tool_result() {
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

        let out = anthropic_to_openai_request(&body, "gpt-4o", false).unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&out).unwrap();
        let messages = parsed["messages"].as_array().unwrap();
        assert_eq!(messages[0]["role"], "tool");
        assert_eq!(messages[0]["tool_call_id"], "toolu_123");
    }

    #[test]
    fn openai_stream_to_anthropic_events() {
        let mut transformer = OpenAiToAnthropicStream::new("gpt-4o".into());
        let chunk = b"data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\n";
        let events = transformer.push_chunk(chunk);
        assert!(events.iter().any(|e| e.contains("message_start")));
        assert!(events.iter().any(|e| e.contains("text_delta")));

        let done = b"data: [DONE]\n\n";
        let close = transformer.push_chunk(done);
        assert!(close.iter().any(|e| e.contains("message_stop")));
    }

    #[test]
    fn openai_response_to_anthropic_message() {
        let openai = json!({
            "id": "chatcmpl-abc",
            "choices": [{
                "message": {
                    "role": "assistant",
                    "content": "hello"
                },
                "finish_reason": "stop"
            }],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5}
        });

        let out = openai_to_anthropic_response(openai.to_string().as_bytes(), "gpt-4o").unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&out).unwrap();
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
    fn responses_request_converts_string_input() {
        let body = json!({
            "model": "gpt-4o",
            "input": "hello",
            "max_output_tokens": 512,
            "stream": true
        });

        let out = responses_to_chat_completions(&body, "gpt-4o", true).unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(parsed["model"], "gpt-4o");
        assert_eq!(parsed["stream"], true);
        assert_eq!(parsed["messages"][0]["content"], "hello");
    }

    #[test]
    fn chat_response_converts_to_responses_shape() {
        let openai = json!({
            "id": "chatcmpl-abc",
            "choices": [{
                "message": {
                    "role": "assistant",
                    "content": "hello from chat"
                },
                "finish_reason": "stop"
            }],
            "usage": {"prompt_tokens": 3, "completion_tokens": 5}
        });

        let out = chat_completions_to_responses(openai.to_string().as_bytes(), "gpt-4o").unwrap();
        let parsed: serde_json::Value = serde_json::from_slice(&out).unwrap();
        assert_eq!(parsed["object"], "response");
        assert_eq!(parsed["output"][0]["type"], "message");
        assert_eq!(parsed["output"][0]["content"][0]["text"], "hello from chat");
    }

    #[test]
    fn chat_stream_to_responses_events() {
        let mut transformer = ChatToResponsesStream::new("gpt-4o".into());
        let chunk = b"data: {\"choices\":[{\"delta\":{\"content\":\"Hi\"}}]}\n\n";
        let events = transformer.push_chunk(chunk);
        assert!(events.iter().any(|e| e.contains("response.created")));
        assert!(events.iter().any(|e| e.contains("response.output_text.delta")));
    }
}
