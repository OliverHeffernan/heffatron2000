/** Which tab shows each open terminal session, so `ht2` run in a terminal can turn that
 *  terminal's tab into a chat. Terminal tabs register their session once it opens. */
const owners = new Map<string, string>();
const sessions = new Map<string, string>();
/** The program in front of each terminal tab's shell, for tabs where one runs. */
const programs = new Map<string, string>();

export const terminalTabs = {
  set(session: string, tabId: string) {
    owners.set(session, tabId);
    sessions.set(tabId, session);
  },
  remove(session: string) {
    const tabId = owners.get(session);
    owners.delete(session);
    if (tabId && sessions.get(tabId) === session) sessions.delete(tabId);
  },
  /** The tab showing `session`, if it is still open. */
  tabOf(session: string) {
    return owners.get(session);
  },
  /** The session open in tab `tabId`, if any. */
  sessionOf(tabId: string) {
    return sessions.get(tabId);
  },
  /** Records which program, if any, runs in front of tab `tabId`'s shell. */
  setRunning(tabId: string, program: string | null) {
    if (program) programs.set(tabId, program);
    else programs.delete(tabId);
  },
  /** The program in front of tab `tabId`'s shell, such as vim; none at an idle prompt. */
  running(tabId: string) {
    return programs.get(tabId);
  },
};

/** Tabs opened in the background, by app actions or ht2 without focus: their terminals
 *  start without taking the keyboard from what the user is doing. */
export const backgroundTabs = new Set<string>();
