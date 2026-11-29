import hljs from "highlight.js/lib/core";
import bash from "highlight.js/lib/languages/bash";
import diff from "highlight.js/lib/languages/diff";
import json from "highlight.js/lib/languages/json";
import typescript from "highlight.js/lib/languages/typescript";
import python from "highlight.js/lib/languages/python";
import rust from "highlight.js/lib/languages/rust";
import xml from "highlight.js/lib/languages/xml";

for (const [name, language] of Object.entries({ bash, diff, json, typescript, python, rust, xml }))
  hljs.registerLanguage(name, language);
hljs.registerAliases(["js", "javascript", "jsx", "tsx"], { languageName: "typescript" });

export function Code({ text, language }: { text: string; language: string }) {
  const supported = hljs.getLanguage(language) ? language : "plaintext";
  // highlight.js escapes source text before producing its own span-only markup.
  return supported === "plaintext" ? (
    <code>{text}</code>
  ) : (
    <code
      dangerouslySetInnerHTML={{ __html: hljs.highlight(text, { language: supported }).value }}
    />
  );
}
