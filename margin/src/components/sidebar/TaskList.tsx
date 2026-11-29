import { useViewedCompletions } from "../../hooks/useViewedCompletions";
import { working } from "../../lib/format";
import type { Task } from "../../lib/types";
import { TaskRow } from "./TaskRow";
import "./TaskList.css";

interface TaskListProps {
  tasks: Task[];
  selected: string;
  select: (id: string) => void;
  /** The selected thread is on screen, so its finished result counts as viewed. */
  viewing: boolean;
  labels: Record<Task["status"], string>;
  onArchive?: (id: string, archived: boolean) => void;
  archivedView?: boolean;
}

/** The sidebar's threads. Working threads sit in their own group at the bottom. */
export function TaskList(props: TaskListProps) {
  const { tasks, selected, select, viewing, labels, onArchive, archivedView = false } = props;
  const unread = useViewedCompletions(tasks, selected, viewing);
  const visibleTasks = tasks.filter((task) => Boolean(task.archived) === archivedView);
  const otherTasks = visibleTasks.filter((task) => !working(task));
  const workingTasks = visibleTasks.filter(working);
  const rows = (items: Task[]) =>
    items.map((task) => (
      <TaskRow
        key={task.id}
        task={task}
        selected={selected === task.id}
        unread={unread(task)}
        label={labels[task.status]}
        select={() => select(task.id)}
        onArchive={onArchive && ((archived) => onArchive(task.id, archived))}
      />
    ));
  return (
    <>
      {otherTasks.length > 0 && (
        <div className="task-list-top" role="group" aria-label="Other threads">
          {rows(otherTasks)}
        </div>
      )}
      {workingTasks.length > 0 && (
        <div className="task-list-working" role="group" aria-label="Working threads">
          {rows(workingTasks)}
        </div>
      )}
    </>
  );
}
