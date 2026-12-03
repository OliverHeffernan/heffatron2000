import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { api } from "../../lib/api";
import {
	age,
	errorText,
	lastActivity,
	statusText,
	time,
} from "../../lib/format";
import { useHarnessName } from "../../lib/harnesses";
import type { Task, ThreadDetails } from "../../lib/types";
import "./ThreadHoverCard.css";

/** Details fetched in the last 20 seconds, so moving between rows does not rerun Git and gh. */
const cache = new Map<
	string,
	{ at: number; details: Promise<ThreadDetails> }
>();
function details(taskId: string) {
	const cached = cache.get(taskId);
	if (cached && Date.now() - cached.at < 20_000) return cached.details;
	const fetched = api.threadDetails(taskId);
	cache.set(taskId, { at: Date.now(), details: fetched });
	fetched.catch(() => cache.delete(taskId));
	return fetched;
}

interface ThreadHoverCardProps {
	task: Task;
	subThreads: number;
	/** The row the card is beside. */
	anchor: DOMRect;
	/** The sidebar is on the right, so the card opens to the row's left. */
	right: boolean;
}

function snippet(task: Task) {
	const message = [...task.messages]
		.reverse()
		.find((m) => m.role === "assistant" || m.role === "user");
	if (!message) return null;
	const text = message.text
		.replace(/```[\s\S]*?```/g, "[code]")
		.replace(/\s+/g, " ")
		.trim();
	return {
		who: message.role === "user" ? "You" : "Agent",
		text: text.length > 180 ? `${text.slice(0, 180)}…` : text,
	};
}

function changes(d: ThreadDetails) {
	const parts = [
		d.staged && `${d.staged} staged`,
		d.unstaged && `${d.unstaged} modified`,
		d.untracked && `${d.untracked} untracked`,
	].filter(Boolean);
	return parts.length ? parts.join(" · ") : "No uncommitted changes";
}

function commits(d: ThreadDetails) {
	if (!d.upstream) return "No upstream branch";
	return `${d.ahead ?? 0} ahead · ${d.behind ?? 0} behind ${d.upstream}`;
}

/** A thread's full title, path, Git and PR state, agent, status and latest message. */
export function ThreadHoverCard({
	task,
	subThreads,
	anchor,
	right,
}: ThreadHoverCardProps) {
	const agent = useHarnessName(task.harness);
	const [info, setInfo] = useState<ThreadDetails | null>(null);
	const [error, setError] = useState("");
	useEffect(() => {
		if (!task.repoPath) return;
		let alive = true;
		details(task.id)
			.then((value) => alive && setInfo(value))
			.catch((failure) => alive && setError(errorText(failure)));
		return () => {
			alive = false;
		};
	}, [task.id, task.repoPath]);
	const last = snippet(task);
	const turns = task.messages.filter(
		(m) => m.role === "user" || m.role === "thread",
	).length;
	const since = task.statusSince;
	const top = Math.max(8, Math.min(anchor.top, window.innerHeight - 340));
	const style = right
		? { top, right: window.innerWidth - anchor.left + 8 }
		: { top, left: anchor.right + 8 };
	return createPortal(
		<div className="thread-hover-card" role="tooltip" style={style}>
			<div className="thc-title">{task.title}</div>
			<div className="thc-path">{task.worktreePath}</div>
			{task.repoPath && (
				<dl>
					<dt>Branch</dt>
					<dd className="mono">{task.branch || "Preparing worktree"}</dd>
					{info?.error || error ? (
						<>
							<dt>Git</dt>
							<dd>{info?.error || error}</dd>
						</>
					) : (
						<>
							<dt>Commits</dt>
							<dd>{info ? commits(info) : "Reading…"}</dd>
							<dt>Changes</dt>
							<dd>{info ? changes(info) : "Reading…"}</dd>
							<dt>Pull request</dt>
							<dd>
								{!info ? (
									"Checking…"
								) : info.pullRequest ? (
									<>
										#{info.pullRequest.number} ·{" "}
										{info.pullRequest.state.toLowerCase()}
										{info.pullRequest.checks && (
											<span className={`thc-checks ${info.pullRequest.checks}`}>
												{" "}
												· checks {info.pullRequest.checks}
											</span>
										)}
									</>
								) : (
									"None"
								)}
							</dd>
						</>
					)}
				</dl>
			)}
			<dl>
				<dt>Agent</dt>
				<dd>
					{agent}
					{task.model ? ` · ${task.model}` : " · default model"}
					{task.effort ? ` · ${task.effort}` : ""}
				</dd>
				<dt>Status</dt>
				<dd className={task.status}>
					<span className="status-dot" /> {statusText[task.status]}
					{since &&
						` for ${age(since) === "now" ? "under a minute" : age(since)}`}
				</dd>
			</dl>
			{last && (
				<p className="thc-snippet">
					<span>{last.who}:</span> {last.text}
				</p>
			)}
			<div className="thc-foot">
				Created {time(task.createdAt)} · {turns}{" "}
				{turns === 1 ? "turn" : "turns"}
				{subThreads > 0 &&
					` · ${subThreads} sub-thread${subThreads === 1 ? "" : "s"}`}
				{" · active "}
				{age(lastActivity(task)) === "now"
					? "now"
					: `${age(lastActivity(task))} ago`}
			</div>
		</div>,
		document.body,
	);
}
