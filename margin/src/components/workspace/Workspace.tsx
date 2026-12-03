import { useState } from "react";
import { CircleAlert } from "lucide-react";
import { toNewAttachment, useAttachments } from "../../hooks/useAttachments";
import { api, desktop } from "../../lib/api";
import type { FileReference } from "../../lib/fileReferences";
import { errorText, interruptible, working } from "../../lib/format";
import { useHarnessName } from "../../lib/harnesses";
import type { Widget } from "../../lib/layout";
import type { ShortcutMap } from "../../lib/shortcuts";
import type { Task } from "../../lib/types";
import { ApprovalRequest } from "./ApprovalRequest";
import { BriefUnavailable } from "./BriefUnavailable";
import { ChangeBrief } from "./ChangeBrief";
import { ChatSearch } from "./ChatSearch";
import { Composer } from "./Composer";
import { Conversation } from "./Conversation";
import { EmptyReview } from "./EmptyReview";
import { EvidencePanel } from "./EvidencePanel";
import { Limitations } from "./Limitations";
import { ModelPicker } from "./ModelPicker";
import { SnapshotNotices } from "./SnapshotNotices";
import { WorkspaceFooter } from "./WorkspaceFooter";
import { WorkspaceHeader } from "./WorkspaceHeader";

interface WorkspaceProps {
  task: Task;
  update: (task: Task) => void;
  /** Which of the thread's review widgets this is: Chat, Change brief or Evidence. */
  tab: Widget;
  setTab: (widget: Widget) => void;
  openReference: (reference: FileReference) => void;
  shortcuts?: ShortcutMap;
}

/** The Chat, Change brief and Evidence widgets, which share a thread's status and actions. */
export function Workspace({ task, update, tab, setTab, openReference, shortcuts }: WorkspaceProps) {
  const agent = useHarnessName(task.harness);
  const [draft, setDraft] = useState("");
  const attachments = useAttachments();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const snapshot = task.snapshots.at(-1);
  const busy = task.archived || working(task) || pending || task.approvals.length > 0;
  /** While the agent works on a message, a new one steers that turn instead of waiting. */
  const steering = task.status === "running";
  const composerBlocked = busy && !(steering && !pending && !task.approvals.length);
  const chat = tab === "conversation";
  const open = (path: string) => openReference({ path });

  const interrupt = () => void run(() => api.interrupt(task.id));
  /** Runs one action at a time and shows its failure above the widget. */
  async function run(action: () => Promise<unknown>, success?: () => void) {
    setPending(true);
    setError(null);
    setNotice(null);
    try {
      await action();
      success?.();
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setPending(false);
    }
  }
  function capture() {
    if (!task.repoPath) return;
    void run(
      () => api.captureReview(task.id),
      () =>
        setNotice(
          "Review refresh requested. This brief will update when the explanation is ready.",
        ),
    );
  }
  function chooseModel(model: string | null) {
    void run(async () => update(await api.setTaskModel(task.id, model)));
  }
  function send() {
    const text = draft.trim();
    const files = attachments.items;
    const clear = () => {
      setDraft((current) => (current.trim() === text ? "" : current));
      attachments.remove(files.map((file) => file.id));
    };
    // /term opens a shell in the chat instead of messaging the agent; attachments stay.
    if (text === "/term") {
      void run(
        async () => update(await api.addInlineTerminal(task.id)),
        () => setDraft((current) => (current.trim() === text ? "" : current)),
      );
      return;
    }
    const send = steering ? api.steerMessage : api.sendMessage;
    void run(() => send(task.id, text, files.map(toNewAttachment)), clear);
  }

  function content() {
    if (tab === "evidence") {
      return (
        <>
          <EvidencePanel task={task} snapshot={snapshot} demo={!desktop} />
          {snapshot && <Limitations snapshot={snapshot} />}
        </>
      );
    }
    if (chat) return <Conversation task={task} agent={agent} openFile={openReference} />;
    if (!task.repoPath) return <BriefUnavailable />;
    if (!snapshot) return <EmptyReview agent={agent} openChat={() => setTab("conversation")} />;
    return <ChangeBrief snapshot={snapshot} open={open} showDiff={() => setTab("diff")} />;
  }

  return (
    <section className={`workspace widget-${tab}`} aria-label={chat ? "Chat" : "Review"}>
      <div className="workspace-scroll">
        {(tab === "brief" || working(task)) && (
          <WorkspaceHeader
            task={task}
            agent={agent}
            brief={tab === "brief"}
            busy={busy}
            pending={pending}
            capture={capture}
            refresh={() => void run(async () => update(await api.refreshTask(task.id)))}
            interrupt={chat ? undefined : interrupt}
          />
        )}
        {(error || task.error) && (
          <div className="banner error" role="alert">
            <CircleAlert size={16} />
            <div>
              {error || task.error}
              <div className="caption">
                Your drafts and saved reviews are kept. Retry the action or inspect the coding
                conversation.
              </div>
            </div>
          </div>
        )}
        {notice && (
          <div className="banner" role="status">
            {notice}
          </div>
        )}
        <div className="content">
          {snapshot && !chat && (
            <SnapshotNotices snapshot={snapshot} count={task.snapshots.length} agent={agent} />
          )}
          {content()}
        </div>
        {/* After the conversation, where the turn that asked is happening. */}
        {task.approvals.map((approval) => (
          <ApprovalRequest
            key={approval.id}
            approval={approval}
            pending={pending}
            decide={(decision) => void run(() => api.approve(task.id, approval.id, decision))}
          />
        ))}
      </div>
      {chat && <ChatSearch />}
      {chat && (
        <Composer
          value={draft}
          change={setDraft}
          disabled={composerBlocked}
          label={steering ? `Steer ${agent}…` : `Message ${agent}…`}
          sendShortcut={shortcuts?.prompt_send}
          submit={send}
          attachments={attachments.items}
          attach={(files) => void attachments.add(files)}
          detach={(id) => attachments.remove([id])}
          attachmentError={attachments.error}
          tools={
            <ModelPicker task={task} choose={chooseModel} disabled={task.archived || pending} />
          }
          interrupt={interruptible(task) ? interrupt : undefined}
        />
      )}
      {!chat && (
        <WorkspaceFooter
          task={task}
          agent={agent}
          evidence={tab === "evidence"}
          toggle={() => setTab(tab === "evidence" ? "brief" : "evidence")}
        />
      )}
    </section>
  );
}
