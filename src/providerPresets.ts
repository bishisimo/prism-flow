import type {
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
  { registry_id: "gpt-4o" },
  { registry_id: "gpt-4o-mini" },
  { registry_id: "gpt-4.1" },
  { registry_id: "gpt-4.1-mini" },
];

export const DEFAULT_BASE_URLS: Record<ProviderProtocol, string> = {
  open_ai_compatible: "https://api.openai.com/v1",
  anthropic_compatible: "https://api.anthropic.com",
};

export function cloneModel(model: ModelAlias): ModelAlias {
  return {
    registry_id: model.registry_id,
    upstream_id: model.upstream_id,
    tier: model.tier,
    is_customized: model.is_customized,
    pricing: model.pricing ? { ...model.pricing } : emptyPricing(),
    max_context: model.max_context,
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

function inferClaudeTier(model: ModelAlias): ClaudeModelTier | null {
  if (model.tier) {
    return model.tier;
  }

  const haystack = model.registry_id.toLowerCase();
  if (haystack.includes("haiku")) {
    return "haiku";
  }
  if (haystack.includes("opus")) {
    return "opus";
  }
  if (haystack.includes("sonnet")) {
    return "sonnet";
  }
  return null;
}

export function emptyClaudeTierModels(): ModelAlias[] {
  return CLAUDE_TIER_ORDER.map((tier) => ({
    tier,
    registry_id: "",
    pricing: emptyPricing(),
  }));
}

export function normalizeClaudeModels(models: ModelAlias[]): ModelAlias[] {
  const byTier = new Map<ClaudeModelTier, ModelAlias>();

  for (const model of models) {
    const tier = inferClaudeTier(model);
    if (!tier || byTier.has(tier)) {
      continue;
    }
    byTier.set(tier, {
      tier,
      registry_id: model.registry_id,
      upstream_id: model.upstream_id,
      is_customized: model.is_customized,
      pricing: model.pricing ? clonePricing(model.pricing) : emptyPricing(),
      max_context: model.max_context,
    });
  }

  return CLAUDE_TIER_ORDER.map((tier) => {
    const existing = byTier.get(tier);
    if (existing) {
      return cloneModel(existing);
    }
    return {
      tier,
      registry_id: "",
      pricing: emptyPricing(),
    };
  });
}

export function claudeModelsToPayload(models: ModelAlias[]): ModelAlias[] {
  return normalizeClaudeModels(models)
    .filter((model) => model.registry_id.trim())
    .map((model) => ({
      tier: model.tier,
      registry_id: model.registry_id.trim(),
      upstream_id: model.upstream_id,
      is_customized: model.is_customized,
      pricing: model.pricing ? { ...model.pricing } : emptyPricing(),
      max_context: model.max_context,
    }));
}

export function presetsForProtocol(protocol: ProviderProtocol): ModelAlias[] {
  if (protocol === "anthropic_compatible") {
    return emptyClaudeTierModels();
  }
  return OPENAI_MODEL_PRESETS.map(cloneModel);
}

export function defaultModelForProtocol(protocol: ProviderProtocol): string {
  if (protocol === "anthropic_compatible") {
    return "default";
  }
  return OPENAI_MODEL_PRESETS[0]?.registry_id ?? "gpt-4o";
}

export function defaultClaudeTier(provider?: Provider): ClaudeModelTier {
  if (!provider?.models.length) {
    return "default";
  }

  for (const tier of CLAUDE_TIER_ORDER) {
    const model = provider.models.find((entry) => entry.tier === tier && entry.registry_id.trim());
    if (model) {
      return tier;
    }
  }

  const first = provider.models.find((entry) => entry.registry_id.trim());
  if (first?.tier) {
    return first.tier;
  }
  return "default";
}

export function defaultModelForClient(
  client: "default" | "codex" | "claude-code",
  provider?: Provider,
): string {
  if (isAnthropicProvider(provider)) {
    return defaultClaudeTier(provider);
  }

  if (provider?.models.length) {
    return provider.models[0].registry_id;
  }

  if (client === "claude-code") {
    return "default";
  }

  return defaultModelForProtocol("open_ai_compatible");
}

export interface ModelOption {
  value: string;
  label: string;
}

export function claudeTierOptions(provider: Provider | undefined): ModelOption[] {
  if (!isAnthropicProvider(provider)) {
    return [];
  }

  return normalizeClaudeModels(provider?.models ?? [])
    .filter((model) => model.registry_id.trim())
    .map((model) => ({
      value: model.tier!,
      label: `${CLAUDE_TIER_DEFS[model.tier!].label} → ${model.registry_id}`,
    }));
}

export function modelOptionsForProvider(provider: Provider | undefined): ModelOption[] {
  if (isAnthropicProvider(provider)) {
    return claudeTierOptions(provider);
  }

  if (!provider?.models.length) {
    return [];
  }

  const seen = new Set<string>();
  const options: ModelOption[] = [];

  for (const model of provider.models) {
    const id = model.upstream_id || model.registry_id;
    if (!seen.has(id)) {
      seen.add(id);
      options.push({
        value: id,
        label: id,
      });
    }
  }

  return options;
}

export function formatModelList(provider: Provider): string {
  if (isAnthropicProvider(provider)) {
    const tiers = normalizeClaudeModels(provider.models).filter((model) => model.registry_id.trim());
    if (!tiers.length) {
      return "—";
    }
    return tiers
      .map((model) => `${CLAUDE_TIER_DEFS[model.tier!].label}: ${model.registry_id}`)
      .join(" · ");
  }

  if (!provider.models.length) {
    return "—";
  }

  return provider.models
    .map((model) => model.upstream_id || model.registry_id)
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

export function providerModelDisplayItems(provider: Provider): ProviderModelDisplayItem[] {
  if (isAnthropicProvider(provider)) {
    return normalizeClaudeModels(provider.models).map((model) => ({
      key: model.tier!,
      tierLabel: CLAUDE_TIER_DEFS[model.tier!].label,
      id: model.registry_id.trim(),
      configured: Boolean(model.registry_id.trim()),
    }));
  }

  return provider.models.map((model, index) => ({
    key: `${model.registry_id || "model"}-${index}`,
    id: model.registry_id.trim(),
    configured: Boolean(model.registry_id.trim()),
  }));
}
