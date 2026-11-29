import { widgets, type Widget } from "../../lib/layout";

interface EmptyWorkspaceProps {
  addTab: () => void;
  addWidget: (widget: Widget) => void;
}

/** A thread whose every pane was closed. The thread itself stays open. */
export function EmptyWorkspace({ addTab, addWidget }: EmptyWorkspaceProps) {
  return (
    <div className="pane-workspace-empty">
      <button aria-label="New tab" onClick={addTab}>
        New tab <kbd>⌘T / Ctrl+T</kbd>
      </button>
      <label>
        Add widget{" "}
        <select
          aria-label="Add widget"
          value=""
          onChange={(event) => addWidget(event.target.value as Widget)}
        >
          <option value="" disabled>
            Choose a widget…
          </option>
          {widgets.map(([key, name]) => (
            <option key={key} value={key}>
              {name}
            </option>
          ))}
        </select>
      </label>
    </div>
  );
}
