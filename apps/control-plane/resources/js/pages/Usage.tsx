import { Link } from '@inertiajs/react';

import { Icon } from '../components/icons';
import {
    Badge,
    EmptyState,
    Field,
    Input,
    Page,
    PageHeader,
    Panel,
    Select,
    StatCard,
} from '../components/ui';

type Total = {
    kind: string;
    unit: string;
    quantity: number;
    daily_average: number;
    monthly_forecast: number;
    price_micros: number;
    cost_micros: number;
};
type Pricing = {
    api_micros_per_1k_requests: number;
    compute_micros_per_replica_hour: number;
    scheduler_micros_per_hour: number;
    queue_micros_per_worker_hour: number;
    database_micros_per_gib_hour: number;
    cache_micros_per_mib_hour: number;
};
type ApplicationUsage = {
    application: string;
    organization_id: number;
    totals: Total[];
    cost_micros: number;
};
type Report = {
    days: number;
    records: number;
    totals: Total[];
    cost_micros: number;
    pricing: Pricing;
    applications: ApplicationUsage[];
};
type Current = {
    application: string;
    subject: string;
    kind: string;
    quantity: number;
    unit: string;
};
type ApiClient = { client: string; requests: number; share: number; cost_micros: number };
type ApiToken = {
    token_id: number;
    token_name: string;
    actor: string;
    organization_id: number | null;
    requests: number;
    share: number;
    cost_micros: number;
    clients: ApiClient[];
};
type ApiPoint = { period_start: string; requests: number };
type ApiUsage = {
    days: number;
    requests: number;
    tokens_used: number;
    price_micros_per_1k_requests: number;
    cost_micros: number;
    tokens: ApiToken[];
    clients: ApiClient[];
};
type EnvironmentUsageRow = {
    environment_id: number;
    environment: string;
    application: string;
    organization_id: number;
    compute_replica_seconds: number;
    api_requests: number;
    requests_share: number;
    compute_cost_micros: number;
    api_cost_micros: number;
    cost_micros: number;
};
type EnvironmentUsage = {
    days: number;
    environments: EnvironmentUsageRow[];
    compute_replica_seconds: number;
    api_requests: number;
    unattributed_api_requests: number;
    unattributed_api_cost_micros: number;
    cost_micros: number;
    pricing: Pricing;
    compute_boundary: string;
    api_request_boundary: string;
};

function percent(share: number) {
    return `${(share * 100).toFixed(1)}%`;
}

function money(micros: number) {
    return `$${(micros / 1_000_000).toFixed(2)}`;
}

function format(quantity: number) {
    return quantity >= 1000 ? quantity.toLocaleString() : quantity.toFixed(2);
}

export default function Usage({
    report,
    current,
    api,
    environment_usage,
    series,
    organizations,
    organization,
    applications,
    application,
    environments,
    environment,
    actor,
    days,
}: {
    report: Report;
    current: Current[];
    api: ApiUsage;
    environment_usage: EnvironmentUsage;
    series: ApiPoint[];
    organizations: { slug: string; name: string }[];
    organization: string | null;
    applications: { slug: string; name: string }[];
    application: string | null;
    environments: { slug: string; name: string }[];
    environment: string | null;
    actor: string | null;
    days: number;
}) {
    const filter = organization ? `&organization=${encodeURIComponent(organization)}` : '';
    const appFilter = application ? `&application=${encodeURIComponent(application)}` : '';
    const envFilter = environment ? `&environment=${encodeURIComponent(environment)}` : '';
    const actorFilter = actor ? `&actor=${encodeURIComponent(actor)}` : '';
    const peak = Math.max(1, ...series.map((point) => point.requests));

    return (
        <Page>
            <div className="ui-crumbs">
                <Link className="ui-link" href="/">
                    Applications
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Usage</span>
            </div>

            <PageHeader
                eyebrow="Observe"
                title="Usage"
                subtitle={`${report.records} hourly buckets over the last ${days} day(s).`}
            />

            <Panel className="mb-6">
                <form method="get" action="/usage">
                    <div className="ui-panel-body">
                        <div className="ui-form-grid-3">
                            <Field label="Organization">
                                <Select name="organization" defaultValue={organization ?? ''}>
                                    <option value="">All organizations</option>
                                    {organizations.map((entry) => (
                                        <option key={entry.slug} value={entry.slug}>
                                            {entry.name}
                                        </option>
                                    ))}
                                </Select>
                            </Field>
                            <Field label="Application">
                                <Select name="application" defaultValue={application ?? ''}>
                                    <option value="">All applications</option>
                                    {applications.map((entry) => (
                                        <option key={entry.slug} value={entry.slug}>
                                            {entry.name}
                                        </option>
                                    ))}
                                </Select>
                            </Field>
                            <Field label="Environment">
                                <Select name="environment" defaultValue={environment ?? ''}>
                                    <option value="">All environments</option>
                                    {environments.map((entry) => (
                                        <option key={entry.slug} value={entry.slug}>
                                            {entry.name}
                                        </option>
                                    ))}
                                </Select>
                            </Field>
                            <Field label="Actor">
                                <Select name="actor" defaultValue={actor ?? ''}>
                                    <option value="">All actors</option>
                                    <option value="agent">Agents</option>
                                    <option value="human">Humans</option>
                                </Select>
                            </Field>
                            <Field label="Days">
                                <Input type="number" name="days" min={1} max={365} defaultValue={days} />
                            </Field>
                        </div>
                        <div className="ui-actions mt-4">
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Refresh
                            </button>
                            <a
                                className="ui-btn ui-btn-secondary"
                                href={`/api/usage/export?days=${days}${filter}`}
                            >
                                <Icon name="download" />
                                Download CSV
                            </a>
                        </div>
                    </div>
                </form>
            </Panel>

            <section className="ui-stat-grid mb-8" aria-label="Usage signals">
                <StatCard
                    label="Hourly buckets"
                    value={report.records.toLocaleString()}
                    meta={`Last ${days} day(s)`}
                />
                <StatCard
                    label="API requests"
                    value={api.requests.toLocaleString()}
                    meta={`${api.tokens_used} token(s) over ${api.days} day(s)`}
                />
                <StatCard
                    label="API cost"
                    value={money(api.cost_micros)}
                    meta={
                        api.price_micros_per_1k_requests > 0
                            ? `Priced at ${money(api.price_micros_per_1k_requests)} per 1,000 requests.`
                            : 'No per-request price configured.'
                    }
                />
                <StatCard
                    label="Estimated cost"
                    value={money(report.cost_micros + api.cost_micros)}
                    meta="Resource usage plus API requests."
                />
                <StatCard
                    label="Compute"
                    value={environment_usage.compute_replica_seconds.toLocaleString()}
                    meta={`replica-seconds over ${environment_usage.days} day(s)`}
                />
            </section>

            <section className="mt-10">
                <div className="mb-3">
                    <h2 className="ui-section-title">Totals</h2>
                </div>
                {report.totals.length === 0 ? (
                    <EmptyState
                        title="No usage buckets yet."
                        description={
                            <>
                                Run <span className="ui-mono">usage:collect</span>.
                            </>
                        }
                    />
                ) : (
                    <div className="ui-table-wrap">
                        <table className="ui-table">
                            <thead>
                                <tr>
                                    <th>Kind</th>
                                    <th>Unit</th>
                                    <th className="text-right">Quantity</th>
                                    <th className="text-right">Daily avg</th>
                                    <th className="text-right">30-day forecast</th>
                                    <th className="text-right">Cost</th>
                                </tr>
                            </thead>
                            <tbody>
                                {report.totals.map((total) => (
                                    <tr key={`${total.kind}-${total.unit}`}>
                                        <td className="text-[var(--ink)]">{total.kind}</td>
                                        <td className="ui-mono text-xs">{total.unit}</td>
                                        <td className="text-right tabular-nums">
                                            {format(total.quantity)}
                                        </td>
                                        <td className="text-right tabular-nums">
                                            {format(total.daily_average)}
                                        </td>
                                        <td className="text-right tabular-nums">
                                            {format(total.monthly_forecast)}
                                        </td>
                                        <td className="text-right tabular-nums">
                                            {money(total.cost_micros)}
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
            </section>

            <section className="mt-10">
                <div className="mb-3">
                    <h2 className="ui-section-title">By application</h2>
                </div>
                {report.applications.length === 0 ? (
                    <EmptyState title="No application usage." />
                ) : (
                    <div className="ui-list">
                        {report.applications.map((entry) => (
                            <div key={entry.application} className="ui-list-row">
                                <div className="min-w-0">
                                    <p className="text-[13px] font-[560] text-[var(--ink)]">
                                        {entry.application}
                                    </p>
                                    <p className="mt-1 text-xs text-[var(--ink-muted)]">
                                        {entry.totals
                                            .map(
                                                (total) =>
                                                    `${total.kind} ${format(total.quantity)} ${total.unit}`,
                                            )
                                            .join(' · ')}
                                    </p>
                                </div>
                                <span className="text-[13px] tabular-nums text-[var(--ink)]">
                                    {money(entry.cost_micros)}
                                </span>
                            </div>
                        ))}
                    </div>
                )}
            </section>

            <section className="mt-10">
                <div className="mb-3">
                    <h2 className="ui-section-title">Compute and API requests by environment</h2>
                    <p className="ui-section-desc">
                        {environment_usage.compute_replica_seconds.toLocaleString()} replica-seconds and{' '}
                        {environment_usage.api_requests.toLocaleString()} API request(s) over the last{' '}
                        {environment_usage.days} day(s).
                    </p>
                </div>
                <div className="ui-table-wrap">
                    <table className="ui-table">
                        <thead>
                            <tr>
                                <th>Environment</th>
                                <th>Application</th>
                                <th className="text-right">Compute (replica-s)</th>
                                <th className="text-right">API requests</th>
                                <th className="text-right">Share</th>
                                <th className="text-right">Cost</th>
                            </tr>
                        </thead>
                        <tbody>
                            {environment_usage.environments.map((row) => (
                                <tr key={row.environment_id}>
                                    <td className="text-[var(--ink)]">{row.environment}</td>
                                    <td>{row.application}</td>
                                    <td className="text-right tabular-nums">
                                        {format(row.compute_replica_seconds)}
                                    </td>
                                    <td className="text-right tabular-nums">
                                        {row.api_requests.toLocaleString()}
                                    </td>
                                    <td className="text-right tabular-nums">
                                        {percent(row.requests_share)}
                                    </td>
                                    <td className="text-right tabular-nums">{money(row.cost_micros)}</td>
                                </tr>
                            ))}
                            {environment_usage.unattributed_api_requests > 0 && (
                                <tr>
                                    <td className="ui-mono text-xs">unattributed</td>
                                    <td />
                                    <td className="text-right">0.00</td>
                                    <td className="text-right tabular-nums">
                                        {environment_usage.unattributed_api_requests.toLocaleString()}
                                    </td>
                                    <td className="text-right tabular-nums">
                                        {percent(
                                            environment_usage.unattributed_api_requests /
                                                Math.max(1, environment_usage.api_requests),
                                        )}
                                    </td>
                                    <td className="text-right tabular-nums">
                                        {money(environment_usage.unattributed_api_cost_micros)}
                                    </td>
                                </tr>
                            )}
                        </tbody>
                    </table>
                </div>
                <p className="ui-help mt-2">{environment_usage.compute_boundary}</p>
                <p className="ui-help mt-1">{environment_usage.api_request_boundary}</p>
                <a
                    className="ui-btn ui-btn-secondary mt-3"
                    href={`/api/usage/environments/export?days=${environment_usage.days}${filter}${appFilter}${envFilter}`}
                >
                    <Icon name="download" />
                    Download environment usage CSV
                </a>
            </section>

            <section className="mt-10">
                <div className="mb-3">
                    <h2 className="ui-section-title">API requests per day</h2>
                </div>
                <div className="ui-panel flex h-24 items-end gap-1 p-3">
                    {series.map((point) => (
                        <div
                            key={point.period_start}
                            title={`${point.period_start.slice(0, 10)}: ${point.requests.toLocaleString()} requests`}
                            className="min-w-0 flex-1 rounded-sm bg-[var(--accent-strong)]"
                            style={{ height: `${Math.max(2, (point.requests / peak) * 100)}%` }}
                        />
                    ))}
                </div>
                <p className="ui-help mt-1">
                    {series.length} day(s), peak {peak.toLocaleString()} request(s).
                </p>
            </section>

            <section className="mt-10">
                <div className="mb-3">
                    <h2 className="ui-section-title">API requests by token</h2>
                    <p className="ui-section-desc">
                        {api.requests.toLocaleString()} requests from {api.tokens_used} token(s) over the last{' '}
                        {api.days} day(s).{' '}
                        {api.price_micros_per_1k_requests > 0
                            ? `Priced at ${money(api.price_micros_per_1k_requests)} per 1,000 requests.`
                            : 'No per-request price configured.'}
                    </p>
                </div>
                {api.tokens.length === 0 ? (
                    <EmptyState
                        title="No metered API requests yet."
                        description="Requests are bucketed hourly by token and client."
                    />
                ) : (
                    <div className="ui-table-wrap">
                        <table className="ui-table">
                            <thead>
                                <tr>
                                    <th>Token</th>
                                    <th>Actor</th>
                                    <th>Clients</th>
                                    <th className="text-right">Requests</th>
                                    <th className="text-right">Share</th>
                                    <th className="text-right">Cost</th>
                                </tr>
                            </thead>
                            <tbody>
                                {api.tokens.map((token) => (
                                    <tr key={token.token_id}>
                                        <td className="text-[var(--ink)]">
                                            {token.token_name}
                                            <span className="ui-mono ml-2 text-[var(--ink-muted)]">
                                                #{token.token_id}
                                            </span>
                                        </td>
                                        <td>
                                            <Badge tone={token.actor === 'agent' ? 'warning' : 'neutral'}>
                                                {token.actor}
                                            </Badge>
                                        </td>
                                        <td className="text-[var(--ink-muted)]">
                                            {token.clients
                                                .map(
                                                    (client) =>
                                                        `${client.client} (${client.requests.toLocaleString()})`,
                                                )
                                                .join(', ')}
                                        </td>
                                        <td className="text-right tabular-nums">
                                            {token.requests.toLocaleString()}
                                        </td>
                                        <td className="text-right tabular-nums">
                                            {percent(token.share)}
                                        </td>
                                        <td className="text-right tabular-nums">
                                            {money(token.cost_micros)}
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
                <a
                    className="ui-btn ui-btn-secondary mt-3"
                    href={`/api/usage/api/export?days=${api.days}${filter}${appFilter}${envFilter}${actorFilter}`}
                >
                    <Icon name="download" />
                    Download API usage CSV
                </a>
            </section>

            <section className="mt-10">
                <div className="mb-3">
                    <h2 className="ui-section-title">Live resources</h2>
                </div>
                {current.length === 0 ? (
                    <EmptyState title="No live resources." />
                ) : (
                    <div className="ui-list">
                        {current.map((record) => (
                            <div key={record.subject} className="ui-list-row">
                                <span className="ui-mono text-[var(--ink)]">{record.subject}</span>
                                <span className="text-[var(--ink-muted)]">
                                    {record.application} · {format(record.quantity)} {record.unit}
                                </span>
                            </div>
                        ))}
                    </div>
                )}
            </section>
        </Page>
    );
}
