import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { TaskList } from "./TaskList";
import { resetDemo } from "./demo";
import type { Task } from "./types";

const labels = {
  idle: "Ready",
  running: "Working",
  reviewing: "Reviewing",
  asking: "Answering",
  needsApproval: "Approval needed",
  error: "Needs attention",
  interrupted: "Interrupted",
};
const render = (tasks: Task[]) =>
  renderToStaticMarkup(
    <TaskList
      tasks={tasks}
      selected=""
      select={() => {}}
      viewing={false}
      labels={labels}
    />,
  );

describe("thread sidebar", () => {
  beforeEach(() => {
    vi.stubGlobal("localStorage", { getItem: () => null });
  });
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  it("separates working threads below other threads without shuffling either group or the source list", () => {
    const tasks = resetDemo("threads").tasks;
    tasks.push({
      ...structuredClone(tasks[0]),
      id: "approval",
      title: "Approve dependencies",
      status: "needsApproval",
    });
    tasks.push({
      ...structuredClone(tasks[0]),
      id: "error",
      title: "Failed build",
      status: "error",
    });
    const original = tasks.map((task) => task.title);
    const html = render(tasks);
    const expected = [
      "Safer request retries",
      "Add keyboard shortcuts",
      "New thread",
      "Approve dependencies",
      "Failed build",
      "Refine search results",
      "Review cache boundaries",
      "Explain pagination",
    ];
    const positions = expected.map((title) => html.indexOf(title));
    expect(positions.every((position) => position >= 0)).toBe(true);
    expect(positions).toEqual([...positions].sort((a, b) => a - b));
    expect(tasks.map((task) => task.title)).toEqual(original);
    const top = html.match(/<div class="task-list-top"[^>]*>(.*?)<\/div>/)?.[1];
    const bottom = html.match(/<div class="task-list-working"[^>]*>(.*?)<\/div>/)?.[1];
    expect(top).toBeDefined();
    expect(bottom).toBeDefined();
    for (const title of expected.slice(0, 5)) {
      expect(top).toContain(title);
      expect(bottom).not.toContain(title);
    }
    for (const title of expected.slice(5)) {
      expect(bottom).toContain(title);
      expect(top).not.toContain(title);
    }
    expect(html.match(/role="group"/g)).toHaveLength(2);
  });

  it("renders only populated regions, including working-only and empty lists", () => {
    const task = resetDemo("review").tasks[0];
    expect(render([task])).toContain('class="task-list-top"');
    expect(render([task])).not.toContain('class="task-list-working"');
    expect(render([{ ...task, status: "running" }])).toContain(
      'class="task-list-working"',
    );
    expect(render([{ ...task, status: "running" }])).not.toContain(
      'class="task-list-top"',
    );
    expect(render([])).toBe("");
  });

  it("keeps archived threads out of the active list and provides a sibling restore action", () => {
    const task = resetDemo("review").tasks[0];
    const archived = { ...task, id: "archived", title: "Saved old thread", archived: true };
    expect(render([task, archived])).not.toContain("Saved old thread");
    const html = renderToStaticMarkup(
      <TaskList tasks={[task, archived]} selected={archived.id} select={() => {}} viewing={false} labels={labels} archivedView onArchive={() => {}} />,
    );
    expect(html).toContain("Saved old thread");
    expect(html).not.toContain(task.title);
    expect(html).toContain('aria-label="Restore thread: Saved old thread"');
    expect(html).toContain('aria-current="page"');
    expect(html).toContain('aria-label="Done, not yet viewed"');
    expect(html).toContain('class="task-project"');
    expect(html).toContain(task.branch);
    expect(html.match(/<button\b/g)).toHaveLength(2);
    expect(html).toMatch(/<\/button><button[^>]*class="task-archive-action"/);
    expect(html).not.toContain('disabled=""');
  });

  it("disables archiving for busy or approval-needed rows without hiding their status", () => {
    const task = resetDemo("review").tasks[0];
    for (const status of Object.keys(labels) as Task["status"][]) {
      for (const approvals of [[], resetDemo("approval").tasks[0].approvals]) {
        const html = renderToStaticMarkup(
          <TaskList tasks={[{ ...task, status, approvals }]} selected="" select={() => {}} viewing={false} labels={labels} onArchive={() => {}} />,
        );
        expect(html).toContain(`aria-label="Archive thread: ${task.title}"`);
        expect(html.includes('disabled=""')).toBe(["running", "reviewing", "asking", "needsApproval"].includes(status) || approvals.length > 0);
        expect(html).toMatch(/<\/button><button[^>]*class="task-archive-action"/);
      }
    }
    expect(render([task])).not.toContain('class="task-archive-action"');
  });

  it("shows each thread's project basename rather than its worktree, preserving its branch", () => {
    const task = resetDemo("review").tasks[0];
    for (const repoPath of [
      "/Users/dev/atlas",
      "/Users/dev/atlas/",
      "C:\\Users\\dev\\atlas",
      "C:\\Users\\dev\\atlas\\",
    ]) {
      const html = render([
        { ...task, repoPath, worktreePath: "/worktrees/not-the-project" },
        { ...task, id: "working", status: "running", repoPath },
      ]);
      expect(html.match(/class="task-project"[^>]*>atlas<\/span>/g)).toHaveLength(2);
      expect(html).not.toContain("not-the-project");
      expect(html).toContain(`<span class="task-branch">${task.branch}</span>`);
    }
    expect(render([{ ...task, branch: "" }])).toContain("Preparing worktree");
  });

  it("labels no-project threads without a fake pending branch or scratch path", () => {
    const task = { ...resetDemo("review").tasks[0], repoPath: "", branch: "", worktreePath: "/private/scratch/thread" };
    const html = render([task]);
    expect(html).toContain('class="task-project" title="No project">No project</span>');
    expect(html).not.toContain("Preparing worktree");
    expect(html).not.toContain('class="task-branch"');
    expect(html).not.toContain(task.worktreePath);
  });

  it("retains each status label when no completion is unread", () => {
    const task = resetDemo("review").tasks[0];
    for (const status of Object.keys(labels) as Task["status"][]) {
      const html = render([
        { ...task, status, messages: [], conversations: [], snapshots: [] },
      ]);
      expect(html).toContain(`<span class="status-dot"></span>${labels[status]}`);
      expect(html).toContain(
        ["running", "reviewing", "asking"].includes(status)
          ? 'class="task-list-working"'
          : 'class="task-list-top"',
      );
    }
  });

  it("keeps saved completions read until the saved result identity changes", () => {
    const task = resetDemo("review").tasks[0];
    vi.stubGlobal("localStorage", {
      getItem: () =>
        JSON.stringify({
          [task.id]: JSON.stringify([
            task.messages.at(-1)?.id,
            task.snapshots.at(-1)?.id,
            task.conversations.map((conversation) => conversation.messages.at(-1)?.id),
          ]),
        }),
    });
    expect(render([task])).not.toContain('aria-label="Done, not yet viewed"');
    const refreshed = { ...task, evidence: [], createdAt: "2030-01-01" };
    expect(render([refreshed])).not.toContain('aria-label="Done, not yet viewed"');
    expect(render([
      {
        ...refreshed,
        messages: [
          ...task.messages,
          {
            id: "new-result",
            role: "assistant",
            text: "Another result",
            createdAt: task.createdAt,
          },
        ],
      },
    ])).toContain('aria-label="Done, not yet viewed"');
  });

  it("marks completed results, not fresh threads, unfinished work, errors, or approvals", () => {
    const completed = resetDemo("review").tasks[0];
    expect(render([completed])).toContain('aria-label="Done, not yet viewed"');
    expect(render([resetDemo("failed").tasks[0]])).toContain(
      'aria-label="Done, not yet viewed"',
    );
    const fresh: Task = {
      ...completed,
      snapshots: [],
      conversations: [],
      messages: [
        {
          id: "setup",
          role: "system",
          text: "Worktree created",
          createdAt: completed.createdAt,
        },
      ],
    };
    expect(render([fresh])).not.toContain('aria-label="Done, not yet viewed"');
    for (const status of [
      "running",
      "reviewing",
      "asking",
      "needsApproval",
      "error",
      "interrupted",
    ] as const) {
      expect(render([{ ...completed, status }])).not.toContain(
        'aria-label="Done, not yet viewed"',
      );
    }
    expect(render([{ ...completed, error: "Review failed" }])).not.toContain(
      'aria-label="Done, not yet viewed"',
    );
    const answered: Task = {
      ...fresh,
      conversations: [
        {
          snapshotId: "saved",
          stepId: "step",
          messages: [
            {
              id: "reply",
              role: "assistant",
              text: "The edge case is handled here.",
              createdAt: completed.createdAt,
            },
          ],
        },
      ],
    };
    expect(render([answered])).toContain('aria-label="Done, not yet viewed"');
    expect(render([{ ...completed, snapshots: [] }])).toContain(
      'aria-label="Done, not yet viewed"',
    );
  });
});
