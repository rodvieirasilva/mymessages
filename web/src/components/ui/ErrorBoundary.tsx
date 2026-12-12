import { Component, type ErrorInfo, type ReactNode } from 'react';
import { translate } from '../../i18n';

interface ErrorBoundaryProps {
  children: ReactNode;
}

interface ErrorBoundaryState {
  error: Error | null;
}

/**
 * Keeps a failing view from white-screening the whole app: shows a recoverable
 * fallback and lets the user retry the render.
 */
export class ErrorBoundary extends Component<ErrorBoundaryProps, ErrorBoundaryState> {
  state: ErrorBoundaryState = { error: null };

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { error };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    // Keep the browser console clean in production; the boundary renders the error.
    if (import.meta.env.DEV) {
      // eslint-disable-next-line no-console
      console.debug('ErrorBoundary caught', error.message, info.componentStack);
    }
  }

  render() {
    if (this.state.error) {
      return (
        <div
          role="alert"
          data-testid="error-boundary-fallback"
          className="m-4 rounded-xl border border-red-300 bg-red-50 p-4 text-sm text-red-800 dark:border-red-900 dark:bg-red-950/60 dark:text-red-200"
        >
          <h2 className="mb-1 font-semibold">{translate('errors.title')}</h2>
          <p className="mb-3 break-words">{this.state.error.message}</p>
          <button
            type="button"
            data-testid="error-boundary-retry"
            onClick={() => this.setState({ error: null })}
            className="ui-btn-primary"
          >
            {translate('errors.retry')}
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}
