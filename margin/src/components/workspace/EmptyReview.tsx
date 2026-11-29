import { ArrowRight } from "lucide-react";

interface EmptyReviewProps {
  agent: string;
  openChat: () => void;
}

/** The Change brief or Evidence of a thread that has not saved a change yet. */
export function EmptyReview({ agent, openChat }: EmptyReviewProps) {
  return (
    <div className="empty">
      <div className="empty-mark">/h</div>
      <h2>A review starts with a real change.</h2>
      <p>
        Work with {agent}, then capture the worktree diff. heffatron2000 will save a change brief
        and the execution evidence separately.
      </p>
      <button onClick={openChat}>
        Open coding conversation <ArrowRight size={14} />
      </button>
    </div>
  );
}
