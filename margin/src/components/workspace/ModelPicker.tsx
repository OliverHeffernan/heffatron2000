import { Cpu } from "lucide-react";
import { useModelOptions } from "../../hooks/useModelOptions";
import type { Task } from "../../lib/types";
import { SearchSelect } from "../search-select/SearchSelect";

interface ModelPickerProps {
  task: Task;
  /** Saves the thread's model; the next turn uses it. */
  choose: (model: string | null) => void;
  disabled: boolean;
}

/** The thread's model, which can change between messages. */
export function ModelPicker({ task, choose, disabled }: ModelPickerProps) {
  const models = useModelOptions(task.harness, task.model ? [task.model] : []);
  return (
    <SearchSelect
      label="Model"
      icon={<Cpu size={14} aria-hidden="true" />}
      value={task.model ?? ""}
      options={models.options}
      onChange={(model) => choose(model || null)}
      disabled={disabled}
    />
  );
}
