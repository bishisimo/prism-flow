import type { LogContentNode } from "../types";

export function truncateText(text: string, max = 160): string {
  const normalized = text.replace(/\s+/g, " ").trim();
  if (normalized.length <= max) {
    return normalized;
  }
  return `${normalized.slice(0, max)}…`;
}

function nodePlainText(node: LogContentNode): string {
  const parts: string[] = [];
  if (node.text?.trim()) {
    parts.push(node.text.trim());
  }
  for (const child of node.children ?? []) {
    const childText = nodePlainText(child);
    if (childText) {
      parts.push(childText);
    }
  }
  return parts.join("\n");
}

function isSystemInjected(node: LogContentNode): boolean {
  return !!node.text?.trimStart().startsWith("<system-reminder>");
}

function nodePlainTextFiltered(node: LogContentNode): string {
  const parts: string[] = [];
  if (node.text?.trim() && !isSystemInjected(node)) {
    parts.push(node.text.trim());
  }
  for (const child of node.children ?? []) {
    const childText = nodePlainTextFiltered(child);
    if (childText) {
      parts.push(childText);
    }
  }
  return parts.join("\n");
}

export function extractLastUserMessage(messages: LogContentNode[]): string | null {
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    const message = messages[index];
    if (message.role !== "user") {
      continue;
    }
    const text = nodePlainTextFiltered(message);
    if (text) {
      return truncateText(text);
    }
  }
  return null;
}

export function extractAssistantPreview(response: LogContentNode | null): string | null {
  if (!response) {
    return null;
  }
  const text = nodePlainText(response);
  return text ? truncateText(text) : null;
}
