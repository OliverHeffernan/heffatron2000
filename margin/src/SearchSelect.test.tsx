import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it, vi } from "vitest";
import { SearchSelect } from "./SearchSelect";

const options = [
  { value: "refs/heads/main", label: "main" },
  { value: "refs/remotes/origin/main", label: "origin/main", description: "Cached remote branch" },
];

describe("searchable select trigger", () => {
  it("shows the selected display name, not its opaque value, with an accessible label", () => {
    const onChange = vi.fn();
    const html = renderToStaticMarkup(<SearchSelect label="Compare against" value="refs/remotes/origin/main" options={options} onChange={onChange} />);
    expect(html).toContain(">Compare against</span>");
    expect(html).toContain(">origin/main</span>");
    expect(html).not.toContain("refs/remotes/");
    expect(html).toContain('aria-labelledby=');
    expect(html).toContain('type="button"');
    expect(html).toContain('aria-haspopup="listbox" aria-expanded="false"');
    expect(html).not.toContain('role="combobox"');
    expect(html).not.toContain('role="option"');
    expect(onChange).not.toHaveBeenCalled();
  });

  it("supports a disabled loading placeholder without inventing a selection", () => {
    const onChange = vi.fn();
    const html = renderToStaticMarkup(<SearchSelect label="Compare against" value="" options={[]} onChange={onChange} disabled placeholder="Loading branch refs…" />);
    expect(html).toContain('disabled=""');
    expect(html).toContain("Loading branch refs…");
    expect(html).toContain('aria-expanded="false"');
    expect(onChange).not.toHaveBeenCalled();
  });

  it("marks a removed reference unavailable rather than silently choosing another option", () => {
    const onChange = vi.fn();
    const html = renderToStaticMarkup(<SearchSelect label="Compare against" value="refs/heads/deleted" options={options} onChange={onChange} />);
    expect(html).toContain("Unavailable · refs/heads/deleted");
    expect(html).not.toContain(">main</span>");
    expect(onChange).not.toHaveBeenCalled();
  });
});
