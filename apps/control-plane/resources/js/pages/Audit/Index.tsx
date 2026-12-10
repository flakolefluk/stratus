type Event = {
    id: number;
    action: string;
    actor: string;
    subject_type: string;
    subject_id: string;
    created_at: string;
};

export default function AuditIndex({
    events,
    action,
    actor,
    subject_type,
    subject_id,
    days,
    before_id,
    next_before,
}: {
    events: Event[];
    action: string;
    actor: string;
    subject_type: string;
    subject_id: string;
    days: number;
    before_id: number | null;
    next_before: number | null;
}) {
    return (
        <main className="mx-auto max-w-5xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>

            <h1 className="mt-4 text-3xl font-semibold">Audit log</h1>
            <p className="mt-1 text-sm text-neutral-500">
                {before_id ? 'Older events, newest first.' : 'The 200 most recent events, newest first.'}
            </p>

            <form method="get" action="/audit" className="mt-6 flex items-end gap-3">
                <label className="text-sm">
                    <span className="block text-neutral-500">Action</span>
                    <input
                        type="text"
                        name="action"
                        defaultValue={action}
                        placeholder="deployment.succeeded or deployment.*"
                        className="mt-1 rounded border px-3 py-2"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Actor</span>
                    <input
                        type="text"
                        name="actor"
                        defaultValue={actor}
                        placeholder="system:*"
                        className="mt-1 rounded border px-3 py-2"
                    />
                </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Client IP</span>
                        <input
                            name="ip"
                            placeholder="203.0.113.7"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">User agent</span>
                        <input
                            name="user_agent"
                            placeholder="curl/8"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Subject type</span>
                    <input
                        type="text"
                        name="subject_type"
                        defaultValue={subject_type}
                        placeholder="environment or domain*"
                        className="mt-1 rounded border px-3 py-2"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Subject id</span>
                    <input
                        type="text"
                        name="subject_id"
                        defaultValue={subject_id}
                        placeholder="staging or siren*"
                        className="mt-1 rounded border px-3 py-2"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Days</span>
                    <input
                        type="number"
                        name="days"
                        min={1}
                        max={3650}
                        defaultValue={days || ''}
                        className="mt-1 w-24 rounded border px-3 py-2"
                    />
                </label>
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Filter
                </button>
                <a
                    className="rounded-lg border px-3 py-2 text-sm font-medium"
                    href={`/api/audit-logs/export?limit=5000${action ? `&action=${encodeURIComponent(action)}` : ''}${actor ? `&actor=${encodeURIComponent(actor)}` : ''}${subject_type ? `&subject_type=${encodeURIComponent(subject_type)}` : ''}${subject_id ? `&subject_id=${encodeURIComponent(subject_id)}` : ''}${days ? `&days=${days}` : ''}`}
                >
                    Download CSV
                </a>
            </form>

            {events.length === 0 ? (
                <p className="mt-6 rounded-lg border border-dashed p-8 text-neutral-500">
                    No events match.
                </p>
            ) : (
                <>
                <div className="mt-4 flex items-center gap-4 text-sm">
                {before_id ? (
                    <a
                        className="underline"
                        href={`/audit?action=${encodeURIComponent(action)}&actor=${encodeURIComponent(actor)}&subject_type=${encodeURIComponent(subject_type)}&subject_id=${encodeURIComponent(subject_id)}${days ? `&days=${days}` : ''}`}
                    >
                        Back to newest
                    </a>
                ) : null}
                {next_before ? (
                    <a
                        className="underline"
                        href={`/audit?action=${encodeURIComponent(action)}&actor=${encodeURIComponent(actor)}&subject_type=${encodeURIComponent(subject_type)}&subject_id=${encodeURIComponent(subject_id)}${days ? `&days=${days}` : ''}&before_id=${next_before}`}
                    >
                        Older events
                    </a>
                ) : null}
            </div>

            <table className="mt-6 w-full text-left text-sm">
                    <thead>
                        <tr>
                            <th className="border-b py-2">When</th>
                            <th className="border-b py-2">Action</th>
                            <th className="border-b py-2">Actor</th>
                            <th className="border-b py-2">Subject</th>
                        </tr>
                    </thead>
                    <tbody>
                        {events.map((event) => (
                            <tr key={event.id}>
                                <td className="border-b py-2 text-xs text-neutral-500">
                                    {event.created_at}
                                </td>
                                <td className="border-b py-2 font-mono text-xs">{event.action}</td>
                                <td className="border-b py-2">{event.actor}</td>
                                <td className="border-b py-2 text-xs">
                                    {event.subject_type}/{event.subject_id}
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
                </>
            )}
        </main>
    );
}
