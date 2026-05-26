import type {
  ClaudeModelTier,
  ModelAlias,
  ModelDefinition,
  ModelPricing,
  Provider,
  ProviderProtocol,
} from "./types";

/** 官方参考单价（USD / 1M tokens），加载预设时填入，可按上游实际价格修改。 */
export const OPENAI_PRICING: Record<string, ModelPricing> = {
  "gpt-4o": { input_per_million: 2.5, output_per_million: 10.0, cache_read_per_million: 1.25 },
  "gpt-4o-mini": { input_per_million: 0.15, output_per_million: 0.6, cache_read_per_million: 0.075 },
  "gpt-4.1": { input_per_million: 2.0, output_per_million: 8.0, cache_read_per_million: 0.5 },
  "gpt-4.1-mini": { input_per_million: 0.4, output_per_million: 1.6, cache_read_per_million: 0.1 },
};

export const CLAUDE_TIER_PRICING: Record<ClaudeModelTier, ModelPricing> = {
  default: {
    input_per_million: 3.0,
    output_per_million: 15.0,
    cache_read_per_million: 0.3,
    cache_write_per_million: 3.75,
  },
  opus: {
    input_per_million: 15.0,
    output_per_million: 75.0,
    cache_read_per_million: 1.5,
    cache_write_per_million: 18.75,
  },
  sonnet: {
    input_per_million: 3.0,
    output_per_million: 15.0,
    cache_read_per_million: 0.3,
    cache_write_per_million: 3.75,
  },
  haiku: {
    input_per_million: 0.8,
    output_per_million: 4.0,
    cache_read_per_million: 0.08,
    cache_write_per_million: 1.0,
  },
};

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

/** 返回全部注册表模型（同步已按 provider 独立生成条目）。 */
export function registryModelsForProtocol(
  registry: ModelDefinition[],
  _protocol: ProviderProtocol,
): ModelDefinition[] {
  return registry;
}

export const OPENAI_MODEL_PRESETS: ModelAlias[] = [
  { id: "gpt-4o", aliases: ["gpt-4o"], pricing: { ...OPENAI_PRICING["gpt-4o"] } },
  { id: "gpt-4o-mini", aliases: ["gpt-4o-mini"], pricing: { ...OPENAI_PRICING["gpt-4o-mini"] } },
  { id: "gpt-4.1", aliases: ["gpt-4.1"], pricing: { ...OPENAI_PRICING["gpt-4.1"] } },
  { id: "gpt-4.1-mini", aliases: ["gpt-4.1-mini"], pricing: { ...OPENAI_PRICING["gpt-4.1-mini"] } },
];

export const DEFAULT_BASE_URLS: Record<ProviderProtocol, string> = {
  open_ai_compatible: "https://api.openai.com/v1",
  anthropic_compatible: "https://api.anthropic.com",
};

export function cloneModel(model: ModelAlias): ModelAlias {
  return {
    id: model.id,
    aliases: [...model.aliases],
    tier: model.tier,
    pricing: model.pricing ? { ...model.pricing } : undefined,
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
  return model.pricing;
}

export function applyOpenAiPricingPreset(model: ModelAlias) {
  const preset = OPENAI_PRICING[model.id];
  if (preset) {
    model.pricing = { ...preset };
  }
}

export function applyClaudeTierPricing(model: ModelAlias) {
  if (!model.tier) {
    return;
  }
  model.pricing = { ...CLAUDE_TIER_PRICING[model.tier] };
}

export function fillPricingPresets(models: ModelAlias[], protocol: ProviderProtocol) {
  if (protocol === "anthropic_compatible") {
    const normalized = normalizeClaudeModels(models);
    for (const model of normalized) {
      if (model.tier) {
        applyClaudeTierPricing(model);
      }
    }
    models.splice(0, models.length, ...normalized);
    return;
  }
  for (const model of models) {
    applyOpenAiPricingPreset(model);
  }
}

export function modelsWithPricing(models: ModelAlias[]): ModelAlias[] {
  return models.map((model) => {
    const next = cloneModel(model);
    if (!next.pricing) {
      next.pricing = emptyPricing();
    }
    return next;
  });
}

export function isAnthropicProvider(provider?: Provider): boolean {
  return provider?.protocol === "anthropic_compatible";
}

function inferClaudeTier(model: ModelAlias): ClaudeModelTier | null {
  if (model.tier) {
    return model.tier;
  }

  const haystack = [model.id, ...model.aliases].join(" ").toLowerCase();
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
    id: "",
    aliases: [...CLAUDE_TIER_DEFS[tier].aliases],
    pricing: { ...CLAUDE_TIER_PRICING[tier] },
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
      id: model.id,
      aliases: model.aliases.length
        ? [...model.aliases]
        : [...CLAUDE_TIER_DEFS[tier].aliases],
      pricing: model.pricing ? clonePricing(model.pricing) : undefined,
    });
  }

  return CLAUDE_TIER_ORDER.map((tier) => {
    const existing = byTier.get(tier);
    if (existing) {
      return cloneModel(existing);
    }
    return {
      tier,
      id: "",
      aliases: [...CLAUDE_TIER_DEFS[tier].aliases],
      pricing: { ...CLAUDE_TIER_PRICING[tier] },
    };
  });
}

export function claudeModelsToPayload(models: ModelAlias[]): ModelAlias[] {
  return normalizeClaudeModels(models)
    .filter((model) => model.id.trim())
    .map((model) => ({
      tier: model.tier,
      id: model.id.trim(),
      aliases: mergeAliases(model.tier!, model.aliases),
      pricing: model.pricing ? { ...model.pricing } : undefined,
    }));
}

function mergeAliases(tier: ClaudeModelTier, aliases: string[]): string[] {
  const merged = new Set<string>([tier, ...CLAUDE_TIER_DEFS[tier].aliases, ...aliases]);
  return [...merged].filter(Boolean);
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
  return OPENAI_MODEL_PRESETS[0]?.id ?? "gpt-4o";
}

export function defaultClaudeTier(provider?: Provider): ClaudeModelTier {
  if (!provider?.models.length) {
    return "default";
  }

  for (const tier of CLAUDE_TIER_ORDER) {
    const model = provider.models.find((entry) => entry.tier === tier && entry.id.trim());
    if (model) {
      return tier;
    }
  }

  const first = provider.models.find((entry) => entry.id.trim());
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
    return provider.models[0].id;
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
    .filter((model) => model.id.trim())
    .map((model) => ({
      value: model.tier!,
      label: `${CLAUDE_TIER_DEFS[model.tier!].label} → ${model.id}`,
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
    if (!seen.has(model.id)) {
      seen.add(model.id);
      options.push({
        value: model.id,
        label: model.aliases.length
          ? `${model.id}（别名: ${model.aliases.join(", ")}）`
          : model.id,
      });
    }

    for (const alias of model.aliases) {
      if (!seen.has(alias)) {
        seen.add(alias);
        options.push({
          value: alias,
          label: `${alias} → ${model.id}`,
        });
      }
    }
  }

  return options;
}

export function formatModelList(provider: Provider): string {
  if (isAnthropicProvider(provider)) {
    const tiers = normalizeClaudeModels(provider.models).filter((model) => model.id.trim());
    if (!tiers.length) {
      return "—";
    }
    return tiers
      .map((model) => `${CLAUDE_TIER_DEFS[model.tier!].label}: ${model.id}`)
      .join(" · ");
  }

  if (!provider.models.length) {
    return "—";
  }

  return provider.models
    .map((model) =>
      model.aliases.length ? `${model.id} [${model.aliases.join(", ")}]` : model.id,
    )
    .join(" · ");
}

export function claudeTierLabel(tier: ClaudeModelTier): string {
  return CLAUDE_TIER_DEFS[tier].label;
}

export interface ProviderModelDisplayItem {
  key: string;
  tierLabel?: string;
  id: string;
  aliases: string[];
  configured: boolean;
}

export function providerModelDisplayItems(provider: Provider): ProviderModelDisplayItem[] {
  if (isAnthropicProvider(provider)) {
    return normalizeClaudeModels(provider.models).map((model) => ({
      key: model.tier!,
      tierLabel: CLAUDE_TIER_DEFS[model.tier!].label,
      id: model.id.trim(),
      aliases: model.aliases.filter(Boolean),
      configured: Boolean(model.id.trim()),
    }));
  }

  return provider.models.map((model, index) => ({
    key: `${model.id || "model"}-${index}`,
    id: model.id.trim(),
    aliases: model.aliases.filter(Boolean),
    configured: Boolean(model.id.trim()),
  }));
}
