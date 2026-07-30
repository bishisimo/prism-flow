import type {
  ChannelKind,
  ClaudeModelTier,
  ModelAlias,
  ModelDefinition,
  ModelPricing,
  Provider,
  ProviderProtocol,
} from "./types";

export const CLAUDE_TIER_ORDER: ClaudeModelTier[] = [
  "default",
  "opus",
  "sonnet",
  "haiku",
];

export interface ClaudeTierDefinition {
  label: string;
  description: string;
  aliases: string[];
  placeholder: string;
}

export const CLAUDE_TIER_DEFS: Record<ClaudeModelTier, ClaudeTierDefinition> = {
  default: {
    label: "主模型",
    description: "未指定系列或客户端默认请求时使用的模型",
    aliases: ["default", "claude"],
    placeholder: "填写当前主模型上游 ID",
  },
  opus: {
    label: "Opus",
    description: "最强推理能力系列",
    aliases: ["opus", "claude-opus"],
    placeholder: "填写当前 Opus 上游 ID",
  },
  sonnet: {
    label: "Sonnet",
    description: "平衡性能与速度系列",
    aliases: ["sonnet", "claude-sonnet"],
    placeholder: "填写当前 Sonnet 上游 ID",
  },
  haiku: {
    label: "Haiku",
    description: "轻量快速系列",
    aliases: ["haiku", "claude-haiku"],
    placeholder: "填写当前 Haiku 上游 ID",
  },
};

/** 返回全部注册表模型。 */
export function registryModelsForProtocol(
  registry: ModelDefinition[],
): ModelDefinition[] {
  return registry;
}

export const OPENAI_MODEL_PRESETS: ModelAlias[] = [
  { registry_id: "gpt-4o", published: true },
  { registry_id: "gpt-4o-mini", published: true },
  { registry_id: "gpt-4.1", published: true },
  { registry_id: "gpt-4.1-mini", published: true },
];

export const DEEPSEEK_DEFAULT_BASE_URL = "https://api.deepseek.com/anthropic";

/** 内置渠道预设 ID；新增内置渠道时在此扩展并登记到 BUILTIN_PROVIDER_PRESETS。 */
export type ProviderPresetId = "deepseek";

export interface ProviderPresetDefaults {
  name: string;
  protocol: ProviderProtocol;
  base_url: string;
  channel_kind: ChannelKind;
  allow_passthrough: boolean;
  models: ModelAlias[];
}

export interface ProviderPreset {
  id: ProviderPresetId;
  label: string;
  description: string;
  defaults: () => ProviderPresetDefaults;
}

export function deepSeekProviderDefaults(): ProviderPresetDefaults {
  return {
    name: "DeepSeek",
    protocol: "anthropic_compatible",
    base_url: DEEPSEEK_DEFAULT_BASE_URL,
    channel_kind: "deep_seek",
    allow_passthrough: false,
    models: [
      { registry_id: "deepseek-v4-pro", published: true, pricing: emptyPricing(), tier: "default" },
      { registry_id: "deepseek-v4-flash", published: true, pricing: emptyPricing(), tier: "haiku" },
    ],
  };
}

/** 内置 Provider 预设列表；添加页菜单与编辑页快捷应用均从此读取。 */
export const BUILTIN_PROVIDER_PRESETS: ProviderPreset[] = [
  {
    id: "deepseek",
    label: "DeepSeek",
    description: "Claude Code 兼容（Anthropic）；支持拉取模型与余额查询",
    defaults: deepSeekProviderDefaults,
  },
];

export function getProviderPreset(id: ProviderPresetId): ProviderPreset | undefined {
  return BUILTIN_PROVIDER_PRESETS.find((p) => p.id === id);
}

export function cloneModel(model: ModelAlias): ModelAlias {
  return {
    registry_id: model.registry_id,
    tier: model.tier,
    is_customized: model.is_customized,
    pricing: model.pricing ? { ...model.pricing } : emptyPricing(),
    max_context: model.max_context,
    published: model.published !== false,
  };
}

export function emptyPricing(): ModelPricing {
  return {
    input_per_million: 0,
    output_per_million: 0,
  };
}

export function clonePricing(pricing?: ModelPricing): ModelPricing {
  if (!pricing) {
    return emptyPricing();
  }
  return {
    input_per_million: pricing.input_per_million,
    output_per_million: pricing.output_per_million,
    cache_read_per_million: pricing.cache_read_per_million,
    cache_write_per_million: pricing.cache_write_per_million,
  };
}

export function ensureModelPricing(model: ModelAlias): ModelPricing {
  if (!model.pricing) {
    model.pricing = emptyPricing();
  }
  model.is_customized = true;
  return model.pricing;
}

export function isAnthropicProvider(provider?: Provider): boolean {
  return provider?.protocol === "anthropic_compatible";
}

export function presetsForProtocol(protocol: ProviderProtocol): ModelAlias[] {
  if (protocol === "anthropic_compatible") {
    return [{ registry_id: "", published: true, pricing: emptyPricing() }];
  }
  return OPENAI_MODEL_PRESETS.map(cloneModel);
}

export function defaultModelForProtocol(protocol: ProviderProtocol): string {
  if (protocol === "anthropic_compatible") {
    return "claude";
  }
  return OPENAI_MODEL_PRESETS[0]?.registry_id ?? "gpt-4o";
}

/** 取 Provider 库存中第一个可用的公开模型 ID（优先带主模型发现别名的项）。 */
export function firstConfiguredModelId(provider?: Provider): string | undefined {
  if (!provider?.models.length) {
    return undefined;
  }

  const configured = provider.models.filter((entry) => entry.registry_id.trim());
  if (!configured.length) {
    return undefined;
  }

  const preferred =
    configured.find((entry) => entry.tier === "default") ??
    configured.find((entry) => entry.published !== false) ??
    configured[0];

  return preferred.registry_id.trim();
}

export function defaultModelForClient(
  client: "default" | "codex" | "claude-code",
  provider?: Provider,
): string {
  const fromProvider = firstConfiguredModelId(provider);
  if (fromProvider) {
    return fromProvider;
  }

  if (client === "claude-code" || isAnthropicProvider(provider)) {
    return defaultModelForProtocol("anthropic_compatible");
  }

  return defaultModelForProtocol("open_ai_compatible");
}

export interface ModelOption {
  value: string;
  label: string;
}

export function modelOptionsForProvider(provider: Provider | undefined): ModelOption[] {
  if (!provider?.models.length) {
    return [];
  }

  const seen = new Set<string>();
  const options: ModelOption[] = [];

  for (const model of provider.models) {
    const id = model.registry_id.trim();
    if (!id || seen.has(id)) {
      continue;
    }
    seen.add(id);
    const tierHint =
      model.tier && isAnthropicProvider(provider)
        ? `（${CLAUDE_TIER_DEFS[model.tier].label}）`
        : "";
    options.push({
      value: id,
      label: `${id}${tierHint}`,
    });
  }

  return options;
}

export function formatModelList(provider: Provider): string {
  const items = providerModelDisplayItems(provider).filter((item) => item.configured);
  if (!items.length) {
    return "—";
  }
  return items
    .map((item) => (item.tierLabel ? `${item.tierLabel}: ${item.id}` : item.id))
    .join(" · ");
}

export function claudeTierLabel(tier: ClaudeModelTier): string {
  return CLAUDE_TIER_DEFS[tier].label;
}

export interface ProviderModelDisplayItem {
  key: string;
  tierLabel?: string;
  id: string;
  configured: boolean;
}

/** 项目绑定中的虚拟 Provider，路由时解析为当前全局默认。 */
export const GLOBAL_DEFAULT_BINDING_PROVIDER_ID = "__global_default__";

export function isGlobalDefaultBindingProvider(providerId: string): boolean {
  return providerId === GLOBAL_DEFAULT_BINDING_PROVIDER_ID;
}

/** 按实际模型库存展示；Anthropic 的 tier 仅作可选发现别名标注。 */
export function providerModelDisplayItems(provider: Provider): ProviderModelDisplayItem[] {
  return provider.models.map((model, index) => {
    const id = model.registry_id.trim();
    return {
      key: `${id || "model"}-${index}`,
      tierLabel:
        model.tier && isAnthropicProvider(provider)
          ? CLAUDE_TIER_DEFS[model.tier].label
          : undefined,
      id,
      configured: Boolean(id),
    };
  });
}
