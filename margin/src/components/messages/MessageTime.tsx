/** The time a message was sent, as hours and minutes. */
export function MessageTime({ createdAt }: { createdAt: string }) {
  const options = { hour: "2-digit", minute: "2-digit" } as const;
  return <time dateTime={createdAt}>{new Date(createdAt).toLocaleTimeString([], options)}</time>;
}
