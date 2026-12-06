const key = "ht2.shell";

/** The name a new terminal tab shows until its program is known: the shell the last new
 *  terminal on this device started, such as zsh, so the name does not flick over to it. */
export function shellName() {
  try {
    return localStorage.getItem(key) || "Terminal";
  } catch {
    return "Terminal";
  }
}

const shells = new Set([
  ...["zsh", "bash", "fish", "sh", "dash", "ksh", "tcsh", "csh"],
  ...["nu", "pwsh", "xonsh", "elvish"],
]);

/** Remembers the program a terminal started with, if it is a shell. */
export function rememberShell(program: string) {
  if (!shells.has(program)) return;
  try {
    if (localStorage.getItem(key) !== program) localStorage.setItem(key, program);
  } catch {
    // Without storage, new tabs keep the generic name.
  }
}
