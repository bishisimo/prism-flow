//! 客户端协议适配。绑定表与客户端无关；这里只声明某个客户端在模型 ID 上的呈现规则。
//!
//! 新增一种上下文标记时，给对应客户端的 `context_markers` 加一条即可。
//! 发现列表和请求选路都读同一份声明，避免只改一边。

/// 上下文达到阈值时，给可见名加上的 ID 后缀。请求进入选路前会剥掉它。
#[derive(Debug, Clone, Copy)]
pub struct ContextIdMarker {
    pub min_context_tokens: u32,
    pub id_suffix: &'static str,
    pub display_suffix: &'static str,
}

#[derive(Debug, Clone)]
pub struct PublishedModelId {
    pub id: String,
    pub marker: Option<&'static ContextIdMarker>,
}

#[derive(Debug, Clone, Copy)]
pub struct ClientWireProfile {
    pub client: &'static str,
    pub context_markers: &'static [ContextIdMarker],
    /// 把 `claude-sonnet-4-…` 这类请求名收成该客户端绑定表里的家族可见名。
    pub anthropic_family_alias: bool,
}

const CLAUDE_CODE_MARKERS: &[ContextIdMarker] = &[ContextIdMarker {
    min_context_tokens: 1_000_000,
    id_suffix: "[1m]",
    display_suffix: " 1M",
}];

const CLAUDE_CODE: ClientWireProfile = ClientWireProfile {
    client: "claude-code",
    context_markers: CLAUDE_CODE_MARKERS,
    anthropic_family_alias: true,
};

const CODEX: ClientWireProfile = ClientWireProfile {
    client: "codex",
    context_markers: &[],
    anthropic_family_alias: false,
};

const GENERIC: ClientWireProfile = ClientWireProfile {
    client: "",
    context_markers: &[],
    anthropic_family_alias: false,
};

const PROFILES: &[ClientWireProfile] = &[CLAUDE_CODE, CODEX];

pub fn client_wire(client: Option<&str>) -> &'static ClientWireProfile {
    let Some(client) = client.map(str::trim).filter(|id| !id.is_empty()) else {
        return &GENERIC;
    };
    PROFILES
        .iter()
        .find(|profile| profile.client == client)
        .unwrap_or(&GENERIC)
}

impl ClientWireProfile {
    /// 按已达到的最高阈值给可见名加标记。名字里已经有该后缀时不重复添加。
    pub fn publish_id(&self, binding_name: &str, max_context: u32) -> PublishedModelId {
        let Some(marker) = self.matching_marker(max_context) else {
            return PublishedModelId {
                id: binding_name.to_string(),
                marker: None,
            };
        };
        if has_ascii_suffix(binding_name, marker.id_suffix) {
            return PublishedModelId {
                id: binding_name.to_string(),
                marker: Some(marker),
            };
        }
        PublishedModelId {
            id: format!("{binding_name}{}", marker.id_suffix),
            marker: Some(marker),
        }
    }

    /// 去掉本客户端声明过的标记，得到绑定表里的可见名。其他客户端的后缀保持原样。
    pub fn canonical_request_model<'a>(&self, requested: &'a str) -> &'a str {
        let mut markers: Vec<&ContextIdMarker> = self.context_markers.iter().collect();
        markers.sort_by_key(|marker| std::cmp::Reverse(marker.id_suffix.len()));
        for marker in markers {
            if let Some(base) = strip_ascii_suffix(requested, marker.id_suffix) {
                return base;
            }
        }
        requested
    }

    fn matching_marker(&self, max_context: u32) -> Option<&'static ContextIdMarker> {
        self.context_markers
            .iter()
            .filter(|marker| max_context >= marker.min_context_tokens)
            .max_by_key(|marker| marker.min_context_tokens)
    }
}

fn has_ascii_suffix(value: &str, suffix: &str) -> bool {
    strip_ascii_suffix(value, suffix).is_some()
}

fn strip_ascii_suffix<'a>(value: &'a str, suffix: &str) -> Option<&'a str> {
    if suffix.is_empty() || !suffix.is_ascii() || value.len() < suffix.len() {
        return None;
    }
    let tail = &value[value.len() - suffix.len()..];
    if tail.eq_ignore_ascii_case(suffix) {
        Some(value[..value.len() - suffix.len()].trim_end())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_code_marks_one_million_context_and_codex_does_not() {
        let claude = client_wire(Some("claude-code"));
        let published = claude.publish_id("claude-sonnet", 1_000_000);
        assert_eq!(published.id, "claude-sonnet[1m]");
        assert_eq!(
            claude.canonical_request_model("claude-sonnet[1M]"),
            "claude-sonnet"
        );
        assert_eq!(
            claude.publish_id("claude-sonnet", 200_000).id,
            "claude-sonnet"
        );
        assert_eq!(
            claude.publish_id("claude-opus[1m]", 1_000_000).id,
            "claude-opus[1m]"
        );

        let codex = client_wire(Some("codex"));
        assert_eq!(codex.publish_id("gpt-5", 1_000_000).id, "gpt-5");
        assert_eq!(codex.canonical_request_model("gpt-5[1m]"), "gpt-5[1m]");
    }

    #[test]
    fn highest_matching_context_marker_wins() {
        const MARKERS: &[ContextIdMarker] = &[
            ContextIdMarker {
                min_context_tokens: 1_000_000,
                id_suffix: "[1m]",
                display_suffix: " 1M",
            },
            ContextIdMarker {
                min_context_tokens: 2_000_000,
                id_suffix: "[2m]",
                display_suffix: " 2M",
            },
        ];
        let profile = ClientWireProfile {
            client: "example",
            context_markers: MARKERS,
            anthropic_family_alias: false,
        };
        assert_eq!(
            profile.publish_id("claude-sonnet", 2_000_000).id,
            "claude-sonnet[2m]"
        );
        assert_eq!(
            profile.publish_id("claude-sonnet", 1_000_000).id,
            "claude-sonnet[1m]"
        );
        assert_eq!(
            profile.canonical_request_model("claude-sonnet[2M]"),
            "claude-sonnet"
        );
    }
}
