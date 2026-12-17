import type {
  ChannelKind,
  ModelDefinition,
  ModelPricing,
  Provider,
  ProviderProtocol,
} from "./types";

/** 返回全部注册表模型。 */
export function registryModelsForProtocol(
  registry: ModelDefinition[],
): ModelDefinition[] {
  return registry;
}

export interface RegistryModelTemplate {
  model_ref: string;
  name: string;
}

/** 添加模型时可选的注册表模板，不随 Provider 一起保存。 */
export const OPENAI_MODEL_TEMPLATES: RegistryModelTemplate[] = [
  { model_ref: "gpt-4o", name: "gpt-4o" },
  { model_ref: "gpt-4o-mini", name: "gpt-4o-mini" },
  { model_ref: "gpt-4.1", name: "gpt-4.1" },
  { model_ref: "gpt-4.1-mini", name: "gpt-4.1-mini" },
];

export const DEEPSEEK_MODEL_TEMPLATES: RegistryModelTemplate[] = [
  { model_ref: "deepseek-v4-pro", name: "deepseek-v4-pro" },
  { model_ref: "deepseek-v4-flash", name: "deepseek-v4-flash" },
];

export function templatesForProtocol(protocol: ProviderProtocol): RegistryModelTemplate[] {
  if (protocol === "anthropic_compatible") {
    return DEEPSEEK_MODEL_TEMPLATES;
  }
  return OPENAI_MODEL_TEMPLATES;
}

export const DEEPSEEK_DEFAULT_BASE_URL = "https://api.deepseek.com/anthropic";

/** 内置渠道预设 ID；新增内置渠道时在此扩展并登记到 BUILTIN_PROVIDER_PRESETS。 */
export type ProviderPresetId = "deepseek" | Exclude<ChannelKind, "deep_seek">;

export interface ProviderPresetDefaults {
  name: string;
  protocol: ProviderProtocol;
  base_url: string;
  channel_kind: ChannelKind;
  request_headers?: [string, string][];
}

export interface ProviderPreset {
  id: ProviderPresetId;
  label: string;
  billing?: string;
  defaults: () => ProviderPresetDefaults;
}

export function deepSeekProviderDefaults(): ProviderPresetDefaults {
  return {
    name: "DeepSeek",
    protocol: "anthropic_compatible",
    base_url: DEEPSEEK_DEFAULT_BASE_URL,
    channel_kind: "deep_seek",
  };
}

export function opencodeHeaders(): [string, string][] {
  return [["User-Agent", "prism-flow/0.1.0"], ["x-opencode-session", "{session_id}"]];
}

function preset(
  id: Exclude<ChannelKind, "deep_seek">,
  label: string,
  base_url: string,
  protocol: ProviderProtocol = "open_ai_compatible",
  billing?: string,
): ProviderPreset {
  return {
    id, label, billing,
    defaults: () => ({
      name: label, protocol, base_url, channel_kind: id,
      request_headers: id.startsWith("opencode_") ? opencodeHeaders() : [],
    }),
  };
}

export function channelOrigin(kind?: ChannelKind | null): string {
  if (!kind) return "自定义";
  const label = getProviderPreset(kind === "deep_seek" ? "deepseek" : kind)?.label;
  return label ? `内置 · ${label}` : "内置";
}

/** 内置 Provider 预设列表。添加菜单从此读取，编辑页只展示已套用的预设。 */
export const BUILTIN_PROVIDER_PRESETS: ProviderPreset[] = [
  {
    id: "deepseek",
    label: "DeepSeek",
    defaults: deepSeekProviderDefaults,
  },
  preset("minimax", "MiniMax", "https://api.minimax.cn/v1"),
  preset("kimi", "Kimi", "https://api.moonshot.cn/v1"),
  preset("mimo", "小米 MiMo", "https://api.xiaomimimo.com/v1"),
  preset("bailian", "阿里云百炼", "https://dashscope.aliyuncs.com/compatible-mode/v1"),
  preset("siliconflow", "硅基流动", "https://api.siliconflow.cn/v1"),
  preset("opencode_go", "OpenCode Go", "https://opencode.ai/inference/go/openai/v1", "open_ai_compatible", "订阅制"),
  preset("opencode_zen", "OpenCode Zen", "https://opencode.ai/inference/openai/v1", "open_ai_compatible", "按量付费"),
  preset("open_ai", "OpenAI", "https://api.openai.com/v1", "openai_responses"),
  preset("anthropic", "Anthropic", "https://api.anthropic.com/v1", "anthropic_compatible"),
  preset("open_router", "OpenRouter", "https://openrouter.ai/api/v1"),
];

export function getProviderPreset(id: ProviderPresetId): ProviderPreset | undefined {
  return BUILTIN_PROVIDER_PRESETS.find((p) => p.id === id);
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

export function isAnthropicProvider(provider?: Provider): boolean {
  return provider?.protocol === "anthropic_compatible";
}

export function modelsForProvider(
  models: ModelDefinition[],
  providerId: string,
): ModelDefinition[] {
  return models.filter((model) =>
    (model.upstreams ?? []).some((upstream) => upstream.provider_id === providerId),
  );
}

export interface ProviderModelDisplayItem {
  key: string;
  tierLabel?: string;
  id: string;
  configured: boolean;
}

/** 展示绑到某个 Provider 的注册表模型。 */
export function providerModelDisplayItems(models: ModelDefinition[]): ProviderModelDisplayItem[] {
  return models.map((model) => ({
    key: model.model_ref,
    tierLabel: model.lifecycle === "outdated" ? "过时" : undefined,
    id: model.name || model.model_ref,
    configured: Boolean(model.model_ref),
  }));
}
