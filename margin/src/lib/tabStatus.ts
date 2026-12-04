/** What a tab shows beside its name: a program or turn working, something that needs
 *  you, or how a command or turn you were not watching ended. */
export type TabStatus = "working" | "attention" | "failed" | "done";
/** The statuses that stay until you look at the tab. */
export type TabMark = Exclude<TabStatus, "working">;
