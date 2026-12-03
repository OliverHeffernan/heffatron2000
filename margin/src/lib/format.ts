import type { Task } from "./types";

export const statusText: Record<Task["status"], string> = {
  idle: "Ready",
  running: "Working",
  reviewing: "Preparing review",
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
  return ["running", "reviewing", "asking"].includes(task.status);
}

/** A turn is in progress, including one paused on a permission request. */
export function interruptible(task: Task) {
  return working(task) || task.status === "needsApproval";
}
