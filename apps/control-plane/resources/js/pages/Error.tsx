import { Link } from '@inertiajs/react';

import { Icon } from '../components/icons';
import { Page } from '../components/ui';

const MESSAGES: Record<number, { title: string; detail: string }> = {
    403: {
        title: 'Access denied',
        detail: 'Your account is signed in, but it lacks permission for this resource.',
    },
    404: {
        title: 'Page not found',
        detail: 'The resource or page you requested does not exist on this control plane.',
    },
    419: {
        title: 'Session expired',
        detail: 'Refresh the page and sign in again to continue.',
    },
    429: {
        title: 'Too many requests',
        detail: 'Slow down for a moment, then try this request again.',
    },
    500: {
        title: 'Something went wrong',
        detail: 'The control plane could not complete this request. Check the service log for details.',
    },
};

export default function ErrorPage({
    error,
}: {
    error?: { status?: number; message?: string };
}) {
    const status = error?.status ?? 500;
    const fallback = MESSAGES[status] ?? {
        title: 'Request failed',
        detail: 'The control plane could not complete this request.',
    };
    const title = fallback.title;
    const detail =
        error?.message && error.message !== title && status >= 500 ? error.message : fallback.detail;

    return (
        <Page narrow>
            <div className="ui-panel p-8">
                <p className="ui-eyebrow">Error {status}</p>
                <h1 className="ui-title mt-2">{title}</h1>
                <p className="ui-subtitle mt-3">{detail}</p>
                <div className="ui-actions mt-6">
                    <Link href="/" className="ui-btn ui-btn-primary">
                        <Icon name="arrow-right" />
                        Back to applications
                    </Link>
                    <a href="/docs" className="ui-btn ui-btn-secondary">
                        API docs
                    </a>
                </div>
            </div>
        </Page>
    );
}
