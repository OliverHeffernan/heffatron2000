import type { Task } from "./types";

/** A secret the agent asked the user for in a `request-secret` block. */
export interface SecretRequest {
  name: string;
  description: string;
}

/**
 * The secrets the thread's latest reply asks for, while the user has not answered it.
 * The backend validates the block again when the form is submitted.
 */
export function openSecretRequests(task: Task): SecretRequest[] {
  for (const message of [...task.messages].reverse()) {
    if (message.role === "user" || message.role === "thread") return [];
    if (message.role !== "assistant") continue;
    const block = /```request-secret[^\n]*\n([\s\S]*?)(```|$)/.exec(message.text);
    if (!block) return [];
    try {
      const requests: unknown = JSON.parse(block[1]);
      if (!Array.isArray(requests)) return [];
      return requests.filter(
        (r): r is SecretRequest =>
          typeof r?.name === "string" && typeof r?.description === "string",
      );
    } catch {
      return [];
    }
  }
  return [];
}
