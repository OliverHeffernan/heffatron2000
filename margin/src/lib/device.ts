import { createContext, useContext } from "react";

/** The device, by its key, whose daemon the workspace being drawn is on. Its chats,
 *  terminals, files and pages are there. Undefined outside a workspace, such as in Heff,
 *  and in the browser demo, where everything is on this computer. */
export const WorkspaceDevice = createContext<string | undefined>(undefined);

export const useWorkspaceDevice = () => useContext(WorkspaceDevice);
