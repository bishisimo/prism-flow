//! 把 DeepSeek 写在正文里的 DSML 工具调用提升为结构化 tool call。
//!
//! 上游若把调用以 `<｜DSML｜invoke>` 文本返回，客户端会把它当成普通输出并停止。
//! 这里识别完整调用，正文留下说明文字，参数组装成 JSON arguments。

use serde_json::Value;

use super::ir::{ContentIr, FinishReason, ResponseIr, StreamEvent, ToolCallIr};

const BAR: char = '\u{FF5C}';

#[derive(Debug)]
struct Tag {
    close: bool,
    name: String,
    attrs: Vec<(String, String)>,
    /// 标签结束后的字节位置。
    end: usize,
}

enum AtCursor {
    NotTag,
    NeedMore,
    Tag(Tag),
}

/// 流式正文过滤器。未写完的 DSML 标签留在缓冲里，避免半截标记发给客户端。
#[derive(Debug, Default)]
pub struct DsmlTextFilter {
    buf: String,
    next_index: u32,
    lifted: bool,
}

impl DsmlTextFilter {
    pub fn push(&mut self, text: &str) -> Vec<StreamEvent> {
        self.buf.push_str(text);
        self.drain(false)
    }

    pub fn finish(&mut self) -> Vec<StreamEvent> {
        self.drain(true)
    }

    pub fn lifted_any(&self) -> bool {
        self.lifted
    }

    fn drain(&mut self, eof: bool) -> Vec<StreamEvent> {
        let mut out = Vec::new();
        loop {
            match take_piece(&self.buf, eof) {
                Piece::Empty => break,
                Piece::Hold => break,
                Piece::Text(n) => {
                    let text: String = self.buf.drain(..n).collect();
                    if !text.is_empty() {
                        out.push(StreamEvent::TextDelta(text));
                    }
                }
                Piece::Skip(n) => {
                    self.buf.drain(..n);
                }
                Piece::Call { call, consumed } => {
                    self.buf.drain(..consumed);
                    let index = self.next_index;
                    self.next_index += 1;
                    self.lifted = true;
                    out.push(StreamEvent::ToolCallStart {
                        index,
                        id: call.id.clone(),
                        name: call.name.clone(),
                    });
                    if !call.arguments.is_empty() {
                        out.push(StreamEvent::ToolCallArgumentsDelta {
                            index,
                            arguments: call.arguments,
                        });
                    }
                }
            }
        }
        out
    }
}

/// 非流式响应里的 DSML 同样提升为 tool call，并在确有调用时以工具结束。
pub fn lift_response(resp: &mut ResponseIr) {
    let text = resp.content.as_text();
    if !text.contains("DSML") {
        return;
    }
    let mut filter = DsmlTextFilter::default();
    let events = {
        let mut ev = filter.push(&text);
        ev.extend(filter.finish());
        ev
    };
    if !filter.lifted {
        return;
    }
    let mut kept = String::new();
    for ev in events {
        match ev {
            StreamEvent::TextDelta(text) => kept.push_str(&text),
            StreamEvent::ToolCallStart { id, name, .. } => {
                resp.tool_calls.push(ToolCallIr {
                    id,
                    name,
                    arguments: String::new(),
                });
            }
            StreamEvent::ToolCallArgumentsDelta { index, arguments } => {
                if let Some(call) = resp.tool_calls.get_mut(index as usize) {
                    call.arguments.push_str(&arguments);
                }
            }
            _ => {}
        }
    }
    resp.content = ContentIr::Text(kept);
    if !resp.tool_calls.is_empty() {
        resp.finish_reason = FinishReason::ToolCalls;
    }
}

enum Piece {
    Empty,
    Hold,
    /// 发出前 `usize` 个字节的正文。
    Text(usize),
    /// 丢掉前 `usize` 个字节（DSML 包裹标签）。
    Skip(usize),
    Call {
        call: ToolCallIr,
        consumed: usize,
    },
}

fn take_piece(buf: &str, eof: bool) -> Piece {
    let Some(rel) = buf.find('<') else {
        if buf.is_empty() {
            return Piece::Empty;
        }
        return Piece::Text(buf.len());
    };
    if rel > 0 {
        return Piece::Text(rel);
    }
    match parse_tag(buf, 0) {
        AtCursor::NotTag => Piece::Text(buf[0..].chars().next().map(|c| c.len_utf8()).unwrap_or(1)),
        AtCursor::NeedMore => {
            if eof {
                Piece::Text(buf.len())
            } else {
                Piece::Hold
            }
        }
        AtCursor::Tag(tag) => {
            if tag.name == "invoke" && !tag.close {
                return take_invoke(buf, &tag, eof);
            }
            if is_wrapper(&tag.name) {
                return Piece::Skip(tag.end);
            }
            Piece::Text(tag.end)
        }
    }
}

fn take_invoke(buf: &str, open: &Tag, eof: bool) -> Piece {
    let mut cursor = open.end;
    let mut params: Vec<(String, Value)> = Vec::new();
    loop {
        let rest = &buf[cursor..];
        let Some(rel) = rest.find('<') else {
            return if eof {
                Piece::Text(buf.len())
            } else {
                Piece::Hold
            };
        };
        let at = cursor + rel;
        if rel > 0 {
            cursor = at;
            continue;
        }
        match parse_tag(buf, at) {
            AtCursor::NeedMore => {
                return if eof {
                    Piece::Text(buf.len())
                } else {
                    Piece::Hold
                };
            }
            AtCursor::NotTag => {
                cursor = at + buf[at..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
            }
            AtCursor::Tag(tag) if tag.name == "parameter" && !tag.close => {
                let Some(close_at) = find_close(buf, tag.end, "parameter") else {
                    return if eof {
                        Piece::Text(buf.len())
                    } else {
                        Piece::Hold
                    };
                };
                let raw = buf[tag.end..close_at].to_string();
                let name = attr(&tag.attrs, "name").unwrap_or("input").to_string();
                let as_string = attr(&tag.attrs, "string").unwrap_or("true") != "false";
                params.push((name, param_value(&raw, as_string)));
                match parse_tag(buf, close_at) {
                    AtCursor::Tag(close) => cursor = close.end,
                    _ => {
                        return if eof {
                            Piece::Text(buf.len())
                        } else {
                            Piece::Hold
                        };
                    }
                }
            }
            AtCursor::Tag(tag) if tag.name == "invoke" && tag.close => {
                let name = attr(&open.attrs, "name").unwrap_or("tool").to_string();
                let arguments = serde_json::to_string(&Value::Object(params.into_iter().collect()))
                    .unwrap_or_else(|_| "{}".into());
                return Piece::Call {
                    call: ToolCallIr {
                        id: format!("call_{}", uuid::Uuid::new_v4().simple()),
                        name,
                        arguments,
                    },
                    consumed: tag.end,
                };
            }
            AtCursor::Tag(tag) => cursor = tag.end,
        }
    }
}

fn find_close(buf: &str, from: usize, name: &str) -> Option<usize> {
    let mut cursor = from;
    while let Some(rel) = buf[cursor..].find('<') {
        let at = cursor + rel;
        match parse_tag(buf, at) {
            AtCursor::Tag(tag) if tag.close && tag.name == name => return Some(at),
            AtCursor::Tag(tag) => cursor = tag.end,
            AtCursor::NotTag => {
                cursor = at + buf[at..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
            }
            AtCursor::NeedMore => return None,
        }
    }
    None
}

fn param_value(raw: &str, as_string: bool) -> Value {
    if as_string {
        return Value::String(raw.to_string());
    }
    serde_json::from_str(raw.trim()).unwrap_or_else(|_| Value::String(raw.to_string()))
}

fn attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

fn is_wrapper(name: &str) -> bool {
    matches!(name, "calls" | "tool_calls" | "function_calls")
}

fn parse_tag(s: &str, start: usize) -> AtCursor {
    let bytes = s.as_bytes();
    if start >= bytes.len() || bytes[start] != b'<' {
        return AtCursor::NotTag;
    }
    let mut i = start + 1;
    let close = if i < s.len() && s[i..].starts_with('/') {
        i += 1;
        true
    } else {
        false
    };
    let bars = count_bars(s, i);
    if bars == 0 {
        return if i >= s.len() {
            AtCursor::NeedMore
        } else {
            AtCursor::NotTag
        };
    }
    i += bars * BAR.len_utf8();
    const MARK: &str = "DSML";
    if !s[i..].starts_with(MARK) {
        if MARK.starts_with(&s[i..]) {
            return AtCursor::NeedMore;
        }
        return AtCursor::NotTag;
    }
    i += MARK.len();
    let bars2 = count_bars(s, i);
    if bars2 == 0 {
        return if i >= s.len() {
            AtCursor::NeedMore
        } else {
            AtCursor::NotTag
        };
    }
    i += bars2 * BAR.len_utf8();
    i = skip_ws(s, i);
    if i >= s.len() {
        return AtCursor::NeedMore;
    }
    let name_start = i;
    let name_ok = s[i..]
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
    if !name_ok {
        return AtCursor::NotTag;
    }
    i += s[i..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
        .map(|c| c.len_utf8())
        .sum::<usize>();
    let name = s[name_start..i].to_string();
    let mut attrs = Vec::new();
    loop {
        if i >= s.len() {
            return AtCursor::NeedMore;
        }
        i = skip_ws(s, i);
        if i >= s.len() {
            return AtCursor::NeedMore;
        }
        if s[i..].starts_with('>') {
            return AtCursor::Tag(Tag {
                close,
                name,
                attrs,
                end: i + 1,
            });
        }
        let key_start = i;
        let key_ok = s[i..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
        if !key_ok {
            return AtCursor::NotTag;
        }
        i += s[i..]
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .map(|c| c.len_utf8())
            .sum::<usize>();
        let key = s[key_start..i].to_string();
        i = skip_ws(s, i);
        if i >= s.len() || !s[i..].starts_with('=') {
            return if i >= s.len() {
                AtCursor::NeedMore
            } else {
                AtCursor::NotTag
            };
        }
        i += 1;
        i = skip_ws(s, i);
        if i >= s.len() {
            return AtCursor::NeedMore;
        }
        let quote = s[i..].chars().next().unwrap();
        if quote != '"' && quote != '\'' {
            return AtCursor::NotTag;
        }
        i += quote.len_utf8();
        let val_start = i;
        let Some(rel) = s[i..].find(quote) else {
            return AtCursor::NeedMore;
        };
        let value = s[val_start..i + rel].to_string();
        i = i + rel + quote.len_utf8();
        attrs.push((key, value));
    }
}

fn count_bars(s: &str, i: usize) -> usize {
    s[i..].chars().take_while(|c| *c == BAR).count()
}

fn skip_ws(s: &str, mut i: usize) -> usize {
    while i < s.len() {
        let c = s[i..].chars().next().unwrap();
        if !c.is_whitespace() {
            break;
        }
        i += c.len_utf8();
    }
    i
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> String {
        format!(
            "<{b}{b}DSML{b}{b} calls>\n<{b}{b}DSML{b}{b} invoke name=\"exec\">\n<{b}{b}DSML{b}{b} parameter name=\"input\" string=\"true\">const r = await tools.exec_command({{cmd:\"ls\"}});\n</{b}{b}DSML{b}{b} parameter>\n</{b}{b}DSML{b}{b} invoke>\n</{b}{b}DSML{b}{b} calls>",
            b = BAR
        )
    }

    #[test]
    fn lifts_dsml_invoke_out_of_text() {
        let mut filter = DsmlTextFilter::default();
        let mut events = filter.push(&sample());
        events.extend(filter.finish());
        let calls: Vec<_> = events
            .iter()
            .filter_map(|ev| match ev {
                StreamEvent::ToolCallStart { name, .. } => Some(name.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(calls, ["exec"]);
        let args = events.iter().find_map(|ev| match ev {
            StreamEvent::ToolCallArgumentsDelta { arguments, .. } => Some(arguments.as_str()),
            _ => None,
        });
        let parsed: Value = serde_json::from_str(args.unwrap()).unwrap();
        assert!(parsed["input"].as_str().unwrap().contains("exec_command"));
        assert!(!events
            .iter()
            .any(|ev| matches!(ev, StreamEvent::TextDelta(t) if t.contains("DSML"))));
    }

    #[test]
    fn keeps_prose_around_the_call() {
        let raw = format!("先看目录。\n{}\n看完了。", sample());
        let mut filter = DsmlTextFilter::default();
        let mut events = filter.push(&raw);
        events.extend(filter.finish());
        let text: String = events
            .iter()
            .filter_map(|ev| match ev {
                StreamEvent::TextDelta(t) => Some(t.as_str()),
                _ => None,
            })
            .collect();
        assert!(text.contains("先看目录"));
        assert!(text.contains("看完了"));
        assert!(!text.contains("DSML"));
    }

    #[test]
    fn streaming_does_not_leak_a_partial_marker() {
        let raw = sample();
        let mut filter = DsmlTextFilter::default();
        let mut leaked = String::new();
        let mut saw_call = false;
        for ch in raw.chars() {
            for ev in filter.push(&ch.to_string()) {
                match ev {
                    StreamEvent::TextDelta(t) => leaked.push_str(&t),
                    StreamEvent::ToolCallStart { .. } => saw_call = true,
                    _ => {}
                }
            }
        }
        for ev in filter.finish() {
            match ev {
                StreamEvent::TextDelta(t) => leaked.push_str(&t),
                StreamEvent::ToolCallStart { .. } => saw_call = true,
                _ => {}
            }
        }
        assert!(saw_call);
        assert!(!leaked.contains("DSML"));
    }
}
