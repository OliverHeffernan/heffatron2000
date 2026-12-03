import { Menu } from "@tauri-apps/api/menu";
import type { Task } from "../../lib/types";

export interface ThreadMenuActions {
	rename: () => void;
	archive: (archived: boolean) => void;
	reveal: () => void;
	terminal: () => void;
	changeIcon: () => void;
	resetIcon: () => void;
}

/** Shows the native context menu for a thread in the sidebar at the pointer. */
export async function showThreadMenu(
	task: Task,
	hasIcon: boolean,
	archiveBlocked: boolean,
	actions: ThreadMenuActions,
) {
	const project = Boolean(task.repoPath);
	const onDisk = !task.archived || !project;
	const menu = await Menu.new({
		items: [
			{ id: "rename", text: "Rename", action: actions.rename },
			{
				id: "archive",
				text: task.archived ? "Restore" : "Archive",
				enabled: task.archived || !archiveBlocked,
				action: () => actions.archive(!task.archived),
			},
			{ item: "Separator" },
			{
				id: "worktree",
				text: "Open Worktree",
				enabled: onDisk,
				items: [
					{ id: "reveal", text: "in File System", action: actions.reveal },
					{ id: "terminal", text: "in Terminal", action: actions.terminal },
				],
			},
			{ item: "Separator" },
			{
				id: "icon",
				text: "Change Project Icon…",
				enabled: project,
				action: actions.changeIcon,
			},
			{
				id: "reset-icon",
				text: "Reset to Initials",
				enabled: project && hasIcon,
				action: actions.resetIcon,
			},
		],
	});
	await menu.popup();
}
