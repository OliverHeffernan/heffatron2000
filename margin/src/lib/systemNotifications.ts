/** System (OS) notifications: when a chat, Heff included, finishes, fails, needs an approval
 *  or asks a question while the window is in the background or that chat is off screen
 *  (heffatron.system_notifications). Clicking one shows its chat. */
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { onAction } from "@tauri-apps/plugin-notification";
import { desktop } from "./api";
import { HEFF_ID } from "./heff";
import type { Task } from "./types";

let enabled = true;
/** Each thread as last seen, to tell what changed. */
const seen = new Map<string, Task>();
/** The thread each notification is about, by notification ID. */
const threads = new Map<number, string>();
let nextId = 1;
let showThread: (taskId: string) => void = () => {};
let listening: Promise<unknown> | null = null;

export function setSystemNotifications(on: boolean, show: (taskId: string) => void) {
  enabled = on;
  showThread = show;
  // Clicks are reported only for notifications shown while a listener exists.
  if (desktop && !listening) {
    listening = onAction((event) => {
      const taskId = event.notification && threads.get(event.notification.id);
      if (event.actionId !== "tap" || !taskId) return;
      const window = getCurrentWindow();
      void window.unminimize().then(() => window.setFocus()).catch(() => undefined);
      showThread(taskId);
    }).catch(() => undefined);
  }
}

/** One line of a message, collapsed and cut to fit a notification. */
function excerpt(text: string | null | undefined, end = false) {
  const flat = (text ?? "").replace(/\s+/g, " ").trim();
  if (flat.length <= 180) return flat;
  return end ? `…${flat.slice(-179)}` : `${flat.slice(0, 179)}…`;
}

const lastAnswer = (task: Task) =>
  [...task.messages].reverse().find((message) => message.role === "assistant")?.text;

/** What happened to the thread since it was last seen that the user should hear about. */
function news(before: Task, task: Task): { title: string; body: string } | null {
  const name = task.id === HEFF_ID ? "Heff" : task.title;
  const known = new Set(before.approvals.map((approval) => approval.id));
  const asked = task.approvals.find((approval) => !known.has(approval.id));
  if (asked) return { title: `${name} needs approval`, body: excerpt(asked.command) };
  if (before.status === task.status) return null;
  if (!["running", "needsApproval"].includes(before.status)) return null;
  // A sub-thread reports to its parent, which the user hears about instead.
  if (task.parentId) return null;
  if (task.status === "idle") return { title: `${name} finished`, body: excerpt(lastAnswer(task)) };
  if (task.status === "error") return { title: `${name} failed`, body: excerpt(task.error) };
  if (task.status === "asking") {
    return { title: `${name} has a question`, body: excerpt(lastAnswer(task), true) };
  }
  return null;
}

/** Whether the user can see the thread's chat now. */
function onScreen(task: Task, root: string) {
  if (!document.hasFocus() || document.visibilityState === "hidden") return false;
  if (task.id === HEFF_ID) return !!document.querySelector(".heff-stage");
  // A sub-thread shows in a modal over its top-level thread's chat.
  return [task.id, root].some((id) =>
    [...document.querySelectorAll(`[data-chat-task="${CSS.escape(id)}"]`)].some(
      (chat) => !chat.closest("[hidden]"),
    ),
  );
}

/** Notes the thread's latest state, telling the system when it needs the user. `root` is
 *  its top-level thread. */
export function watchThread(task: Task, root = task.id) {
  const before = seen.get(task.id);
  seen.set(task.id, task);
  const message = before && desktop && enabled && news(before, task);
  if (!message || onScreen(task, root)) return;
  const id = nextId++;
  threads.set(id, task.id);
  // Desktop notifications need no permission, so the plugin's command is called directly.
  void Promise.resolve(listening).then(() =>
    invoke("plugin:notification|notify", {
      options: { id, title: message.title, body: message.body || undefined },
    }).catch(() => undefined),
  );
}
