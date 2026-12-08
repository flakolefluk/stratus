type Environment = { name: string; slug: string };
type Event = {
    name: string | null;
    type: string | null;
    reason: string | null;
    message: string | null;
    count: number | null;
    involved_kind: string | null;
    involved_name: string | null;
    first_seen: string | null;
    last_seen: string | null;
};

export default function EnvironmentEvents({
    environment,
    events,
    limit,
}: {
    environment: Environment;
    events: Event[];
    limit: number;
}) {
    return (
        <main className="mx-auto max-w-5xl p-8">
            <a className="text-sm underline" href={`/environments/${environment.slug}`}>
                {environment.name}
            </a>
            <h1 className="mt-4 text-3xl font-semibold">{environment.name} events</h1>
            <p className="mt-1 text-sm text-neutral-500">
                Kubernetes events involving the environment, its Deployments, and pods.
            </p>
            <a
                className="mt-2 inline-block text-sm underline"
                href={`/environments/${environment.slug}/events/export?limit=${limit}`}
            >
                Download events CSV
            </a>
            <table className="mt-6 w-full text-left text-sm">
                <thead className="text-neutral-500">
                    <tr>
                        <th className="border-b py-2">Last seen</th>
                        <th className="border-b py-2">Type</th>
                        <th className="border-b py-2">Reason</th>
                        <th className="border-b py-2">Object</th>
                        <th className="border-b py-2">Message</th>
                    </tr>
                </thead>
                <tbody className="divide-y align-top">
                    {events.map((event) => (
                        <tr key={event.name ?? `${event.reason}-${event.last_seen}`}>
                            <td className="py-2 text-xs text-neutral-500">{event.last_seen ?? '—'}</td>
                            <td className="py-2">{event.type ?? '—'}</td>
                            <td className="py-2 font-medium">{event.reason ?? '—'}</td>
                            <td className="py-2 font-mono text-xs">
                                {event.involved_kind}/{event.involved_name}
                            </td>
                            <td className="py-2 text-xs">{event.message ?? ''}{event.count && event.count > 1 ? ` ×${event.count}` : ''}</td>
                        </tr>
                    ))}
                </tbody>
            </table>
            {events.length === 0 && (
                <p className="mt-4 rounded border border-dashed p-6 text-sm text-neutral-500">
                    No events in the last {limit} (they expire after about an hour).
                </p>
            )}
        </main>
    );
}
