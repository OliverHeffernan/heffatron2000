import { useState } from "react";
import type { DemoExample } from "../../lib/demo";

const examples: [DemoExample, string][] = [
  ["finished", "Finished task"],
  ["artifacts", "Inline HTML artifact"],
  ["diagrams", "Diagrams and code"],
  ["secrets", "Secret requested"],
  ["threads", "Thread activity"],
  ["subthreads", "Sub-threads"],
  ["failed", "Failed check"],
  ["stale", "Stale snapshot"],
  ["approval", "Approval requested"],
  ["empty", "Fresh empty state"],
];

/** The browser preview's example picker. The desktop app never shows it. */
export function DemoTools({ load }: { load: (example: DemoExample) => void }) {
  const [example, setExample] = useState<DemoExample>("finished");
  return (
    <details className="demo-tools">
      <summary>Browser demo · examples</summary>
      <div className="demo-toolbar">
        <span>
          <strong>Browser demo.</strong> Illustrative patches and simulated answers. No model, CLI,
          or local files connected.
        </span>
        <label>
          Explore
          <select
            value={example}
            onChange={(event) => {
              const next = event.target.value as DemoExample;
              setExample(next);
              load(next);
            }}
          >
            {examples.map(([value, label]) => (
              <option key={value} value={value}>
                {label}
              </option>
            ))}
          </select>
        </label>
        <button onClick={() => load(example)}>Reset demo</button>
      </div>
    </details>
  );
}
