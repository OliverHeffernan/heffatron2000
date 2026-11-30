import { Menu } from "@tauri-apps/api/menu";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";

/** Like "Mon, 30 Nov at 9:54 PM", in the user's locale. */
export function sentAt(createdAt: string) {
  const date = new Date(createdAt);
  const day = date.toLocaleDateString([], { weekday: "short", day: "numeric", month: "short" });
  const time = date.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });
  return `${day} at ${time}`;
}

/** Shows a chat message's menu as a native system menu at the pointer: when it was sent,
 *  then Copy Message. The clipboard plugin copies, since a menu click is not a user gesture
 *  the webview's clipboard accepts. */
export async function showNativeMessageMenu(createdAt: string, text: string) {
  const menu = await Menu.new({
    items: [
      { id: "sent", text: `Sent ${sentAt(createdAt)}`, enabled: false },
      { item: "Separator" },
      {
        id: "copy-message",
        text: "Copy Message",
        accelerator: "CmdOrCtrl+C",
        action: () => void writeText(text),
      },
    ],
  });
  await menu.popup();
}
