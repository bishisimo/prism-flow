import type { RequestLogEntry } from "../types";


export interface LogConversation {
  id: string;
  conversationKey: string | null;
  turns: RequestLogEntry[];
  startedAt: string;
  latestAt: string;
  isMultiTurn: boolean;
}

function turnSort(a: RequestLogEntry, b: RequestLogEntry) {
  const timeDelta = Date.parse(a.timestamp) - Date.parse(b.timestamp);
  if (timeDelta !== 0) {
    return timeDelta;
  }
  return a.turn_number - b.turn_number;
}

function buildConversation(id: string, turns: RequestLogEntry[]): LogConversation {
  const sortedTurns = [...turns].sort(turnSort);
  const first = sortedTurns[0];
  const latest = sortedTurns[sortedTurns.length - 1];
  return {
    id,
    conversationKey: first.conversation_key ?? null,
    turns: sortedTurns,
    startedAt: first.timestamp,
    latestAt: latest.timestamp,
    isMultiTurn:
      sortedTurns.length > 1 || sortedTurns.some((turn) => turn.is_multi_turn),
  };
}


export function groupLogsByConversation(logs: RequestLogEntry[]): LogConversation[] {
  const buckets = new Map<string, RequestLogEntry[]>();

  for (const log of logs) {
    const groupId = log.conversation_key ?? `single:${log.id}`;
    const bucket = buckets.get(groupId) ?? [];
    bucket.push(log);
    buckets.set(groupId, bucket);
  }

  const conversations = Array.from(buckets.entries()).map(([id, turns]) =>
    buildConversation(id, turns),
  );

  conversations.sort((a, b) => Date.parse(b.latestAt) - Date.parse(a.latestAt));
  return conversations;
}

export function conversationTitle(conversation: LogConversation): string {
  const latest = conversation.turns[conversation.turns.length - 1];
  const client = latest.client ?? "unknown";
  const model = latest.model?.trim();
  if (conversation.isMultiTurn) {
    const turns = maxTurnNumber(conversation);
    return model
      ? `${client} · ${model} · ${turns} 轮`
      : `${client} · ${turns} 轮对话`;
  }
  return model ? `${client} · ${model}` : `${client} · 单轮请求`;
}

export function conversationPreview(
  conversation: LogConversation,
  providerName?: string | null,
): string {
  const latest = conversation.turns[conversation.turns.length - 1];
  const parts: string[] = [];
  if (providerName) {
    parts.push(providerName);
  } else if (latest.provider_id) {
    parts.push(latest.provider_id);
  }
  if (latest.path) {
    parts.push(latest.path);
  }
  return parts.join(" · ") || "—";
}

export function conversationCostTotal(conversation: LogConversation): number {
  return conversation.turns.reduce((sum, turn) => sum + (turn.estimated_cost_usd ?? 0), 0);
}

export interface TokenBreakdown {
  input: number;
  output: number;
  cacheRead: number;
  cacheWrite: number;
  total: number;
}

export function conversationTokenBreakdown(conversation: LogConversation): TokenBreakdown {
  let input = 0;
  let output = 0;
  let cacheRead = 0;
  let cacheWrite = 0;
  for (const turn of conversation.turns) {
    input += turn.input_tokens ?? 0;
    output += turn.output_tokens ?? 0;
    cacheRead += turn.cache_read_tokens ?? 0;
    cacheWrite += turn.cache_write_tokens ?? 0;
  }
  return { input, output, cacheRead, cacheWrite, total: input + output + cacheRead + cacheWrite };
}

export function conversationDurationLabel(conversation: LogConversation): string {
  const start = new Date(conversation.startedAt);
  const end = new Date(conversation.latestAt);
  if (start.toDateString() === end.toDateString()) {
    return `${start.toLocaleTimeString()} — ${end.toLocaleTimeString()}`;
  }
  return `${start.toLocaleString()} — ${end.toLocaleString()}`;
}

export function maxTurnNumber(conversation: LogConversation): number {
  return conversation.turns.reduce(
    (max, turn) => Math.max(max, turn.turn_number || 0),
    1,
  );
}

/** 会话中时间上的最后一轮请求，用于列表排序与筛选。 */
export function latestTurn(conversation: LogConversation): RequestLogEntry {
  return conversation.turns[conversation.turns.length - 1];
}

export function conversationMatchesClientSession(
  conversation: LogConversation,
  sessionId: string,
): boolean {
  return conversation.turns.some((turn) => turn.client_session_id === sessionId);
}

export function conversationMatchesConversationKey(
  conversation: LogConversation,
  conversationKey: string,
): boolean {
  if (conversation.conversationKey === conversationKey || conversation.id === conversationKey) {
    return true;
  }
  return conversation.turns.some((turn) => turn.conversation_key === conversationKey);
}
