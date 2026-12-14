import { createContext } from "react";
import type { Task } from "./types";

/** Every task, so a chat can show the sub-threads its agent started. */
export const AllTasks = createContext<Task[]>([]);

/** Shows a thread: its top-level thread is selected, and its sub-thread opens over that chat. */
export const SelectThread = createContext<(id: string) => void>(() => {});

/** Opens a sub-thread in a modal over the chat that shows its card; null outside a chat. */
export const OpenSubThread = createContext<((id: string) => void) | null>(null);
