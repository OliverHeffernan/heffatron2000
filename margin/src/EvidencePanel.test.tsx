import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { EvidencePanel } from "./EvidencePanel";
import { resetDemo } from "./demo";

describe("execution evidence presentation", () => {
  it("does not derive success from review prose or command output", () => {
    const task = resetDemo("failed").tasks[0];
    task.snapshots[0].review!.summary = "All checks passed";
    task.evidence[0].output = "All checks passed <script>alert(1)</script>";
    const html = renderToStaticMarkup(
      <EvidencePanel task={task} snapshot={task.snapshots[0]} demo={false} />,
    );
    expect(html).toContain("Failed · exit 1");
    expect(html).not.toContain("Passed · exit 0");
    expect(html).not.toContain("<script>");
    expect(html).toContain("&lt;script&gt;");
  });

  it("retains command evidence even before a review snapshot exists", () => {
    const task = resetDemo("review").tasks[0];
    task.snapshots = [];
    const html = renderToStaticMarkup(
      <EvidencePanel task={task} demo={false} />,
    );
    expect(html).toContain("No snapshot yet");
    expect(html).toContain(task.evidence[0].command);
    expect(html).toContain("Passed · exit 0");
  });

  it("makes missing, stale, and unfinished results explicit", () => {
    const task = resetDemo("stale").tasks[0];
    const snapshot = task.snapshots[0];
    expect(
      renderToStaticMarkup(
        <EvidencePanel task={task} snapshot={snapshot} demo />,
      ),
    ).toContain("Simulated · Passed · exit 0 · stale");
    task.evidence[0].exitCode = null;
    task.evidence[0].finishedAt = null;
    const running = renderToStaticMarkup(
      <EvidencePanel task={task} snapshot={snapshot} demo />,
    );
    expect(running).toContain("Running / unfinished");
    expect(running).not.toContain("Passed · exit 0");
    task.evidence = [];
    expect(
      renderToStaticMarkup(
        <EvidencePanel task={task} snapshot={snapshot} demo />,
      ),
    ).toContain("Not run");
  });
});
