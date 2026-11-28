import { beforeEach, describe, expect, it, vi } from "vitest";
import type { Task } from "./types";

const mocks = vi.hoisted(() => ({
  invoke: vi.fn().mockResolvedValue(undefined),
  listen: vi.fn().mockResolvedValue(() => {}),
}));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: mocks.invoke,
  isTauri: () => true,
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: mocks.listen }));
import { api, desktop, desktopApi } from "./api";
import { demoApi, resetDemo } from "./demo";

describe("desktop bridge contract", () => {
  beforeEach(() => vi.clearAllMocks());
  it("selects the native bridge only when isTauri is true", () => {
    expect(desktop).toBe(true);
    expect(api).toBe(desktopApi);
  });
  it("maps every method to the specified command and argument names", async () => {
    const settings = { harness: "harness-a", executables: { "harness-a": "C:\\tools\\agent.cmd" }, model: null };
    await api.getState();
    await api.diagnostics();
    await api.listHarnesses();
    await api.listModels("harness-a");
    await api.pickProject();
    await api.saveSettings(settings);
    await api.listProjectBranches("/repo");
    await api.createTask("/repo", "Title");
    await api.setTaskArchived("task", true);
    await api.setTaskArchived("task", false);
    await api.sendMessage("task", "Message");
    await api.captureReview("task");
    await api.interrupt("task");
    await api.approve("task", "approval", "decline");
    await api.refreshTask("task");
    await api.listFiles("task", "src");
    await api.listBranches("task");
    await api.compareBranch("task", "refs/remotes/origin/main");
    await api.openTerminal("task", 80, 24);
    await api.openTerminal("task", 80, 24, { path: "src/file name.ts", line: 27 });
    await api.openTerminal("task", 80, 24, { path: "README.md" });
    await api.writeTerminal("session", "echo café\r");
    await api.resizeTerminal("session", 120, 40);
    await api.closeTerminal("session");
    expect(mocks.invoke.mock.calls).toEqual([
      ["get_state"],
      ["diagnostics"],
      ["list_harnesses"],
      ["list_models", { harness: "harness-a" }],
      ["pick_project"],
      ["save_settings", { settings }],
      ["list_project_branches", { repoPath: "/repo" }],
      ["create_task", { repoPath: "/repo", title: "Title", model: null }],
      ["set_task_archived", { taskId: "task", archived: true }],
      ["set_task_archived", { taskId: "task", archived: false }],
      ["send_message", { taskId: "task", text: "Message" }],
      ["capture_review", { taskId: "task" }],
      ["interrupt", { taskId: "task" }],
      [
        "approve",
        { taskId: "task", approvalId: "approval", decision: "decline" },
      ],
      ["refresh_task", { taskId: "task" }],
      ["list_files", { taskId: "task", path: "src" }],
      ["list_branches", { taskId: "task" }],
      ["compare_branch", { taskId: "task", baseRef: "refs/remotes/origin/main" }],
      ["open_terminal", { taskId: "task", cols: 80, rows: 24 }],
      ["open_terminal", { taskId: "task", cols: 80, rows: 24, path: "src/file name.ts", line: 27 }],
      ["open_terminal", { taskId: "task", cols: 80, rows: 24, path: "README.md", line: 1 }],
      ["write_terminal", { sessionId: "session", data: "echo café\r" }],
      ["resize_terminal", { sessionId: "session", cols: 120, rows: 40 }],
      ["close_terminal", { sessionId: "session" }],
    ]);
  });
  it("returns discovered models unchanged and propagates discovery errors", async () => {
    const models = [{ id: "provider/selectable-slug", name: "CLI model", description: "From the CLI", isDefault: true }];
    mocks.invoke.mockResolvedValueOnce(models);
    expect(await api.listModels("harness-a")).toEqual(models);
    mocks.invoke.mockRejectedValueOnce(new Error("model/list failed"));
    await expect(api.listModels("harness-a")).rejects.toThrow("model/list failed");
  });
  it("returns the backend harness list unchanged and passes the harness to models and task creation", async () => {
    const harnesses = [{ id: "harness-b", name: "Agent B", defaultExecutable: "agent-b", setupHint: "Install agent B." }];
    mocks.invoke.mockResolvedValueOnce(harnesses);
    expect(await api.listHarnesses()).toEqual(harnesses);
    await api.listModels("harness-b");
    await api.createTask("/repo", "With harness", "m", undefined, "harness-b");
    await api.createTask("/repo", "Both", null, { branchRef: "refs/heads/topic", checkoutMode: "new" }, "harness-b");
    await api.createTask("/repo", "Empty harness", null, undefined, "");
    expect(mocks.invoke.mock.calls).toEqual([
      ["list_harnesses"],
      ["list_models", { harness: "harness-b" }],
      ["create_task", { repoPath: "/repo", title: "With harness", model: "m", harness: "harness-b" }],
      ["create_task", { repoPath: "/repo", title: "Both", model: null, options: { branchRef: "refs/heads/topic", checkoutMode: "new" }, harness: "harness-b" }],
      ["create_task", { repoPath: "/repo", title: "Empty harness", model: null }],
    ]);
  });
  it("passes task model choices without changing global settings", async () => {
    await api.createTask("/repo", "First", "custom/model-a");
    await api.createTask("/repo", "Second", "custom/model-b");
    await api.createTask("/repo", "CLI default", null);
    expect(mocks.invoke.mock.calls).toEqual([
      ["create_task", { repoPath: "/repo", title: "First", model: "custom/model-a" }],
      ["create_task", { repoPath: "/repo", title: "Second", model: "custom/model-b" }],
      ["create_task", { repoPath: "/repo", title: "CLI default", model: null }],
    ]);
  });
  it("passes explicit branch/checkout choices and returns project checkout paths unchanged", async () => {
    const branches = [{ name: "topic", ref: "refs/heads/topic", checkoutPath: "/repo with spaces" }];
    mocks.invoke.mockResolvedValueOnce(branches);
    expect(await api.listProjectBranches("/repo")).toEqual(branches);
    await api.createTask("/repo", "Reuse", "custom/model", { branchRef: "refs/heads/topic", checkoutMode: "reuse" });
    await api.createTask("/repo", "New", null, { branchRef: "refs/remotes/origin/main", checkoutMode: "new" });
    expect(mocks.invoke.mock.calls).toEqual([
      ["list_project_branches", { repoPath: "/repo" }],
      ["create_task", { repoPath: "/repo", title: "Reuse", model: "custom/model", options: { branchRef: "refs/heads/topic", checkoutMode: "reuse" } }],
      ["create_task", { repoPath: "/repo", title: "New", model: null, options: { branchRef: "refs/remotes/origin/main", checkoutMode: "new" } }],
    ]);
    mocks.invoke.mockRejectedValueOnce(new Error("checkout unavailable"));
    await expect(api.createTask("/repo", "Stale", null, { branchRef: "refs/heads/topic", checkoutMode: "reuse" })).rejects.toThrow("checkout unavailable");
  });
  it("forwards raw terminal bytes and lifecycle events with an unsubscribe", async () => {
    const listener = vi.fn();
    const stop = vi.fn();
    mocks.listen.mockResolvedValueOnce(stop);
    expect(await api.subscribeTerminal(listener)).toBe(stop);
    expect(mocks.listen.mock.calls[0][0]).toBe("margin://terminal");
    const event = { sessionId: "session", data: [195, 169], exited: false, exitCode: null };
    mocks.listen.mock.calls[0][1]({ payload: event });
    expect(listener).toHaveBeenCalledWith(event);
    const exited = { sessionId: "session", data: [], exited: true, exitCode: 7 };
    mocks.listen.mock.calls[0][1]({ payload: exited });
    expect(listener).toHaveBeenLastCalledWith(exited);
  });
  it("forwards a full task event and returns its unsubscribe function", async () => {
    const listener = vi.fn();
    const stop = vi.fn();
    mocks.listen.mockResolvedValueOnce(stop);
    expect(await api.subscribe(listener)).toBe(stop);
    expect(mocks.listen.mock.calls[0][0]).toBe("margin://task");
    const task = { id: "task", messages: [] } as unknown as Task;
    mocks.listen.mock.calls[0][1]({ payload: task });
    expect(listener).toHaveBeenCalledWith(task);
  });
});

describe("simulated discovery and transcript fixtures", () => {
  beforeEach(() => vi.clearAllMocks());
  it("labels demo models as simulated and never queries the native CLI", async () => {
    const [harness] = await demoApi.listHarnesses();
    const models = await demoApi.listModels(harness.id);
    expect(models).toHaveLength(2);
    expect(models.every(model => model.id.startsWith("demo/") && model.name.includes("Simulated"))).toBe(true);
    expect(models.map(model => model.isDefault)).toEqual([true, false]);
    models[0].name = "Mutated by caller";
    expect((await demoApi.listModels(harness.id))[0].name).toBe("Simulated default model");
    expect(mocks.invoke).not.toHaveBeenCalled();
  });
  it("provides separate simulated consecutive and single tool groups", () => {
    const messages = resetDemo("review").tasks[0].messages;
    expect(messages.map(message => message.role)).toEqual(["user", "tool", "tool", "assistant", "tool"]);
    expect(messages.filter(message => message.role === "tool").every(message => message.text.startsWith("SIMULATED COMMAND:") && message.text.includes("No command ran."))).toBe(true);
  });
});
