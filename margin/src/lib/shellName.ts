import { getPreference, preference, setPreference } from "./preferences";

/** The shell the last new terminal started, such as zsh. The daemon runs every terminal,
 *  so every device shares it. */
const shell = preference<string>({
  key: "shell",
  shared: true,
  fallback: "Terminal",
  legacy: { key: "ht2.shell", read: (raw) => raw || undefined },
});

/** The name a new terminal tab shows until its program is known, so the name does not
 *  flick over to the shell. */
export function shellName() {
  return getPreference(shell);
}

const shells = new Set([
  ...["zsh", "bash", "fish", "sh", "dash", "ksh", "tcsh", "csh"],
  ...["nu", "pwsh", "xonsh", "elvish"],
]);

/** Remembers the program a terminal started with, if it is a shell. */
export function rememberShell(program: string) {
  if (shells.has(program)) setPreference(shell, program);
}
