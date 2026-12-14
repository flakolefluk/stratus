type Delivery = {
    id: number;
    application: string;
    event: string;
    status: string;
    url: string;
    attempts: number;
    response_code?: number | null;
    error?: string | null;
    created_at: string;
    payload?: string | null;
};

export default function NotificationsIndex({
    deliveries,
    total,
    limit,
    offset,
    status,
    application,
    event,
    days,
    applications,
    csrf_token,
}: {
    deliveries: Delivery[];
    total: number;
    limit: number;
    offset: number;
    status?: string | null;
    application?: string | null;
    event?: string | null;
    days?: number | null;
    applications: { slug: string; name: string }[];
    csrf_token: string;
}) {
    const pageUrl = (nextOffset: number) => {
        const params = new URLSearchParams();
        params.set('limit', String(limit));
        params.set('offset', String(Math.max(0, nextOffset)));
        if (status) params.set('status', status);
        if (application) params.set('application', application);
        if (event) params.set('event', event);
        if (days) params.set('days', String(days));
        return `/notifications?${params.toString()}`;
    };
    const end = Math.min(offset + deliveries.length, total);

    return (
        <main className="mx-auto max-w-6xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>
            <h1 className="mt-4 text-3xl font-semibold">Notification deliveries</h1>
            <p className="mt-1 text-sm text-neutral-500">
                Recent webhook deliveries across every application. {total} deliveries · showing{' '}
                {total === 0 ? 0 : offset + 1}–{end}
            </p>

            <form method="get" action="/notifications" className="mt-4 flex flex-wrap items-end gap-3">
                <label className="text-sm">
                    <span className="block text-neutral-500">Application</span>
                    <select
                        name="application"
                        defaultValue={application ?? ''}
                        className="mt-1 rounded border px-3 py-2"
                    >
                        <option value="">All applications</option>
                        {applications.map((entry) => (
                            <option key={entry.slug} value={entry.slug}>
                                {entry.name}
                            </option>
                        ))}
                    </select>
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Status</span>
                    <select name="status" defaultValue={status ?? ''} className="mt-1 rounded border px-3 py-2">
                        <option value="">Any</option>
                        <option value="delivered">Delivered</option>
                        <option value="failed">Failed</option>
                    </select>
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Event</span>
                    <input
                        type="text"
                        name="event"
                        defaultValue={event ?? ''}
                        placeholder="approval.*"
                        className="mt-1 rounded border px-3 py-2 font-mono"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Last N days</span>
                    <input
                        type="number"
                        name="days"
                        min={0}
                        max={3650}
                        defaultValue={days ?? ''}
                        className="mt-1 w-28 rounded border px-3 py-2"
                    />
                </label>
                <input type="hidden" name="limit" value={limit} />
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Filter
                </button>
                <a className="text-sm underline" href="/notifications">
                    Clear
                </a>
            </form>

            {deliveries.length === 0 ? (
                <p className="mt-6 rounded-lg border border-dashed p-8 text-neutral-500">
                    No deliveries match these filters.
                </p>
            ) : (
                <table className="mt-6 w-full text-left text-sm">
                    <thead className="text-neutral-500">
                        <tr>
                            <th className="py-2">Application</th>
                            <th>Event</th>
                            <th>Status</th>
                            <th>Code</th>
                            <th>Attempts</th>
                            <th>Created</th>
                            <th />
                        </tr>
                    </thead>
                    <tbody>
                        {deliveries.map((delivery) => (
                            <tr key={delivery.id} className="border-b">
                                <td className="py-2">
                                    <a
                                        className="underline"
                                        href={`/applications/${delivery.application}/notifications`}
                                    >
                                        {delivery.application}
                                    </a>
                                </td>
                                <td className="py-2 font-mono text-xs">
                                    {delivery.event}
                                    {delivery.error ? (
                                        <span className="mt-1 block font-sans text-xs text-red-700">
                                            {delivery.error}
                                        </span>
                                    ) : null}
                                </td>
                                <td className={delivery.status === 'failed' ? 'text-red-700' : ''}>
                                    {delivery.status}
                                </td>
                                <td>{delivery.response_code ?? '-'}</td>
                                <td>{delivery.attempts}</td>
                                <td className="font-mono text-xs">{delivery.created_at}</td>
                                <td className="text-right">
                                    <form
                                        method="post"
                                        action={`/notification-deliveries/${delivery.id}/retry?return_to=notifications`}
                                    >
                                        <input type="hidden" name="_token" value={csrf_token} />
                                        <button
                                            type="submit"
                                            disabled={!delivery.payload}
                                            className="text-xs underline disabled:text-neutral-400"
                                        >
                                            Retry
                                        </button>
                                    </form>
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            )}

            <div className="mt-4 flex items-center gap-4 text-sm">
                {offset > 0 ? (
                    <a className="underline" href={pageUrl(offset - limit)}>
                        Previous
                    </a>
                ) : null}
                {end < total ? (
                    <a className="underline" href={pageUrl(offset + limit)}>
                        Next
                    </a>
                ) : null}
            </div>
        </main>
    );
}
