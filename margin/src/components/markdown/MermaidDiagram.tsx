import { useEffect, useId, useState, type ReactNode } from "react";
import { CircleAlert } from "lucide-react";
import type { Theme } from "../../lib/themes";
import { useConfig } from "../ConfigProvider";
import { useStreamingReply } from "../messages/SentMessageCard";
import "./MermaidDiagram.css";

type Mermaid = typeof import("mermaid").default;
// Loaded with the first diagram, so chats without one never download Mermaid.
let mermaid: Promise<Mermaid> | undefined;
const loadMermaid = () => (mermaid ??= import("mermaid").then((module) => module.default));

/** The diagram as SVG in the theme's colours. Rejects with Mermaid's error for bad syntax. */
async function draw(id: string, code: string, theme: Theme) {
  const { colors } = theme;
  const { svg } = await (await loadMermaid()).render(id, code, {
    config: {
      theme: "base",
      // Diagram text and labels come from the agent: no links that run code, no external images.
      securityLevel: "stricter",
      // The interface font, with heffatron.fonts.ui in front once ConfigProvider applies it.
      fontFamily: getComputedStyle(document.documentElement).getPropertyValue("--sans").trim() || "sans-serif",
      themeVariables: {
        darkMode: theme.scheme === "dark",
        background: colors.bg,
        primaryColor: colors.panel,
        primaryTextColor: colors.fg,
        primaryBorderColor: colors.accent,
        secondaryColor: colors.hover,
        tertiaryColor: colors.code,
        lineColor: colors.muted,
        textColor: colors.fg,
      },
      // Literal colours, so the SVG does not depend on newer CSS colour functions.
      output: { cssVariables: false },
    },
  });
  return svg;
}

/** A mermaid block drawn as a diagram. Bad syntax shows the code with Mermaid's first error
 *  line; while the reply streams the code is unfinished, so errors are not shown then. */
export function MermaidDiagram({ code, fallback }: { code: string; fallback: ReactNode }) {
  const { theme, config } = useConfig();
  const uiFont = config?.fonts?.ui;
  const streaming = useStreamingReply();
  const id = `mermaid-${useId().replace(/[^\w-]/g, "")}`;
  const [result, setResult] = useState<{ svg?: string; error?: string }>({});
  useEffect(() => {
    let current = true;
    // While streaming, draw after a pause in the text instead of on every token.
    const timer = setTimeout(
      () =>
        draw(id, code, theme).then(
          (svg) => current && setResult({ svg }),
          (error: unknown) => {
            // Mid-stream, keep the last diagram that drew until the code is complete.
            if (current && !streaming)
              setResult({ error: String(error instanceof Error ? error.message : error).split("\n")[0] });
          },
        ),
      streaming ? 300 : 0,
    );
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [id, code, theme, uiFont, streaming]);
  if (result.svg)
    // Mermaid builds the SVG itself and escapes the diagram's text.
    return <div className="mermaid-diagram" role="figure" dangerouslySetInnerHTML={{ __html: result.svg }} />;
  if (!result.error) return <>{fallback}</>;
  return (
    <div className="mermaid-failed">
      <p className="mermaid-error">
        <CircleAlert size={13} aria-hidden="true" />
        <span>Diagram not drawn: {result.error}</span>
      </p>
      {fallback}
    </div>
  );
}
