import { createContext } from "react";
import type { Task } from "./types";

/** Every task, so a chat can show the sub-threads its agent started. */
export const AllTasks = createContext<Task[]>([]);
