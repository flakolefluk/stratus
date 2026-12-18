import { Link } from '@inertiajs/react';

import AuditTimeline, { type AuditEntry } from '../../components/AuditTimeline';
import { Icon } from '../../components/icons';
import {
    Badge,
    EmptyState,
    Field,
    Input,
    Page,
    PageHeader,
    Panel,
    Select,
} from '../../components/ui';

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
        <svg viewBox="0 0 100 24" preserveAspectRatio="none" className="mt-1 h-5 w-24 text-[var(--ink-faint)]">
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
        <Page wide>
            <div className="ui-crumbs">
                <Link className="ui-link" href="/">
                    Applications
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Routes</span>
            </div>

            <PageHeader
                eyebrow="Gateway"
                title="Gateway routes"
                subtitle="Every host the gateway routes from Environment CRs across your organizations."
            />

            <Panel className="mb-6">
                <form method="get" action="/routes">
                    <div className="ui-panel-body">
                        <div className="flex flex-wrap items-end gap-3">
                            <Field label="Application" className="w-52">
                                <Input
                                    type="text"
                                    name="application"
                                    defaultValue={application ?? ''}
                                    className="ui-input-mono"
                                />
                            </Field>
                            <Field label="State" className="w-44">
                                <Select name="state" defaultValue={state ?? ''}>
                                    <option value="">Any</option>
                                    <option value="active">Active</option>
                                    <option value="paused">Paused</option>
                                    <option value="scale_to_zero">Scale to zero</option>
                                </Select>
                            </Field>
                            <Field label="TLS" className="w-36">
                                <Select name="tls" defaultValue={tls ?? ''}>
                                    <option value="">Any</option>
                                    <option value="ok">OK</option>
                                    <option value="due">Due</option>
                                    <option value="expired">Expired</option>
                                    <option value="missing">Missing</option>
                                </Select>
                            </Field>
                            <div className="ui-actions">
                                <button type="submit" className="ui-btn ui-btn-primary">
                                    Filter
                                </button>
                                <Link href="/routes" className="ui-btn ui-btn-secondary">
                                    Clear
                                </Link>
                                <a
                                    href="/routes/traffic/export?hours=24"
                                    className="ui-btn ui-btn-secondary"
                                >
                                    <Icon name="download" />
                                    Export traffic CSV
                                </a>
                            </div>
                        </div>
                    </div>
                </form>
            </Panel>

            {routes.length === 0 ? (
                <EmptyState
                    title="No routes yet."
                    description="Gateway routes appear after an environment exposes a host."
                />
            ) : (
                <div className="ui-table-wrap">
                    <table className="ui-table">
                        <thead>
                            <tr>
                                <th>Host</th>
                                <th>Application</th>
                                <th>Environment</th>
                                <th>Ready</th>
                                <th>State</th>
                                <th>TLS</th>
                                <th>Traffic</th>
                                <th>Domain</th>
                                <th />
                            </tr>
                        </thead>
                        <tbody>
                            {routes.map((route) => (
                                <tr key={route.host}>
                                    <td className="ui-mono whitespace-nowrap text-[var(--ink)]">
                                        {route.host}
                                        <Link
                                            className="ui-link ml-2 text-[11px]"
                                            href={`/routes?host=${encodeURIComponent(route.host)}`}
                                        >
                                            Activity
                                        </Link>
                                    </td>
                                    <td>{route.application}</td>
                                    <td>
                                        <Link className="ui-link" href={`/environments/${route.environment}`}>
                                            {route.environment}
                                        </Link>
                                    </td>
                                    <td>{route.ready_replicas}</td>
                                    <td>
                                        {route.paused ? (
                                            <Badge>paused</Badge>
                                        ) : route.scale_to_zero ? (
                                            <Badge tone="accent">scale to zero</Badge>
                                        ) : (
                                            <Badge tone="success" dot>
                                                active
                                            </Badge>
                                        )}
                                    </td>
                                    <td className="text-xs">
                                        {route.tls?.state === 'missing' ? (
                                            <span className="text-[var(--ink-muted)]">none</span>
                                        ) : (
                                            <Badge
                                                tone={
                                                    route.tls?.state === 'expired'
                                                        ? 'danger'
                                                        : route.tls?.state === 'due'
                                                          ? 'warning'
                                                          : 'success'
                                                }
                                                dot
                                            >
                                                {route.tls?.state} · {route.tls?.days_remaining} days
                                            </Badge>
                                        )}
                                    </td>
                                    <td className="text-xs">
                                        {route.requests} req · {ago(route.last_request_at)}
                                        {route.wake_ms ? (
                                            <span className="block text-[var(--ink-muted)]">
                                                woke in {(route.wake_ms / 1000).toFixed(1)}s
                                            </span>
                                        ) : null}
                                        {route.errors_5xx > 0 ? (
                                            <span className="block text-[#ffb1b1]">
                                                {route.errors_5xx} 5xx
                                            </span>
                                        ) : null}
                                        <TrafficSparkline samples={traffic_history[route.host] ?? []} />
                                    </td>
                                    <td className="text-xs">{route.domain_status ?? 'built-in'}</td>
                                    <td className="min-w-[200px] whitespace-nowrap text-right">
                                        <div className="flex items-center justify-end gap-2 whitespace-nowrap">
                                            <form
                                                method="post"
                                                action={`/routes/${encodeURIComponent(route.host)}/issue`}
                                            >
                                                <input type="hidden" name="_token" value={csrf_token} />
                                                <button
                                                    type="submit"
                                                    className="ui-btn ui-btn-secondary ui-btn-sm"
                                                >
                                                    {route.tls?.state === 'missing' ? 'Issue TLS' : 'Renew TLS'}
                                                </button>
                                            </form>
                                            {route.tls?.state !== 'missing' && (
                                                <form
                                                    method="post"
                                                    action={`/routes/${encodeURIComponent(route.host)}/certificate/remove`}
                                                >
                                                    <input type="hidden" name="_token" value={csrf_token} />
                                                    <button
                                                        type="submit"
                                                        className="ui-btn ui-btn-danger ui-btn-sm"
                                                    >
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
                </div>
            )}

            {wakes.length > 0 ? (
                <section className="mt-8">
                    <div className="mb-3">
                        <h2 className="ui-section-title">Recent wakes</h2>
                    </div>
                    <div className="ui-table-wrap">
                        <table className="ui-table">
                            <thead>
                                <tr>
                                    <th>Host</th>
                                    <th>Wake</th>
                                    <th>When</th>
                                </tr>
                            </thead>
                            <tbody>
                                {wakes.map((wake, index) => (
                                    <tr key={`${wake.host}-${index}`}>
                                        <td className="ui-mono text-[var(--ink)]">{wake.host}</td>
                                        <td className="text-xs">
                                            {wake.wake_ms != null ? `${(wake.wake_ms / 1000).toFixed(1)}s` : '-'}
                                        </td>
                                        <td className="text-xs">{ago(wake.sampled_at)}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                </section>
            ) : null}

            {alerts.length > 0 ? (
                <section className="mt-8">
                    <div className="mb-3">
                        <h2 className="ui-section-title">Recent route alerts &amp; clears</h2>
                    </div>
                    <div className="ui-table-wrap">
                        <table className="ui-table">
                            <thead>
                                <tr>
                                    <th>When</th>
                                    <th>Host</th>
                                    <th>Event</th>
                                    <th>Detail</th>
                                </tr>
                            </thead>
                            <tbody>
                                {alerts.map((alert, index) => (
                                    <tr key={index}>
                                        <td className="ui-mono whitespace-nowrap text-[var(--ink-muted)]">
                                            {alert.created_at}
                                        </td>
                                        <td className="ui-mono text-[var(--ink)]">{alert.subject_id}</td>
                                        <td className="text-xs">
                                            {alert.action === 'route.alert_sent'
                                                ? 'sent'
                                                : alert.action === 'route.alert_failed'
                                                  ? 'failed'
                                                  : alert.action === 'route.alert_state_cleared'
                                                    ? 'cleared'
                                                    : 'cleared all'}
                                        </td>
                                        <td className="text-xs">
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
                    </div>
                </section>
            ) : null}

            {alert_states.length > 0 ? (
                <section className="mt-8">
                    <div className="mb-3 flex flex-wrap items-end justify-between gap-3">
                        <h2 className="ui-section-title">Alert dedupe windows</h2>
                        {can_clear_alerts ? (
                            <form method="post" action="/routes/alerts/states/clear-all">
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="ui-btn ui-btn-danger ui-btn-sm">
                                    Clear all
                                </button>
                            </form>
                        ) : null}
                    </div>
                    <div className="ui-table-wrap">
                        <table className="ui-table">
                            <thead>
                                <tr>
                                    <th>Host</th>
                                    <th>Signal</th>
                                    <th>Last value</th>
                                    <th>Alerted</th>
                                    {can_clear_alerts ? <th /> : null}
                                </tr>
                            </thead>
                            <tbody>
                                {alert_states.map((state, index) => (
                                    <tr key={`${state.host}-${state.kind}-${index}`}>
                                        <td className="ui-mono text-[var(--ink)]">{state.host}</td>
                                        <td className="text-xs">{state.kind}</td>
                                        <td className="text-xs">{state.last_value}</td>
                                        <td className="text-xs">{ago(state.alerted_at)}</td>
                                        {can_clear_alerts ? (
                                            <td className="text-right">
                                                <form
                                                    method="post"
                                                    action={`/routes/alerts/states/${encodeURIComponent(state.host)}/clear`}
                                                >
                                                    <input type="hidden" name="_token" value={csrf_token} />
                                                    <input type="hidden" name="kind" value={state.kind} />
                                                    <button
                                                        type="submit"
                                                        className="ui-btn ui-btn-secondary ui-btn-sm"
                                                    >
                                                        Clear
                                                    </button>
                                                </form>
                                            </td>
                                        ) : null}
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                </section>
            ) : null}

            <div className="mt-4 flex flex-wrap items-center justify-between gap-3 text-sm text-[var(--ink-muted)]">
                <span>
                    {total} host{total === 1 ? '' : 's'} · page {page} of {Math.max(pages, 1)}
                </span>
                <div className="ui-actions">
                    {page > 1 && (
                        <Link href={pageLink(page - 1)} className="ui-btn ui-btn-secondary ui-btn-sm">
                            Previous
                        </Link>
                    )}
                    {page < pages && (
                        <Link href={pageLink(page + 1)} className="ui-btn ui-btn-secondary ui-btn-sm">
                            Next
                        </Link>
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
        </Page>
    );
}
