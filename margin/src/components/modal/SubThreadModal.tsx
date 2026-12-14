import { useContext } from "react";
import { Columns2, SquareArrowOutUpRight } from "lucide-react";
import { AllTasks } from "../../lib/allTasks";
import type { FileReference } from "../../lib/fileReferences";
import { useHarnessName } from "../../lib/harnesses";
import type { ShortcutMap } from "../../lib/shortcuts";
import type { Task } from "../../lib/types";
import { subThreadStatus, SubThreadStatusIcon } from "../messages/SubThreadMessage";
import { ChatWidget, type OpenThread } from "../workspace/ChatWidget";
import { PaneModal } from "./PaneModal";

interface SubThreadModalProps {
  taskId: string;
  update: (task: Task) => void;
  shortcuts?: ShortcutMap;
  /** Shows another sub-thread in this modal, for a card in this conversation. */
  show: (id: string) => void;
  /** Moves the sub-thread to a tab or split, or opens one of its files. */
  openThread?: OpenThread;
  onClose: () => void;
}

/** A thread's live conversation and composer, in a modal over the chat that opened it:
 *  one of its sub-threads, or a thread one of its replies messaged. */
export function SubThreadModal({ taskId, update, shortcuts, show, openThread, onClose }: SubThreadModalProps) {
  const task = useContext(AllTasks).find((item) => item.id === taskId);
  const agent = useHarnessName(task?.harness);
  if (!task) {
    return (
      <PaneModal title="Thread unavailable" onClose={onClose}>
        <div className="empty">
          <p>This thread is no longer in your history.</p>
        </div>
      </PaneModal>
    );
  }
  const { status, text } = subThreadStatus(task);
  const move = (where: "tab" | "split") => {
    onClose();
    openThread?.place(task.id, where);
  };
  return (
    <PaneModal
      className="sub-thread-modal"
      contentKey={task.id}
      title={task.title}
      subtitle={
        <>
          <span className={`sub-thread-status ${status}`}>
            <SubThreadStatusIcon status={status} />
            {text}
          </span>
          <span>
            {agent}
            {task.model ? ` · ${task.model}` : ""}
          </span>
        </>
      }
      actions={
        openThread && (
          <>
            <button
              type="button"
              className="icon"
              aria-label="Open as tab"
              title="Open as tab"
              onClick={() => move("tab")}
            >
              <SquareArrowOutUpRight size={15} aria-hidden="true" />
            </button>
            <button
              type="button"
              className="icon"
              aria-label="Open in split"
              title="Open in split"
              onClick={() => move("split")}
            >
              <Columns2 size={15} aria-hidden="true" />
            </button>
          </>
        )
      }
      onClose={onClose}
    >
      <ChatWidget
        key={task.id}
        task={task}
        update={update}
        openReference={(reference: FileReference) => openThread?.file(task.id, reference)}
        shortcuts={shortcuts}
        openSubThread={show}
        openThread={openThread}
      />
    </PaneModal>
  );
}
