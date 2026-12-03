import type { Task } from "./types";

export const statusText: Record<Task["status"], string> = {
  idle: "Ready",
  running: "Working",
  asking: "Answering question",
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

/** Whether the agent is in the middle of a turn. */
export function working(task: Task) {
  return ["running", "asking"].includes(task.status);
}

/** A turn is in progress, including one paused on a permission request. */
export function interruptible(task: Task) {
  return working(task) || task.status === "needsApproval";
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
