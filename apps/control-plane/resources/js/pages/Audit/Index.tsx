type Checkpoint = {
    id: number;
    up_to_id: number;
    row_count: number;
    digest: string;
    created_at: string;
    age_seconds: number;
};

type Verify = {
    ok: boolean;
    reason?: string | null;
    expected_rows?: number | null;
    actual_rows?: number | null;
    uncheckpointed: number;
    expected_digest?: string | null;
    actual_digest?: string | null;
};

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
    checkpoint,
    verify,
    csrf_token,
}: {
    events: Event[];
    action: string;
    actor: string;
    subject_type: string;
    subject_id: string;
    days: number;
    before_id: number | null;
    next_before: number | null;
    checkpoint: Checkpoint | null;
    verify: Verify | null;
    csrf_token: string;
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

            <section className="mt-6 rounded-lg border p-4 text-sm">
                <div className="flex flex-wrap items-center justify-between gap-3">
                    <div>
                        <h2 className="font-medium">Integrity checkpoint</h2>
                        {checkpoint ? (
                            <p className="mt-1 text-neutral-500">
                                #{checkpoint.id} covers rows up to {checkpoint.up_to_id} ({checkpoint.row_count} rows), created{' '}
                                {checkpoint.created_at} ({checkpoint.age_seconds}s ago).
                            </p>
                        ) : (
                            <p className="mt-1 text-neutral-500">No checkpoint has been created yet.</p>
                        )}
                    </div>
                    <div className="flex items-center gap-2">
                        <form method="post" action="/audit/checkpoint">
                            <input type="hidden" name="_token" value={csrf_token} />
                            <button type="submit" className="rounded-lg border px-3 py-2 font-medium">
                                Create checkpoint
                            </button>
                        </form>
                        <a className="rounded-lg border px-3 py-2 font-medium" href="/audit?verify=1">
                            Verify newest
                        </a>
                    </div>
                </div>
                {verify ? (
                    <p
                        className={
                            verify.ok
                                ? 'mt-3 rounded border border-green-300 bg-green-50 p-3'
                                : 'mt-3 rounded border border-amber-300 bg-amber-50 p-3'
                        }
                    >
                        {verify.ok
                            ? `Verified ${verify.actual_rows ?? 0} rows; ${verify.uncheckpointed} uncheckpointed.`
                            : `Verification failed: ${verify.reason ?? 'digest or row count mismatch'} (expected ${verify.expected_rows ?? '?'} rows, found ${verify.actual_rows ?? '?'}).`}
                    </p>
                ) : null}
            </section>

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
                        <span className="block text-neutral-500">Client</span>
                        <input
                            name="client"
                            placeholder="stratus-mcp/*"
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
