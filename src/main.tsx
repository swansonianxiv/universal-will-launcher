import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import "./index.css";

interface ErrorBoundaryState {
  error: Error | null;
}

class ErrorBoundary extends React.Component<
  { children: React.ReactNode },
  ErrorBoundaryState
> {
  state: ErrorBoundaryState = { error: null };

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { error };
  }

  render() {
    if (this.state.error) {
      return (
        <div className="h-screen w-screen bg-[#111214] text-[#f3f4f6] flex items-center justify-center p-6">
          <div className="max-w-md w-full rounded-xl bg-[#18191c] border border-[#2a2d33] p-6 space-y-4">
            <h1 className="text-base font-medium">Universal Will Launcher encountered a UI error</h1>
            <p className="text-xs text-[#9ca3af] font-mono break-words">
              {this.state.error.message || String(this.state.error)}
            </p>
            <button
              onClick={() => window.location.reload()}
              className="h-9 px-4 rounded-lg bg-[#2563eb] hover:bg-[#1d4ed8] text-xs font-medium text-white cursor-pointer"
            >
              Reload interface
            </button>
          </div>
        </div>
      );
    }
    return this.props.children;
  }
}

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <ErrorBoundary>
      <App />
    </ErrorBoundary>
  </React.StrictMode>,
);
