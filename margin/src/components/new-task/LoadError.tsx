interface LoadErrorProps {
  message: string;
  /** Shown as a retry button when set. */
  retry?: { label: string; run: () => void };
  /** Errors that block starting a task are alerts; the rest are status messages. */
  blocking?: boolean;
}

/** A list the popup could not read, such as branches, agents or models. */
export function LoadError({ message, retry, blocking = false }: LoadErrorProps) {
  return (
    <div className="model-load-error" role={blocking ? "alert" : "status"}>
      <span>{message}</span>
      {retry && (
        <button type="button" className="text-button" onClick={retry.run}>
          {retry.label}
        </button>
      )}
    </div>
  );
}
