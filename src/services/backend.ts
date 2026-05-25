import { invoke, isTauri } from "@tauri-apps/api/core";

export class BackendError extends Error {
  readonly causeError: unknown;

  constructor(message: string, causeError?: unknown) {
    super(message);
    this.name = "BackendError";
    this.causeError = causeError;
  }
}

export function runningInTauri(): boolean {
  return isTauri();
}

export function formatBackendError(error: unknown): string {
  if (error instanceof BackendError) {
    return error.message;
  }
  if (error instanceof Error) {
    return error.message;
  }
  return String(error);
}

export async function backendInvoke<T>(
  command: string,
  args?: Record<string, unknown>,
  options?: { timeoutMs?: number },
): Promise<T> {
  if (!runningInTauri()) {
    throw new BackendError("当前不在桌面应用环境中，无法访问本地后端");
  }

  const timeoutMs = options?.timeoutMs ?? 15_000;
  let timer: ReturnType<typeof setTimeout> | undefined;

  try {
    return await Promise.race([
      invoke<T>(command, args),
      new Promise<T>((_, reject) => {
        timer = setTimeout(() => {
          reject(new BackendError(`后端调用超时：${command}（${timeoutMs}ms）`));
        }, timeoutMs);
      }),
    ]);
  } catch (error) {
    throw new BackendError(formatBackendError(error), error);
  } finally {
    if (timer) {
      clearTimeout(timer);
    }
  }
}
