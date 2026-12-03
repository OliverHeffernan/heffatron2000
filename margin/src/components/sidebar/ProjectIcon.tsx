import type { Task } from "../../lib/types";
import { projectName } from "../../lib/format";

/** Up to two letters for a project without an icon: its words' initials, or its first two letters. */
function initials(name: string) {
	const words = name.split(/[\s_.-]+|(?<=[a-z])(?=[A-Z])/).filter(Boolean);
	const letters =
		words.length > 1 ? words[0][0] + words[1][0] : name.slice(0, 2);
	return letters.toUpperCase();
}

/** The project's custom icon, or its initials on a tile. */
export function ProjectIcon({ task, icon }: { task: Task; icon?: string }) {
	if (icon)
		return (
			<img className="project-icon" src={icon} alt="" aria-hidden="true" />
		);
	const name = task.repoPath ? projectName(task) : "·";
	return (
		<span className="project-icon initials" aria-hidden="true">
			{initials(name)}
		</span>
	);
}
