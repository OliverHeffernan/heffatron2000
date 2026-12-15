/** Splits a command line into words. Single quotes are literal, double quotes allow
 *  `\"`, and other backslashes are kept, since Windows paths use them. Null when a quote
 *  is left open. */
function words(text: string): string[] | null {
  const result: string[] = [];
  let word: string | null = null;
  for (let i = 0; i < text.length; i++) {
    const char = text[i];
    if (/\s/.test(char)) {
      if (word !== null) result.push(word);
      word = null;
    } else if (char === "'" || char === '"') {
      const end = char === "'" ? text.indexOf("'", i + 1) : closingDoubleQuote(text, i + 1);
      if (end < 0) return null;
      const inner = text.slice(i + 1, end);
      word = (word ?? "") + (char === '"' ? inner.replace(/\\"/g, '"') : inner);
      i = end;
    } else {
      word = (word ?? "") + char;
    }
  }
  if (word !== null) result.push(word);
  return result;
}

function closingDoubleQuote(text: string, from: number) {
  for (let i = from; i < text.length; i++) {
    if (text[i] === "\\" && text[i + 1] === '"') i++;
    else if (text[i] === '"') return i;
  }
  return -1;
}

/** The command a PowerShell call runs, from a tool call such as
 *  `C:\…\powershell.exe -NoProfile -Command "Get-ChildItem"`, or null when the text is not
 *  one. Agents on Windows run every command this way, so the chat shows only the command. */
export function powershellCommand(text: string): string | null {
  const parts = words(text.trim());
  if (!parts || parts.length < 3) return null;
  const program = parts[0].split(/[\\/]/).pop()!.replace(/\.exe$/i, "").toLowerCase();
  if (program !== "powershell" && program !== "pwsh") return null;
  const flag = parts.findIndex((part, index) => index > 0 && /^-(c|command)$/i.test(part));
  if (flag < 0 || flag === parts.length - 1) return null;
  // PowerShell joins every word after -Command into the command.
  return parts.slice(flag + 1).join(" ");
}
