import { useEffect, useRef, useState } from "react";
import { Archive, ArchiveRestore, Check } from "lucide-react";
import { desktop } from "../../lib/api";
import { age, lastActivity, projectName, working } from "../../lib/format";
import type { Task } from "../../lib/types";
import { ProjectIcon } from "./ProjectIcon";
import { ThreadHoverCard } from "./ThreadHoverCard";
import { showThreadMenu, type ThreadMenuActions } from "./threadMenu";

export interface TaskRowActions extends Omit<ThreadMenuActions, "rename"> {
	rename: (title: string) => Promise<void>;
}

interface TaskRowProps {
	task: Task;
	selected: boolean;
	/** Finished since the user last viewed it. */
	unread: boolean;
	label: string;
	select: () => void;
	icon?: string;
	subThreads: number;
	/** The sidebar is on the right, so hover cards open to the left. */
	right: boolean;
	/** What the row's archive button and context menu do; missing in the browser demo's lists. */
	actions?: TaskRowActions;
}

/** A thread in the sidebar: its name; its project's icon and name with how long ago it
 *  was active; its branch; and its status. Right-click for its menu, hover for details. */
export function TaskRow(props: TaskRowProps) {
	const {
		task,
		selected,
		unread,
		label,
		select,
		icon,
		subThreads,
		right,
		actions,
	} = props;
	const [renaming, setRenaming] = useState(false);
	const [anchor, setAnchor] = useState<DOMRect | null>(null);
	const hover = useRef<number | undefined>(undefined);
	const row = useRef<HTMLSpanElement>(null);
	const blocked =
		!task.archived &&
		(working(task) ||
			task.status === "needsApproval" ||
			task.approvals.length > 0);
	const action = task.archived ? "Restore" : "Archive";
	const ArchiveIcon = task.archived ? ArchiveRestore : Archive;
	const activity = age(lastActivity(task));

	useEffect(() => () => window.clearTimeout(hover.current), []);
	function showCard() {
		window.clearTimeout(hover.current);
		hover.current = window.setTimeout(() => {
			if (row.current) setAnchor(row.current.getBoundingClientRect());
		}, 550);
	}
	function hideCard() {
		window.clearTimeout(hover.current);
		setAnchor(null);
	}
	function openMenu(event: React.MouseEvent) {
		if (!desktop || !actions) return;
		event.preventDefault();
		hideCard();
		void showThreadMenu(task, Boolean(icon), blocked, {
			...actions,
			rename: () => setRenaming(true),
		});
	}

	return (
		<span
			ref={row}
			className={`task-row${actions ? " has-archive-action" : ""}`}
			onMouseEnter={showCard}
			onMouseLeave={hideCard}
			onContextMenu={openMenu}
		>
			{renaming && actions ? (
				<RenameField
					task={task}
					done={() => setRenaming(false)}
					rename={actions.rename}
				/>
			) : (
				<button
					className="task-card"
					aria-current={selected ? "page" : undefined}
					onClick={() => {
						hideCard();
						select();
					}}
					onDoubleClick={() => actions && setRenaming(true)}
					onFocus={showCard}
					onBlur={hideCard}
				>
					<span className="task-card-title">{task.title}</span>
					<span className="task-card-project">
						<ProjectIcon task={task} icon={icon} />
						<span className="task-project">{projectName(task)}</span>
						{activity && (
							<span
								className="task-card-age"
								title={`Last active ${lastActivity(task)}`}
							>
								{activity}
							</span>
						)}
					</span>
					{task.repoPath && (
						<span className="task-card-branch">
							{task.branch || "Preparing worktree"}
						</span>
					)}
					<span className={`task-card-status ${task.status}`}>
						{unread ? (
							<span
								className="done-indicator"
								aria-label="Done, not yet viewed"
								title="Finished since you last viewed this thread. This is not a check result."
							>
								<Check size={11} aria-hidden="true" /> Done
							</span>
						) : (
							<>
								<span className="status-dot" />
								{label}
							</>
						)}
					</span>
				</button>
			)}
			{actions && !renaming && (
				<button
					type="button"
					className="task-archive-action"
					aria-label={`${action} thread: ${task.title}`}
					title={
						blocked
							? "Stop or finish this thread and resolve approvals before archiving it."
							: `${action} thread`
					}
					disabled={blocked}
					onClick={() => actions.archive(!task.archived)}
				>
					<ArchiveIcon size={14} aria-hidden="true" />
				</button>
			)}
			{anchor && !renaming && (
				<ThreadHoverCard
					task={task}
					subThreads={subThreads}
					anchor={anchor}
					right={right}
				/>
			)}
		</span>
	);
}

/** The thread's name, editable in place: Enter saves, Escape or leaving cancels. */
function RenameField(props: {
	task: Task;
	done: () => void;
	rename: (title: string) => Promise<void>;
}) {
	const { task, done, rename } = props;
	const [value, setValue] = useState(task.title);
	const [saving, setSaving] = useState(false);
	const input = useRef<HTMLInputElement>(null);
	useEffect(() => {
		input.current?.focus();
		input.current?.select();
	}, []);
	async function save() {
		const title = value.trim();
		if (!title || title === task.title) return done();
		setSaving(true);
		try {
			await rename(title);
			done();
		} catch {
			// The list shows the error; keep editing so the name is not lost.
			setSaving(false);
			input.current?.focus();
		}
	}
	return (
		<span className="task-card task-card-renaming">
			<input
				ref={input}
				className="task-rename"
				aria-label="Thread name"
				value={value}
				maxLength={200}
				disabled={saving}
				onChange={(event) => setValue(event.target.value)}
				onKeyDown={(event) => {
					event.stopPropagation();
					if (event.key === "Enter") void save();
					if (event.key === "Escape") done();
				}}
				onBlur={() => !saving && done()}
			/>
		</span>
	);
}
