import { useState } from "react";
import { CircleAlert } from "lucide-react";
import { toNewAttachment, useAttachments } from "../../hooks/useAttachments";
import { useStickToBottom } from "../../hooks/useStickToBottom";
import { api, desktop } from "../../lib/api";
import type { FileReference } from "../../lib/fileReferences";
import { errorText, interruptible, working } from "../../lib/format";
import { useHarnessName } from "../../lib/harnesses";
import type { Widget } from "../../lib/layout";
import type { ShortcutMap } from "../../lib/shortcuts";
import { openSecretRequests } from "../../lib/secrets";
import type { Task } from "../../lib/types";
import { ApprovalRequest } from "./ApprovalRequest";
import { ChatSearch } from "./ChatSearch";
import { Composer } from "./Composer";
import { Conversation } from "./Conversation";
import { EvidencePanel } from "./EvidencePanel";
import { ModelPicker } from "./ModelPicker";
import { SecretForm } from "./SecretForm";
import { SnapshotNotices } from "./SnapshotNotices";
import { WorkspaceFooter } from "./WorkspaceFooter";
import { WorkspaceHeader } from "./WorkspaceHeader";

interface WorkspaceProps {
  task: Task;
  update: (task: Task) => void;
  /** Which of the thread's widgets this is: Chat or Evidence. */
  tab: Widget;
  openReference: (reference: FileReference) => void;
  shortcuts?: ShortcutMap;
}

/** The Chat and Evidence widgets, which share a thread's status and actions. */
export function Workspace({ task, update, tab, openReference, shortcuts }: WorkspaceProps) {
  const agent = useHarnessName(task.harness);
  const [draft, setDraft] = useState("");
  const attachments = useAttachments();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const snapshot = task.snapshots.at(-1);
  const secrets = task.archived || working(task) ? [] : openSecretRequests(task);
  const busy = task.archived || working(task) || pending || task.approvals.length > 0;
  /** While the agent works on a message, a new one steers that turn instead of waiting. */
  const steering = task.status === "running";
  /** /term opens a shell at once, even while the agent works or waits on an approval. */
  const terminal = draft.trim() === "/term" && !task.archived;
  const composerBlocked =
    busy && !terminal && !(steering && !pending && !task.approvals.length);
  const chat = tab === "conversation";
  /** The chat follows new output while the reader is at its end. */
  const follow = useStickToBottom<HTMLDivElement>(chat, task.id);

  const interrupt = () => void run(() => api.interrupt(task.id));
  /** Runs one action at a time and shows its failure above the widget. */
  async function run(action: () => Promise<unknown>, success?: () => void) {
    setPending(true);
    setError(null);
    try {
      await action();
      success?.();
    } catch (failure) {
      setError(errorText(failure));
    } finally {
      setPending(false);
    }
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
    // It does not wait for other actions, such as a steer the agent has not read yet.
    if (text === "/term") {
      setError(null);
      follow.pin();
      setDraft((current) => (current.trim() === text ? "" : current));
      // The thread's own update shows the terminal; the reply could be older than it.
      api.addInlineTerminal(task.id).catch((failure) => {
        setError(errorText(failure));
        setDraft((current) => current || text);
      });
      return;
    }
    const send = steering ? api.steerMessage : api.sendMessage;
    follow.pin();
    void run(() => send(task.id, text, files.map(toNewAttachment)), clear);
  }

  return (
    <section className={`workspace widget-${tab}`} aria-label={chat ? "Chat" : "Evidence"}>
      <div className="workspace-scroll" ref={follow.ref}>
        {working(task) && (
          <WorkspaceHeader task={task} agent={agent} interrupt={chat ? undefined : interrupt} />
        )}
        {(error || task.error) && (
          <div className="banner error" role="alert">
            <CircleAlert size={16} />
            <div>
              {error || task.error}
              <div className="caption">
                Your drafts and saved diffs are kept. Retry the action or inspect the coding
                conversation.
              </div>
            </div>
          </div>
        )}
        <div className="content">
          {snapshot && !chat && (
            <SnapshotNotices snapshot={snapshot} count={task.snapshots.length} agent={agent} />
          )}
          {chat ? (
            <Conversation task={task} agent={agent} openFile={openReference} />
          ) : (
            <EvidencePanel task={task} snapshot={snapshot} demo={!desktop} />
          )}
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
        {chat && secrets.length > 0 && (
          <SecretForm
            key={task.messages.at(-1)?.id}
            requests={secrets}
            agent={agent}
            pending={pending}
            submit={(values) => {
              follow.pin();
              void run(() => api.provideSecrets(task.id, values));
            }}
          />
        )}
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
      {!chat && <WorkspaceFooter task={task} agent={agent} />}
    </section>
  );
}
