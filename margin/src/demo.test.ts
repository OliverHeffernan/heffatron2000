import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { demoApi, resetDemo } from "./demo";

describe("explicit browser demo", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    resetDemo("review");
  });
  afterEach(() => {
    vi.clearAllTimers();
    vi.useRealTimers();
  });

  it("freezes independent task models, including CLI default, across simultaneous turns", async () => {
    const original = (await demoApi.getState()).settings;
    const settings = { ...original, model: "configured-default" };
    await demoApi.saveSettings(settings);
    const first = await demoApi.createTask("/demo/project", "First", " custom/model-a ");
    const second = await demoApi.createTask("/demo/project", "Second", "custom/model-b");
    const cliDefault = await demoApi.createTask("/demo/project", "CLI default", null);
    const omitted = await demoApi.createTask("/demo/project", "Omitted");
    const blank = await demoApi.createTask("/demo/project", "Blank", "  ");
    expect((await demoApi.getState()).settings).toEqual(settings);
    const turns = [demoApi.sendMessage(first.id, "First request"), demoApi.sendMessage(second.id, "Second request")];
    await demoApi.saveSettings({ ...settings, model: "later-default" });
    expect((await demoApi.refreshTask(first.id)).status).toBe("running");
    expect((await demoApi.refreshTask(second.id)).status).toBe("running");
    await vi.runAllTimersAsync();
    await Promise.all(turns);
    for (const [task, model] of [[first, "custom/model-a"], [second, "custom/model-b"], [cliDefault, null], [omitted, null], [blank, null]] as const) {
      expect((await demoApi.refreshTask(task.id)).model).toBe(model);
    }
    await demoApi.saveSettings(original);
  });

  it("stores each thread's harness and reports different simulated models per harness", async () => {
    const [first, second] = await demoApi.listHarnesses();
    expect(first.id).not.toBe(second.id);
    const firstModels = (await demoApi.listModels(first.id)).map(model => model.id);
    const secondModels = (await demoApi.listModels(second.id)).map(model => model.id);
    expect(firstModels).not.toEqual(secondModels);
    await expect(demoApi.listModels("unknown-harness")).rejects.toThrow("Unknown demo harness");
    const { settings } = await demoApi.getState();
    expect((await demoApi.createTask("/demo/project", "Default")).harness).toBe(settings.harness);
    const chosen = await demoApi.createTask("/demo/project", "Chosen", secondModels[0], undefined, second.id);
    expect(chosen.harness).toBe(second.id);
    expect((await demoApi.refreshTask(chosen.id)).harness).toBe(second.id);
    await expect(demoApi.createTask("/demo/project", "Bad", null, undefined, "unknown-harness")).rejects.toThrow("Unknown demo harness");
    expect((await demoApi.diagnostics()).harnesses.map(item => item.id)).toEqual([first.id, second.id]);
  });

  it("offers a genuinely empty starting state", async () => {
    resetDemo("empty");
    expect((await demoApi.getState()).tasks).toEqual([]);
    const task = await demoApi.createTask("/demo/project", "A new task");
    expect(task.snapshots).toEqual([]);
    expect(task.evidence).toEqual([]);
    expect(task.messages).toEqual([]);
  });

  it("keeps no-project threads independent and chat history saved without Git artifacts", async () => {
    const first = await demoApi.createTask("", "Scratch conversation", " demo/model ");
    const second = await demoApi.createTask("", "Other scratch conversation");
    expect(first.repoPath).toBe("");
    expect(first.branch).toBe("");
    expect(first.model).toBe("demo/model");
    expect(first.worktreePath).toMatch(/^\/demo\/scratch\//);
    expect(second.worktreePath).not.toBe(first.worktreePath);
    expect(await demoApi.listProjectBranches("")).toEqual([]);
    expect(await demoApi.listFiles(first.id, "")).toEqual([]);
    await expect(demoApi.listBranches(first.id)).rejects.toThrow("no project");
    await expect(demoApi.compareBranch(first.id, "refs/heads/main")).rejects.toThrow("no project");
    await expect(demoApi.captureReview(first.id)).rejects.toThrow("no project");
    await expect(demoApi.createTask("", "Invalid", null, { branchRef: "refs/heads/main", checkoutMode: "reuse" })).rejects.toThrow("do not support branch");
    const turns = [demoApi.sendMessage(first.id, "Hello"), demoApi.sendMessage(second.id, "Independent")];
    await vi.runAllTimersAsync();
    await Promise.all(turns);
    const saved = await demoApi.refreshTask(first.id);
    expect(saved.worktreePath).toBe(first.worktreePath);
    expect(saved.status).toBe("idle");
    expect(saved.messages.map(message => message.role)).toEqual(["user", "assistant"]);
    expect(saved.messages[0].text).toBe("Hello");
    expect(saved.messages[1].text).not.toContain("Capture change review");
    expect(saved.snapshots).toEqual([]);
    expect(saved.evidence).toEqual([]);
    expect(saved.conversations).toEqual([]);
    expect((await demoApi.getState()).tasks.find(task => task.id === first.id)).toEqual(saved);
    expect(await demoApi.setTaskArchived(first.id, true)).toEqual({ ...saved, archived: true });
    expect(await demoApi.setTaskArchived(first.id, false)).toEqual(saved);
  });

  it("offers illustrative branch choices, isolated worktrees and existing-checkout reuse", async () => {
    const repo = "/demo/project";
    const choices = await demoApi.listProjectBranches(repo);
    expect(choices.find(branch => branch.ref === "refs/heads/main")?.checkoutPath).toBe(repo);
    expect(choices.find(branch => branch.ref === "refs/remotes/origin/main")?.checkoutPath).toBeNull();
    choices[0].checkoutPath = "caller mutation";
    expect((await demoApi.listProjectBranches(repo))[0].checkoutPath).toBe(repo);
    const first = await demoApi.createTask(repo, "First", null, { branchRef: "refs/heads/main", checkoutMode: "reuse" });
    const second = await demoApi.createTask(repo, "Second", null, { branchRef: "refs/heads/main", checkoutMode: "reuse" });
    expect(first.worktreePath).toBe(repo);
    expect(first.branch).toBe("main");
    expect(second.worktreePath).toBe(first.worktreePath);
    for (const branchRef of ["refs/heads/feature", "refs/remotes/origin/main"]) {
      await expect(demoApi.createTask(repo, "Unavailable", null, { branchRef, checkoutMode: "reuse" })).rejects.toThrow("No valid existing checkout");
      const isolated = await demoApi.createTask(repo, "Isolated", null, { branchRef, checkoutMode: "new" });
      expect(isolated.worktreePath).not.toBe(repo);
      expect(isolated.branch).toMatch(/^demo\/demo-/);
      expect((await demoApi.listProjectBranches(repo)).find(branch => branch.ref === `refs/heads/${isolated.branch}`)?.checkoutPath).toBe(isolated.worktreePath);
    }
    await expect(demoApi.createTask(repo, "Invalid", null, { branchRef: "--help", checkoutMode: "new" })).rejects.toThrow("Select an existing");
    const turn = demoApi.sendMessage(first.id, "Use existing checkout");
    await expect(demoApi.sendMessage(second.id, "Overlap")).rejects.toThrow("Another thread is active");
    await expect(demoApi.captureReview(second.id)).rejects.toThrow("Another thread is active");
    await expect(demoApi.createTask(repo, "Busy", null, { branchRef: "refs/heads/main", checkoutMode: "reuse" })).rejects.toThrow("Another thread is active");
    expect((await demoApi.refreshTask(second.id)).messages).toEqual([]);
    await vi.runAllTimersAsync();
    await turn;
    const review = demoApi.captureReview(second.id);
    await vi.runAllTimersAsync();
    await review;
    expect((await demoApi.refreshTask(second.id)).status).toBe("idle");
  });

  it("archives and restores without changing history, and requires restoration before new turns", async () => {
    const task = (await demoApi.getState()).tasks[0];
    const listener = vi.fn();
    const stop = await demoApi.subscribe(listener);
    const archived = await demoApi.setTaskArchived(task.id, true);
    expect(archived).toEqual({ ...task, archived: true });
    expect(listener).toHaveBeenLastCalledWith(archived);
    archived.messages.length = 0;
    await expect(demoApi.sendMessage(task.id, "Must not run")).rejects.toThrow("Restore");
    await expect(demoApi.captureReview(task.id)).rejects.toThrow("Restore");
    expect(await demoApi.refreshTask(task.id)).toEqual({ ...task, archived: true });
    expect(await demoApi.setTaskArchived(task.id, false)).toEqual(task);
    expect((await demoApi.getState()).tasks[0]).toEqual(task);
    const response = demoApi.sendMessage(task.id, "Continue after restoring");
    await vi.runAllTimersAsync();
    await response;
    expect((await demoApi.refreshTask(task.id)).messages.at(-2)?.text).toBe("Continue after restoring");
    stop();
  });

  it("refuses to archive every busy state, approvals, and in-flight demo turns", async () => {
    for (const task of resetDemo("threads").tasks.filter(task => ["running", "reviewing", "asking"].includes(task.status))) {
      await expect(demoApi.setTaskArchived(task.id, true)).rejects.toThrow("Stop or finish");
      expect((await demoApi.refreshTask(task.id)).archived).toBe(false);
    }
    const approval = resetDemo("approval").tasks[0];
    await expect(demoApi.setTaskArchived(approval.id, true)).rejects.toThrow("resolve approvals");
    const task = resetDemo("review").tasks[0];
    for (const start of [() => demoApi.sendMessage(task.id, "Work"), () => demoApi.captureReview(task.id)]) {
      const response = start();
      await expect(demoApi.setTaskArchived(task.id, true)).rejects.toThrow("Stop or finish");
      await vi.runAllTimersAsync();
      await response;
    }
    expect((await demoApi.setTaskArchived(task.id, true)).archived).toBe(true);
  });

  it("offers explicitly illustrative branch comparisons without saving reviews", async () => {
    const task = (await demoApi.getState()).tasks[0];
    const branches = await demoApi.listBranches(task.id);
    expect(branches.every((branch) => branch.name.includes("illustrative"))).toBe(true);
    expect(branches.some((branch) => branch.ref === "refs/remotes/origin/main")).toBe(true);
    const comparison = await demoApi.compareBranch(task.id, branches[0].ref);
    expect(comparison.baseCommit).toContain("illustrative:");
    expect(comparison.review).toBeNull();
    expect((await demoApi.refreshTask(task.id)).snapshots).toEqual(task.snapshots);
    await expect(demoApi.compareBranch(task.id, "--help")).rejects.toThrow("illustrative");
    await expect(demoApi.listBranches("missing")).rejects.toThrow("no longer exists");
  });

  it("never executes a shell in the browser demo", async () => {
    const listener = vi.fn();
    const stop = await demoApi.subscribeTerminal(listener);
    await expect(demoApi.openTerminal("task", 80, 24)).rejects.toThrow("unavailable");
    await expect(demoApi.writeTerminal("session", "ls\r")).rejects.toThrow("unavailable");
    await expect(demoApi.resizeTerminal("session", 80, 24)).rejects.toThrow("unavailable");
    await expect(demoApi.closeTerminal("session")).rejects.toThrow("unavailable");
    expect(listener).not.toHaveBeenCalled();
    stop();
  });

  it("routes questions and edit requests through the same ordinary chat", async () => {
    const task = (await demoApi.getState()).tasks[0];
    for (const text of ["Why exclude POST?", "Add HEAD coverage"]) {
      const response = demoApi.sendMessage(task.id, text);
      expect((await demoApi.refreshTask(task.id)).status).toBe("running");
      expect((await demoApi.refreshTask(task.id)).messages.at(-1)?.text).toBe(text);
      await vi.runAllTimersAsync();
      await response;
    }
    const after = await demoApi.refreshTask(task.id);
    expect(after.messages.filter(message => message.role === "user").slice(-2).map(message => message.text)).toEqual(["Why exclude POST?", "Add HEAD coverage"]);
    expect(after.messages.at(-1)?.text).toContain(`does not run ${(await demoApi.listHarnesses()).find(harness => harness.id === task.harness)?.name}`);
    expect(after.conversations).toEqual([]);
    expect(after.snapshots).toEqual(task.snapshots);
    expect(after.evidence).toEqual(task.evidence);
  });

  it("interruption prevents a delayed simulated answer", async () => {
    const task = (await demoApi.getState()).tasks[0];
    const response = demoApi.sendMessage(task.id, "Change something");
    await demoApi.interrupt(task.id);
    await vi.runAllTimersAsync();
    await response;
    const after = await demoApi.refreshTask(task.id);
    expect(after.status).toBe("interrupted");
    expect(after.messages).toHaveLength(task.messages.length + 1);
  });

  it("a new message after interruption cannot revive the cancelled response", async () => {
    const task = (await demoApi.getState()).tasks[0];
    const first = demoApi.sendMessage(task.id, "First request");
    await demoApi.interrupt(task.id);
    const second = demoApi.sendMessage(task.id, "Second request");
    await vi.runAllTimersAsync();
    await Promise.all([first, second]);
    const after = await demoApi.refreshTask(task.id);
    expect(
      after.messages.filter((message) => message.role === "assistant"),
    ).toHaveLength(2);
    expect(
      after.messages.filter((message) => message.role === "user"),
    ).toHaveLength(3);
  });

  it("recapturing preserves the saved patch without rerunning evidence", async () => {
    const task = (await demoApi.getState()).tasks[0];
    const saved = task.snapshots[0];
    const capture = demoApi.captureReview(task.id);
    await vi.runAllTimersAsync();
    await capture;
    const after = await demoApi.refreshTask(task.id);
    expect(after.snapshots).toHaveLength(2);
    expect(after.snapshots[0]).toEqual(saved);
    expect(after.snapshots[1].id).not.toBe(saved.id);
    expect(after.snapshots[1].diff).toEqual(saved.diff);
    expect(after.evidence).toEqual(task.evidence);
  });

  it("reset cannot resurrect an old task from an in-flight response", async () => {
    const task = (await demoApi.getState()).tasks[0];
    const updates = vi.fn();
    const stop = await demoApi.subscribe(updates);
    const response = demoApi.sendMessage(task.id, "Start work");
    resetDemo("empty");
    updates.mockClear();
    await vi.runAllTimersAsync();
    await response;
    expect((await demoApi.getState()).tasks).toEqual([]);
    expect(updates).not.toHaveBeenCalled();
    stop();
  });

  it("exposes failure, stale, and approval states honestly", async () => {
    expect(resetDemo("failed").tasks[0].evidence[0].exitCode).toBe(1);
    const stale = resetDemo("stale").tasks[0];
    expect(stale.snapshots[0].stale).toBe(true);
    expect(stale.evidence[0].stale).toBe(true);
    const approval = resetDemo("approval").tasks[0];
    await demoApi.approve(approval.id, approval.approvals[0].id, "decline");
    const after = await demoApi.refreshTask(approval.id);
    expect(after.approvals).toEqual([]);
    expect(after.messages.at(-1)?.text).toContain("Nothing executed");
  });
});
