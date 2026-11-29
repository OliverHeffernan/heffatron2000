import { widgetKeys, widgets, type Widget } from "../../lib/layout";
import { widgetIcons } from "./tabIcons";

/** An empty tab's choice of widgets. Each widget's letter key also chooses it. */
export function WidgetChooser({ choose }: { choose: (widget: Widget) => void }) {
  return (
    <div className="pane-widget-chooser">
      <h2>Choose a widget</h2>
      <p>Pick a widget or press its key.</p>
      <div className="pane-widget-options">
        {widgets.map(([widget, name]) => {
          const Icon = widgetIcons[widget];
          return (
            <button
              key={widget}
              aria-keyshortcuts={widgetKeys[widget]}
              onClick={() => choose(widget)}
            >
              <Icon size={18} aria-hidden="true" />
              <span>{name}</span>
              <kbd>{widgetKeys[widget].toUpperCase()}</kbd>
            </button>
          );
        })}
      </div>
    </div>
  );
}
