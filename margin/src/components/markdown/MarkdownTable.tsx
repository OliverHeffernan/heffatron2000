import type { ComponentPropsWithoutRef } from "react";

/** Wide tables scroll sideways inside the message instead of overflowing the pane. */
export function MarkdownTable(props: ComponentPropsWithoutRef<"table">) {
  return (
    <div className="markdown-table" tabIndex={0}>
      <table {...props} />
    </div>
  );
}
