import { memo, useMemo } from "react";
import hljs from "highlight.js/lib/core";
import bash from "highlight.js/lib/languages/bash";
import diff from "highlight.js/lib/languages/diff";
import json from "highlight.js/lib/languages/json";
import powershell from "highlight.js/lib/languages/powershell";
import typescript from "highlight.js/lib/languages/typescript";
import python from "highlight.js/lib/languages/python";
import rust from "highlight.js/lib/languages/rust";
import xml from "highlight.js/lib/languages/xml";

for (const [name, language] of Object.entries({ bash, diff, json, powershell, typescript, python, rust, xml }))
  hljs.registerLanguage(name, language);
hljs.registerAliases(["js", "javascript", "jsx", "tsx"], { languageName: "typescript" });

/** Highlighted source. Memoized, and highlighted only when the text or language changes,
 *  because a streaming reply re-renders the chat many times a second. */
export const Code = memo(function Code({ text, language }: { text: string; language: string }) {
  const supported = hljs.getLanguage(language) ? language : "plaintext";
  const html = useMemo(
    () => (supported === "plaintext" ? null : hljs.highlight(text, { language: supported }).value),
    [text, supported],
  );
  // highlight.js escapes source text before producing its own span-only markup.
  return html === null ? <code>{text}</code> : <code dangerouslySetInnerHTML={{ __html: html }} />;
});
