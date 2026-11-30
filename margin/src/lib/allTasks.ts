import { createContext } from "react";
import type { Task } from "./types";

/** Every task, so a chat can show the sub-threads its agent started. */
export const AllTasks = createContext<Task[]>([]);

/** Shows a thread: its top-level thread is selected, and a sub-thread's card is opened. */
export const SelectThread = createContext<(id: string) => void>(() => {});
