type Route = {
    host: string;
    application: string;
    environment: string;
    paused: boolean;
    scale_to_zero: boolean;
    ready_replicas: number;
    tls: { state: string; issuer?: string | null; days_remaining?: number | null };
    domain_status?: string | null;
    requests: number;
    last_request_at?: string | null;
    wake_ms?: number | null;
    errors_5xx: number;
};

function TrafficSparkline({ samples }: { samples: { requests: number }[] }) {
    if (samples.length < 2) return null;

    const values = samples.map((sample) => sample.requests);
    const max = Math.max(...values);
    const min = Math.min(...values);
    const span = Math.max(max - min, 1);
    const points = values
        .map(
            (value, index) =>
                `${(index / (values.length - 1)) * 100},${24 - ((value - min) / span) * 20 - 2}`,
        )
        .join(' ');

    return (
        <svg viewBox="0 0 100 24" preserveAspectRatio="none" className="mt-1 h-5 w-24 text-neutral-400">
            <polyline fill="none" stroke="currentColor" strokeWidth="1.5" points={points} />
        </svg>
    );
}

function ago(timestamp?: string | null) {
    if (!timestamp) return 'never';
    const seconds = Math.max(0, (Date.now() - new Date(timestamp).getTime()) / 1000);
    if (seconds < 60) return `${Math.floor(seconds)}s ago`;
    if (seconds < 3600) return `${Math.floor(seconds / 60)}m ago`;
    if (seconds < 86400) return `${Math.floor(seconds / 3600)}h ago`;
    return `${Math.floor(seconds / 86400)}d ago`;
}

import AuditTimeline, { type AuditEntry } from '../../components/AuditTimeline';

export default function RoutesIndex({
    routes,
    total,
    page,
    per_page,
    pages,
    application,
    state,
    tls,
    traffic_history,
    wakes,
    alerts,
    alert_states,
    can_clear_alerts,
    selected_host,
    host_activity,
    csrf_token,
}: {
    routes: Route[];
    total: number;
    page: number;
    per_page: number;
    pages: number;
    application?: string | null;
    state?: string | null;
    tls?: string | null;
    traffic_history: Record<string, { requests: number; sampled_at: string }[]>;
    wakes: { host: string; wake_ms: number | null; sampled_at: string }[];
    alerts: {
        action: string;
        subject_id: string;
        actor: string;
        metadata: {
            kind?: string;
            value?: number;
            threshold?: number;
            status?: number;
            error?: string;
            channel?: string;
            deleted?: number;
        } | null;
        created_at: string;
    }[];
    alert_states: {
        host: string;
        kind: string;
        last_value: number;
        alerted_at?: string | null;
    }[];
    can_clear_alerts: boolean;
    selected_host: string | null;
    host_activity: AuditEntry[];
    csrf_token: string;
}) {
    const pageLink = (target: number) => {
        const params = new URLSearchParams();
        if (application) params.set('application', application);
        if (state) params.set('state', state);
        if (tls) params.set('tls', tls);
        params.set('per_page', String(per_page));
        params.set('page', String(target));
        return `/routes?${params.toString()}`;
    };

    return (
        <main className="mx-auto max-w-5xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>
            <h1 className="mt-4 text-3xl font-semibold">Gateway routes</h1>
            <p className="mt-1 text-sm text-neutral-500">
                Every host the gateway routes from Environment CRs across your organizations.
            </p>

            <form method="get" action="/routes" className="mt-4 flex items-end gap-3">
                <label className="text-sm">
                    <span className="block text-neutral-500">Application</span>
                    <input
                        type="text"
                        name="application"
                        defaultValue={application ?? ''}
                        className="mt-1 rounded border px-3 py-2 font-mono"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">State</span>
                    <select name="state" defaultValue={state ?? ''} className="mt-1 rounded border px-3 py-2">
                        <option value="">Any</option>
                        <option value="active">Active</option>
                        <option value="paused">Paused</option>
                        <option value="scale_to_zero">Scale to zero</option>
                    </select>
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">TLS</span>
                    <select name="tls" defaultValue={tls ?? ''} className="mt-1 rounded border px-3 py-2">
                        <option value="">Any</option>
                        <option value="ok">OK</option>
                        <option value="due">Due</option>
                        <option value="expired">Expired</option>
                        <option value="missing">Missing</option>
                    </select>
                </label>
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Filter
                </button>
                <a className="text-sm underline" href="/routes">
                    Clear
                </a>
                <a className="text-sm underline" href="/routes/traffic/export?hours=24">
                    Export traffic CSV
                </a>
            </form>

            {routes.length === 0 ? (
                <p className="mt-6 rounded-lg border border-dashed p-8 text-neutral-500">
                    No routes yet.
                </p>
            ) : (
                <table className="mt-6 w-full text-left text-sm">
                    <thead className="text-neutral-500">
                        <tr>
                            <th className="border-b py-2">Host</th>
                            <th className="border-b py-2">Application</th>
                            <th className="border-b py-2">Environment</th>
                            <th className="border-b py-2">Ready</th>
                            <th className="border-b py-2">State</th>
                            <th className="border-b py-2">TLS</th>
                            <th className="border-b py-2">Traffic</th>
                            <th className="border-b py-2">Domain</th>
                            <th className="border-b py-2"></th>
                        </tr>
                    </thead>
                    <tbody>
                        {routes.map((route) => (
                            <tr key={route.host}>
                                <td className="border-b py-2 font-mono text-xs">
                                    {route.host}
                                    <a
                                        className="ml-2 underline"
                                        href={`/routes?host=${encodeURIComponent(route.host)}`}
                                    >
                                        Activity
                                    </a>
                                </td>
                                <td className="border-b py-2">{route.application}</td>
                                <td className="border-b py-2">
                                    <a className="underline" href={`/environments/${route.environment}`}>
                                        {route.environment}
                                    </a>
                                </td>
                                <td className="border-b py-2">{route.ready_replicas}</td>
                                <td className="border-b py-2">
                                    {route.paused
                                        ? 'paused'
                                        : route.scale_to_zero
                                          ? 'scale to zero'
                                          : 'active'}
                                </td>
                                <td className="border-b py-2 text-xs">
                                    {route.tls?.state === 'missing' ? (
                                        <span className="text-neutral-400">none</span>
                                    ) : (
                                        <span
                                            className={
                                                route.tls?.state === 'expired'
                                                    ? 'text-red-700'
                                                    : route.tls?.state === 'due'
                                                      ? 'text-amber-700'
                                                      : 'text-green-700'
                                            }
                                        >
                                            {route.tls?.state} · {route.tls?.days_remaining} days
                                        </span>
                                    )}
                                </td>
                                <td className="border-b py-2 text-xs">
                                    {route.requests} req · {ago(route.last_request_at)}
                                    {route.wake_ms ? (
                                        <span className="block text-neutral-500">
                                            woke in {(route.wake_ms / 1000).toFixed(1)}s
                                        </span>
                                    ) : null}
                                    {route.errors_5xx > 0 ? (
                                        <span className="block text-red-700">{route.errors_5xx} 5xx</span>
                                    ) : null}
                                    <TrafficSparkline samples={traffic_history[route.host] ?? []} />
                                </td>
                                <td className="border-b py-2 text-xs">
                                    {route.domain_status ?? 'built-in'}
                                </td>
                                <td className="border-b py-2 text-right">
                                    <div className="flex items-center justify-end gap-3">
                                        <form method="post" action={`/routes/${encodeURIComponent(route.host)}/issue`}>
                                            <input type="hidden" name="_token" value={csrf_token} />
                                            <button type="submit" className="text-xs underline">
                                                {route.tls?.state === 'missing' ? 'Issue TLS' : 'Renew TLS'}
                                            </button>
                                        </form>
                                        {route.tls?.state !== 'missing' && (
                                            <form
                                                method="post"
                                                action={`/routes/${encodeURIComponent(route.host)}/certificate/remove`}
                                            >
                                                <input type="hidden" name="_token" value={csrf_token} />
                                                <button type="submit" className="text-xs text-red-700 underline">
                                                    Remove TLS
                                                </button>
                                            </form>
                                        )}
                                    </div>
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            )}

            {wakes.length > 0 ? (
                <section className="mt-8">
                    <h2 className="text-xl font-semibold">Recent wakes</h2>
                    <table className="mt-2 w-full text-left text-sm">
                        <thead className="text-neutral-500">
                            <tr>
                                <th className="border-b py-2">Host</th>
                                <th className="border-b py-2">Wake</th>
                                <th className="border-b py-2">When</th>
                            </tr>
                        </thead>
                        <tbody>
                            {wakes.map((wake, index) => (
                                <tr key={`${wake.host}-${index}`}>
                                    <td className="border-b py-2 font-mono text-xs">{wake.host}</td>
                                    <td className="border-b py-2 text-xs">
                                        {wake.wake_ms != null ? `${(wake.wake_ms / 1000).toFixed(1)}s` : '-'}
                                    </td>
                                    <td className="border-b py-2 text-xs">{ago(wake.sampled_at)}</td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </section>
            ) : null}

            {alerts.length > 0 ? (
                <section className="mt-8">
                    <h2 className="text-xl font-semibold">Recent route alerts &amp; clears</h2>
                    <table className="mt-2 w-full text-left text-sm">
                        <thead className="text-neutral-500">
                            <tr>
                                <th className="border-b py-2">When</th>
                                <th className="border-b py-2">Host</th>
                                <th className="border-b py-2">Event</th>
                                <th className="border-b py-2">Detail</th>
                            </tr>
                        </thead>
                        <tbody>
                            {alerts.map((alert, index) => (
                                <tr key={index}>
                                    <td className="border-b py-2 text-xs">{alert.created_at}</td>
                                    <td className="border-b py-2 font-mono text-xs">{alert.subject_id}</td>
                                    <td className="border-b py-2 text-xs">
                                        {alert.action === 'route.alert_sent'
                                            ? 'sent'
                                            : alert.action === 'route.alert_failed'
                                              ? 'failed'
                                              : alert.action === 'route.alert_state_cleared'
                                                ? 'cleared'
                                                : 'cleared all'}
                                    </td>
                                    <td className="border-b py-2 text-xs">
                                        {alert.action === 'route.alert_sent' ? (
                                            `${alert.metadata?.kind ?? '-'} ${alert.metadata?.value ?? '-'} / ${alert.metadata?.threshold ?? '-'}`
                                        ) : alert.action === 'route.alert_failed' ? (
                                            `${alert.metadata?.channel ?? '-'}${
                                                alert.metadata?.status ? ` ${alert.metadata.status}` : ''
                                            }${alert.metadata?.error ? ` ${alert.metadata.error}` : ''}`
                                        ) : (
                                            <>
                                                {alert.metadata?.deleted ?? '-'} window
                                                {alert.metadata?.deleted === 1 ? '' : 's'}
                                                {alert.metadata?.kind ? ` · ${alert.metadata.kind}` : ''}
                                            </>
                                        )}
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </section>
            ) : null}

            {alert_states.length > 0 ? (
                <section className="mt-8">
                    <div className="flex items-center justify-between">
                        <h2 className="text-xl font-semibold">Alert dedupe windows</h2>
                        {can_clear_alerts ? (
                            <form method="post" action="/routes/alerts/states/clear-all">
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="text-xs text-red-700 underline">
                                    Clear all
                                </button>
                            </form>
                        ) : null}
                    </div>
                    <table className="mt-2 w-full text-left text-sm">
                        <thead className="text-neutral-500">
                            <tr>
                                <th className="border-b py-2">Host</th>
                                <th className="border-b py-2">Signal</th>
                                <th className="border-b py-2">Last value</th>
                                <th className="border-b py-2">Alerted</th>
                                {can_clear_alerts ? <th className="border-b py-2"></th> : null}
                            </tr>
                        </thead>
                        <tbody>
                            {alert_states.map((state, index) => (
                                <tr key={`${state.host}-${state.kind}-${index}`}>
                                    <td className="border-b py-2 font-mono text-xs">{state.host}</td>
                                    <td className="border-b py-2 text-xs">{state.kind}</td>
                                    <td className="border-b py-2 text-xs">{state.last_value}</td>
                                    <td className="border-b py-2 text-xs">{ago(state.alerted_at)}</td>
                                    {can_clear_alerts ? (
                                        <td className="border-b py-2 text-right">
                                            <form
                                                method="post"
                                                action={`/routes/alerts/states/${encodeURIComponent(state.host)}/clear`}
                                            >
                                                <input type="hidden" name="_token" value={csrf_token} />
                                                <input type="hidden" name="kind" value={state.kind} />
                                                <button type="submit" className="text-xs underline">
                                                    Clear
                                                </button>
                                            </form>
                                        </td>
                                    ) : null}
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </section>
            ) : null}

            <div className="mt-4 flex items-center justify-between text-sm text-neutral-500">
                <span>
                    {total} host{total === 1 ? '' : 's'} · page {page} of {Math.max(pages, 1)}
                </span>
                <div className="flex gap-3">
                    {page > 1 && (
                        <a className="underline" href={pageLink(page - 1)}>
                            Previous
                        </a>
                    )}
                    {page < pages && (
                        <a className="underline" href={pageLink(page + 1)}>
                            Next
                        </a>
                    )}
                </div>
            </div>
            {selected_host ? (
                <AuditTimeline
                    entries={host_activity}
                    csvHref={`/routes/${encodeURIComponent(selected_host)}/activity.csv`}
                    auditHref={`/audit?subject_id=${encodeURIComponent(selected_host)}`}
                />
            ) : null}
        </main>
    );
}
