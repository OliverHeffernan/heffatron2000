import type { Task } from "./types";

export const statusText: Record<Task["status"], string> = {
  idle: "Ready",
  running: "Working",
  asking: "Waiting for your answer",
  needsApproval: "Approval needed",
  error: "Needs attention",
  interrupted: "Interrupted",
};

export function statusLabel(status: Task["status"], agent: string) {
  return status === "running" ? `${agent} is working` : statusText[status];
}

/** A saved timestamp in the user's locale, or the raw text when it is not a date. */
export function time(value: string) {
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? value : date.toLocaleString();
}

export function errorText(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}

/** Whether the agent is in the middle of a turn, including one paused on a question to
 *  the user: its CLI process is alive and the composer cannot start a new turn. Use this
 *  for controls, not for counting threads as working. */
export function inTurn(task: Task) {
  return ["running", "asking"].includes(task.status);
}

/** A turn is in progress, including one paused on a question or a permission request. */
export function interruptible(task: Task) {
  return inTurn(task) || task.status === "needsApproval";
}

/** Whether the thread is working on its own, as status dots, badges and "N working" counts
 *  show it. A thread waiting on the user, such as one that asked a question, is not. */
export function working(task: Task) {
  return task.status === "running" && !task.approvals.length;
}

/** Whether the thread is waiting on the user: it asked a question, wants an approval or
 *  failed. Status dots, badges and "N need you" counts show these as needing you. */
export function needsYou(task: Task) {
  return (
    ["asking", "needsApproval", "error"].includes(task.status) || task.approvals.length > 0
  );
}

/** A short age for a timestamp, such as "now", "5m", "3h", "2d", "4w" or "1y". */
export function age(value: string, at = Date.now()) {
  const seconds = Math.max(0, (at - new Date(value).getTime()) / 1000);
  if (!Number.isFinite(seconds)) return "";
  for (const [unit, size] of [
    ["y", 31_536_000],
    ["w", 604_800],
    ["d", 86_400],
    ["h", 3600],
    ["m", 60],
  ] as const) {
    if (seconds >= size) return `${Math.floor(seconds / size)}${unit}`;
  }
  return "now";
}

/** When the thread last changed: its latest message, or its creation. */
export function lastActivity(task: Task) {
  return task.messages.at(-1)?.createdAt ?? task.createdAt;
}

/** The project's folder name, or "No project". */
export function projectName(task: Task) {
  return task.repoPath.split(/[\\/]/).filter(Boolean).at(-1) || task.repoPath || "No project";
}
