type Delivery = {
    id: number;
    event: string;
    status: string;
    url: string;
    attempts: number;
    response_code?: number | null;
    error?: string | null;
    created_at: string;
    payload?: string | null;
};

type Application = { name: string; slug: string };

export default function ApplicationNotifications({
    application,
    deliveries,
    total,
    limit,
    offset,
    status,
    event,
    days,
    csrf_token,
}: {
    application: Application;
    deliveries: Delivery[];
    total: number;
    limit: number;
    offset: number;
    status?: string | null;
    event?: string | null;
    days?: number | null;
    csrf_token: string;
}) {
    const pageUrl = (nextOffset: number) => {
        const params = new URLSearchParams();
        params.set('limit', String(limit));
        params.set('offset', String(Math.max(0, nextOffset)));
        if (status) params.set('status', status);
        if (event) params.set('event', event);
        if (days) params.set('days', String(days));
        return `/applications/${application.slug}/notifications?${params.toString()}`;
    };
    const end = Math.min(offset + deliveries.length, total);

    return (
        <main className="mx-auto max-w-5xl p-8">
            <a className="text-sm underline" href={`/applications/${application.slug}`}>
                {application.name}
            </a>
            <h1 className="mt-4 text-3xl font-semibold">Notification deliveries</h1>
            <p className="mt-1 text-sm text-neutral-500">
                {total} deliveries · showing {total === 0 ? 0 : offset + 1}–{end}
            </p>

            <form method="get" action={`/applications/${application.slug}/notifications`} className="mt-4 flex items-end gap-3">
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
                        placeholder="deployment.succeeded"
                        className="mt-1 rounded border px-3 py-2 font-mono"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Last N days</span>
                    <input
                        type="number"
                        name="days"
                        min={1}
                        max={3650}
                        defaultValue={days ?? ''}
                        className="mt-1 w-28 rounded border px-3 py-2"
                    />
                </label>
                <input type="hidden" name="limit" value={limit} />
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Filter
                </button>
                <a className="text-sm underline" href={`/applications/${application.slug}/notifications`}>
                    Clear
                </a>
                <a
                    className="text-sm underline"
                    href={`/applications/${application.slug}/notifications/export?${new URLSearchParams(
                        Object.entries({
                            status: status ?? '',
                            event: event ?? '',
                            days: days ? String(days) : '',
                        }).filter(([, value]) => value !== ''),
                    ).toString()}`}
                >
                    Export CSV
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
                            <th className="py-2">Event</th>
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
                                <td className="py-2 font-mono text-xs">
                                    {delivery.event}
                                    {delivery.error ? (
                                        <span className="mt-1 block font-sans text-xs text-red-700">
                                            {delivery.error}
                                        </span>
                                    ) : null}
                                </td>
                                <td>{delivery.status}</td>
                                <td>{delivery.response_code ?? '-'}</td>
                                <td>{delivery.attempts}</td>
                                <td className="font-mono text-xs">{delivery.created_at}</td>
                                <td className="text-right">
                                    <form
                                        method="post"
                                        action={`/notification-deliveries/${delivery.id}/retry`}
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
