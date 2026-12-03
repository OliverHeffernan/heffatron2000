import { Component, type ErrorInfo, type ReactNode } from "react";
import { CircleAlert } from "lucide-react";

interface State {
  error: Error | null;
}

/** Catches a render error anywhere in the app, so it shows a message instead of a blank
 *  window. Threads keep running in the backend; reloading the window reconnects to them. */
export class ErrorBoundary extends Component<{ children: ReactNode }, State> {
  state: State = { error: null };
  static getDerivedStateFromError(error: Error): State {
    return { error };
  }
  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error(error, info.componentStack);
  }
  render() {
    const { error } = this.state;
    if (!error) return this.props.children;
    return (
      <div className="empty crash" role="alert">
        <CircleAlert size={22} />
        <h2>Something went wrong in the window</h2>
        <p>
          Your threads are still running and nothing was lost. Reload the window to reconnect to
          them.
        </p>
        <pre className="output">{error.stack || error.message}</pre>
        <button className="primary" onClick={() => window.location.reload()}>
          Reload window
        </button>
      </div>
    );
  }
}
