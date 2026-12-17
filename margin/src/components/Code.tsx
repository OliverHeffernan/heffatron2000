import { memo, useMemo } from "react";
import hljs from "highlight.js/lib/core";
import bash from "highlight.js/lib/languages/bash";
import c from "highlight.js/lib/languages/c";
import cpp from "highlight.js/lib/languages/cpp";
import csharp from "highlight.js/lib/languages/csharp";
import css from "highlight.js/lib/languages/css";
import diff from "highlight.js/lib/languages/diff";
import dockerfile from "highlight.js/lib/languages/dockerfile";
import go from "highlight.js/lib/languages/go";
import ini from "highlight.js/lib/languages/ini";
import java from "highlight.js/lib/languages/java";
import json from "highlight.js/lib/languages/json";
import kotlin from "highlight.js/lib/languages/kotlin";
import lua from "highlight.js/lib/languages/lua";
import makefile from "highlight.js/lib/languages/makefile";
import markdown from "highlight.js/lib/languages/markdown";
import php from "highlight.js/lib/languages/php";
import powershell from "highlight.js/lib/languages/powershell";
import python from "highlight.js/lib/languages/python";
import ruby from "highlight.js/lib/languages/ruby";
import rust from "highlight.js/lib/languages/rust";
import scss from "highlight.js/lib/languages/scss";
import sql from "highlight.js/lib/languages/sql";
import swift from "highlight.js/lib/languages/swift";
import typescript from "highlight.js/lib/languages/typescript";
import xml from "highlight.js/lib/languages/xml";
import yaml from "highlight.js/lib/languages/yaml";
import "./Code.css";

// Each language also brings its own aliases, such as yml, toml, rb, cs, kt and md, which
// are file extensions too, so diffs highlight by extension (see diffLanguage).
const languages = {
  bash, c, cpp, csharp, css, diff, dockerfile, go, ini, java, json, kotlin, lua, makefile, markdown,
  php, powershell, python, ruby, rust, scss, sql, swift, typescript, xml, yaml,
};
for (const [name, language] of Object.entries(languages)) hljs.registerLanguage(name, language);
hljs.registerAliases(["js", "javascript", "jsx", "mjs", "cjs"], { languageName: "typescript" });
hljs.registerAliases(["shell"], { languageName: "bash" });
hljs.registerAliases(["vue"], { languageName: "xml" });
hljs.registerAliases(["ps1"], { languageName: "powershell" });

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
