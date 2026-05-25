import type { RequestLogEntry } from "../types";

const MERGE_WINDOW_MS = 6 * 60 * 60 * 1000;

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

function sessionSignature(log: RequestLogEntry): string {
  return [log.workspace ?? "", log.client ?? "", log.profile_id ?? ""].join("\0");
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

function canMergeConversations(a: LogConversation, b: LogConversation): boolean {
  if (a.id === b.id) {
    return false;
  }

  const allTurns = [...a.turns, ...b.turns];
  const hasMultiTurn = allTurns.some((turn) => turn.is_multi_turn);
  if (!hasMultiTurn) {
    return false;
  }

  if (sessionSignature(a.turns[0]) !== sessionSignature(b.turns[0])) {
    return false;
  }

  const models = new Set(allTurns.map((turn) => turn.model ?? ""));
  if (models.size > 1 && !models.has("")) {
    return false;
  }

  const timestamps = allTurns.map((turn) => Date.parse(turn.timestamp));
  const span = Math.max(...timestamps) - Math.min(...timestamps);
  return span <= MERGE_WINDOW_MS;
}

function mergeConversations(conversations: LogConversation[]): LogConversation[] {
  let merged = conversations.map((conversation) => buildConversation(conversation.id, conversation.turns));

  let changed = true;
  while (changed) {
    changed = false;
    outer: for (let i = 0; i < merged.length; i += 1) {
      for (let j = i + 1; j < merged.length; j += 1) {
        if (!canMergeConversations(merged[i], merged[j])) {
          continue;
        }
        const turns = [...merged[i].turns, ...merged[j].turns];
        const id = merged[i].conversationKey ?? merged[j].conversationKey ?? merged[i].id;
        const next = buildConversation(id, turns);
        merged = merged.filter((_, index) => index !== i && index !== j);
        merged.push(next);
        changed = true;
        break outer;
      }
    }
  }

  return merged;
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

  const merged = mergeConversations(conversations);
  merged.sort((a, b) => Date.parse(b.latestAt) - Date.parse(a.latestAt));
  return merged;
}

export function conversationTitle(conversation: LogConversation): string {
  const latest = conversation.turns[conversation.turns.length - 1];
  const client = latest.client ?? "unknown";
  if (conversation.isMultiTurn) {
    return `${client} · ${conversation.turns.length} 轮对话`;
  }
  return `${client} · ${latest.model ?? "单轮请求"}`;
}

export function conversationPreview(conversation: LogConversation): string {
  const latest = conversation.turns[conversation.turns.length - 1];
  if (conversation.isMultiTurn) {
    return `${latest.model ?? "—"} · 第 ${latest.turn_number || conversation.turns.length} 轮`;
  }
  return latest.model ?? latest.path;
}

export function conversationTokenTotal(conversation: LogConversation): number {
  return conversation.turns.reduce((sum, turn) => sum + (turn.total_tokens ?? 0), 0);
}

export function conversationCostTotal(conversation: LogConversation): number {
  return conversation.turns.reduce((sum, turn) => sum + (turn.estimated_cost_usd ?? 0), 0);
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
    conversation.turns.length,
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
