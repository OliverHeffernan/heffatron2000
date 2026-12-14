import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { CircleAlert } from "lucide-react";
import { toNewAttachment, useAttachments } from "../../hooks/useAttachments";
import { useStickToBottom } from "../../hooks/useStickToBottom";
import { OpenSubThread } from "../../lib/allTasks";
import { api } from "../../lib/api";
import type { FileReference } from "../../lib/fileReferences";
import { errorText, interruptible, working } from "../../lib/format";
import { useHarnessName } from "../../lib/harnesses";
import type { ShortcutMap } from "../../lib/shortcuts";
import { openSecretRequests } from "../../lib/secrets";
import type { Task } from "../../lib/types";
import { SubThreadModal } from "../modal/SubThreadModal";
import { ThreadInfoPanel } from "../info/ThreadInfoPanel";
import { ApprovalRequest } from "./ApprovalRequest";
import { ChatSearch } from "./ChatSearch";
import { Composer } from "./Composer";
import { Conversation } from "./Conversation";
import { ModelPicker } from "./ModelPicker";
import { SecretForm } from "./SecretForm";
import { WorkspaceHeader } from "./WorkspaceHeader";

interface ChatWidgetProps {
  task: Task;
  update: (task: Task) => void;
  openReference: (reference: FileReference) => void;
  shortcuts?: ShortcutMap;
  /** Set inside a sub-thread modal: its sub-thread cards show in that modal. */
  openSubThread?: (id: string) => void;
  /** Places a thread in its workspace's panes; missing outside a workspace. */
  openThread?: OpenThread;
}

/** Puts a thread in the panes beside the chat it was opened from. */
export interface OpenThread {
  place: (taskId: string, where: "tab" | "split") => void;
  /** Opens a file from the thread's worktree in Neovim. */
  file: (taskId: string, reference: FileReference) => void;
}

/** Asks a chat, through its element, to open one of its sub-threads in its modal. */
export const openSubThreadEvent = "opensubthread";

/** A chat tab: one thread's conversation, approvals and composer. */
export function ChatWidget(props: ChatWidgetProps) {
  const { task, update, openReference, shortcuts, openThread } = props;
  const agent = useHarnessName(task.harness);
  const [draft, setDraft] = useState("");
  const attachments = useAttachments();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const secrets = task.archived || working(task) ? [] : openSecretRequests(task);
  const busy = task.archived || working(task) || pending || task.approvals.length > 0;
  /** While the agent works on a message, a new one steers that turn instead of waiting. */
  const steering = task.status === "running";
  /** /term opens a shell at once, even while the agent works or waits on an approval. */
  const terminal = draft.trim() === "/term" && !task.archived;
  const composerBlocked =
    busy && !terminal && !(steering && !pending && !task.approvals.length);
  /** The chat follows new output while the reader is at its end. */
  const follow = useStickToBottom<HTMLDivElement>(true, task.id);
  /** The pane passes a new `openReference` on every render; a stable one lets the
   *  conversation skip rendering while its thread is unchanged. */
  const openLatest = useRef(openReference);
  useLayoutEffect(() => {
    openLatest.current = openReference;
  });
  const openFile = useCallback((reference: FileReference) => openLatest.current(reference), []);
  /** The sub-thread open in a modal over this chat; the modal stays with the chat's tab. */
  const [subThread, setSubThread] = useState<string | null>(null);
  const nested = !!props.openSubThread;
  const section = useRef<HTMLElement>(null);
  useEffect(() => {
    const element = section.current;
    if (!element || nested) return;
    const open = (event: Event) => setSubThread((event as CustomEvent<string>).detail);
    element.addEventListener(openSubThreadEvent, open);
    return () => element.removeEventListener(openSubThreadEvent, open);
  }, [nested]);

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
    // A chat started without a prompt is named after its first message.
    const first = !task.messages.some((message) => message.role === "user");
    const title = text.split("\n")[0].trim().slice(0, 64);
    void run(async () => {
      await send(task.id, text, files.map(toNewAttachment));
      if (first && title && task.title.startsWith("Chat in ")) {
        update(await api.renameTask(task.id, title));
      }
    }, clear);
  }

  return (
    <OpenSubThread.Provider value={props.openSubThread ?? setSubThread}>
      <section
        ref={section}
        className="workspace widget-conversation"
        aria-label="Chat"
        data-chat-task={task.id}
        // Behind the sub-thread modal, this chat takes no focus or clicks.
        inert={!!subThread}
      >
        <div className="thread-info-layer">
          <div className="workspace-scroll" ref={follow.ref}>
            {working(task) && (
              <WorkspaceHeader task={task} agent={agent} />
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
              <Conversation task={task} agent={agent} openFile={openFile} />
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
            {secrets.length > 0 && (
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
          <ThreadInfoPanel task={task} />
        </div>
        <ChatSearch />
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
      </section>
      {subThread && !nested && (
        <SubThreadModal
          taskId={subThread}
          update={update}
          shortcuts={shortcuts}
          show={setSubThread}
          openThread={openThread}
          onClose={() => setSubThread(null)}
        />
      )}
    </OpenSubThread.Provider>
  );
}
