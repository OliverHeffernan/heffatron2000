import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { Messages } from "./Messages";
import type { Message } from "./types";

const message = (id: string, role: Message["role"], text: string): Message => ({ id, role, text, createdAt: "2026-11-27T12:00:00Z" });
describe("chat tools", () => {
  it("renders explicit assistant HTML artifacts inline, keeping HTML examples and other roles inert", () => {
    const artifact = '```html-artifact\n<style>h2{color:teal}</style><h2>Retry budget</h2>\n```';
    const html = renderToStaticMarkup(<Messages label="Chat" messages={[
      message("u", "user", artifact), message("t", "tool", artifact),
      message("a", "assistant", `Before\n\n${artifact}\n\nAfter\n\n\`\`\`html\n<b>Ordinary example</b>\n\`\`\``),
    ]} />);
    expect(html.match(/<iframe/g)).toHaveLength(1);
    expect(html).toContain('title="HTML artifact preview" sandbox="" referrerPolicy="no-referrer"');
    expect(html).toContain('aria-pressed="true">Preview');
    expect(html).toContain('aria-pressed="false">Source');
    expect(html).toContain('class="language-html"');
    expect(html).not.toContain("<h2>Retry budget</h2>");
    expect(html.indexOf("Before")).toBeLessThan(html.indexOf("<iframe"));
    expect(html.indexOf("<iframe")).toBeLessThan(html.indexOf("After"));
    expect(html).not.toMatch(/<pre[^>]*><section/);
  });
  it("places restrictive artifact policy before hostile HTML without enabling scripts or same-origin access", () => {
    const html = renderToStaticMarkup(<Messages label="Chat" messages={[
      message("a", "assistant", '```html-artifact\n</iframe><script>parent.pwned=true</script><meta http-equiv="Content-Security-Policy" content="default-src *"><img src="https://example.com/tracker"><iframe src="file:///private/key"></iframe>\n```'),
    ]} />);
    expect(html.match(/<iframe/g)).toHaveLength(1);
    expect(html).not.toContain("<script>");
    expect(html).not.toContain("allow-scripts");
    expect(html).not.toContain("allow-same-origin");
    const srcdoc = html.slice(html.indexOf("srcDoc="));
    expect(srcdoc).toContain("default-src &#x27;none&#x27;");
    expect(srcdoc.indexOf("default-src &#x27;none&#x27;")).toBeLessThan(srcdoc.indexOf("parent.pwned"));
    expect(srcdoc).toContain("base-uri &#x27;none&#x27;; form-action &#x27;none&#x27;");
    expect(srcdoc).toContain("style-src &#x27;unsafe-inline&#x27;");
  });
  it("collapses only consecutive tools and preserves conversation order", () => {
    const html = renderToStaticMarkup(<Messages label="Chat" messages={[
      message("u", "user", "First request"), message("t1", "tool", "pwd"), message("t2", "tool", "git status"),
      message("a", "assistant", "Next change"), message("t3", "tool", "ls"), message("a2", "assistant", "Finished"),
    ]} />);
    expect(html.match(/<details/g)).toHaveLength(2);
    expect(html).toContain("2 tool calls</summary>");
    expect(html).toContain("1 tool call</summary>");
    expect(html).not.toContain("<details open");
    expect(html.indexOf("First request")).toBeLessThan(html.indexOf("2 tool calls"));
    expect(html.indexOf("Next change")).toBeLessThan(html.indexOf("1 tool call"));
    expect(html.indexOf("1 tool call")).toBeLessThan(html.indexOf("Finished"));
  });
  it("highlights commands and fenced code while escaping untrusted source", () => {
    const html = renderToStaticMarkup(<Messages label="Chat" messages={[
      message("t1", "tool", 'printf "%s" "$HOME"; echo "<script>alert(1)</script>"'),
      message("t2", "tool", '```json\n{"ok":true,"html":"<img src=x onerror=alert(1)>"}\n```'),
      message("t3", "tool", '```unknown-language\n<script>bad()</script>\n```'),
    ]} />);
    expect(html).toContain('class="hljs-built_in"');
    expect(html).toContain('class="hljs-string"');
    expect(html).toContain('class="hljs-attr"');
    expect(html).toContain("&lt;script&gt;");
    expect(html).not.toContain("<script>");
    expect(html).not.toContain("<img ");
  });
  it("renders contained Markdown and inline-code file references without enabling unsafe links", () => {
    const html = renderToStaticMarkup(<Messages label="Chat" worktreePath="/work/task" openFile={() => {}} messages={[
      message("a", "assistant", '[`src/read.ts`](file:///work/task/src/read.ts#L4-L8), `src/other.ts:12`, [outside](/private/key.txt), [unsafe](javascript:alert%281%29), [docs](https://example.com).'),
    ]} />);
    expect(html.match(/class="file-reference"/g)).toHaveLength(2);
    expect(html).toContain('title="Open src/read.ts:4"');
    expect(html).toContain('href="https://example.com"');
    expect(html).not.toContain('href="javascript:');
    expect(html).not.toContain('href="file:');
    expect(html).not.toMatch(/<button[^>]*>\s*<button/);
  });
});
