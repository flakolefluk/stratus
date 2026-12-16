type Total = {
    kind: string;
    unit: string;
    quantity: number;
    daily_average: number;
    monthly_forecast: number;
};
type ApplicationUsage = { application: string; organization_id: number; totals: Total[] };
type Report = {
    days: number;
    records: number;
    totals: Total[];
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
};
type EnvironmentUsage = {
    days: number;
    environments: EnvironmentUsageRow[];
    compute_replica_seconds: number;
    api_requests: number;
    unattributed_api_requests: number;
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
        <main className="mx-auto max-w-4xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>
            <h1 className="mt-4 text-3xl font-semibold">Usage</h1>
            <p className="mt-1 text-sm text-neutral-500">
                {report.records} hourly buckets over the last {days} day(s).
            </p>

            <form method="get" action="/usage" className="mt-4 flex flex-wrap items-end gap-3">
                <label className="text-sm">
                    <span className="block text-neutral-500">Organization</span>
                    <select
                        name="organization"
                        defaultValue={organization ?? ''}
                        className="mt-1 rounded border px-3 py-2"
                    >
                        <option value="">All organizations</option>
                        {organizations.map((entry) => (
                            <option key={entry.slug} value={entry.slug}>
                                {entry.name}
                            </option>
                        ))}
                    </select>
                </label>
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
                    <span className="block text-neutral-500">Environment</span>
                    <select
                        name="environment"
                        defaultValue={environment ?? ''}
                        className="mt-1 rounded border px-3 py-2"
                    >
                        <option value="">All environments</option>
                        {environments.map((entry) => (
                            <option key={entry.slug} value={entry.slug}>
                                {entry.name}
                            </option>
                        ))}
                    </select>
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Actor</span>
                    <select name="actor" defaultValue={actor ?? ''} className="mt-1 rounded border px-3 py-2">
                        <option value="">All actors</option>
                        <option value="agent">Agents</option>
                        <option value="human">Humans</option>
                    </select>
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Days</span>
                    <input
                        type="number"
                        name="days"
                        min={1}
                        max={365}
                        defaultValue={days}
                        className="mt-1 w-24 rounded border px-3 py-2"
                    />
                </label>
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Refresh
                </button>
                <a
                    className="rounded-lg border px-3 py-2 text-sm font-medium"
                    href={`/api/usage/export?days=${days}${filter}`}
                >
                    Download CSV
                </a>
            </form>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Totals</h2>
                <table className="mt-3 w-full text-left text-sm">
                    <thead className="text-neutral-500">
                        <tr>
                            <th className="py-2">Kind</th>
                            <th>Unit</th>
                            <th className="text-right">Quantity</th>
                            <th className="text-right">Daily avg</th>
                            <th className="text-right">30-day forecast</th>
                        </tr>
                    </thead>
                    <tbody className="divide-y">
                        {report.totals.map((total) => (
                            <tr key={`${total.kind}-${total.unit}`}>
                                <td className="py-2">{total.kind}</td>
                                <td className="font-mono text-xs">{total.unit}</td>
                                <td className="text-right">{format(total.quantity)}</td>
                                <td className="text-right">{format(total.daily_average)}</td>
                                <td className="text-right">{format(total.monthly_forecast)}</td>
                            </tr>
                        ))}
                    </tbody>
                </table>
                {report.totals.length === 0 && (
                    <p className="mt-2 text-sm text-neutral-500">
                        No usage buckets yet. Run <span className="font-mono">usage:collect</span>.
                    </p>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">By application</h2>
                <ul className="mt-3 divide-y rounded border text-sm">
                    {report.applications.map((application) => (
                        <li key={application.application} className="px-3 py-3">
                            <p className="font-medium">{application.application}</p>
                            <p className="mt-1 text-neutral-500">
                                {application.totals
                                    .map((total) => `${total.kind} ${format(total.quantity)} ${total.unit}`)
                                    .join(' · ')}
                            </p>
                        </li>
                    ))}
                </ul>
                {report.applications.length === 0 && (
                    <p className="mt-2 text-sm text-neutral-500">No application usage.</p>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Compute and API requests by environment</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    {environment_usage.compute_replica_seconds.toLocaleString()} replica-seconds and{' '}
                    {environment_usage.api_requests.toLocaleString()} API request(s) over the last{' '}
                    {environment_usage.days} day(s).
                </p>
                <table className="mt-3 w-full text-left text-sm">
                    <thead className="text-neutral-500">
                        <tr>
                            <th className="py-2">Environment</th>
                            <th>Application</th>
                            <th className="text-right">Compute (replica-s)</th>
                            <th className="text-right">API requests</th>
                            <th className="text-right">Share</th>
                        </tr>
                    </thead>
                    <tbody className="divide-y">
                        {environment_usage.environments.map((row) => (
                            <tr key={row.environment_id}>
                                <td className="py-2">{row.environment}</td>
                                <td>{row.application}</td>
                                <td className="text-right">{format(row.compute_replica_seconds)}</td>
                                <td className="text-right">{row.api_requests.toLocaleString()}</td>
                                <td className="text-right">{percent(row.requests_share)}</td>
                            </tr>
                        ))}
                        {environment_usage.unattributed_api_requests > 0 && (
                            <tr>
                                <td className="py-2 font-mono text-xs">unattributed</td>
                                <td />
                                <td className="text-right">0.00</td>
                                <td className="text-right">
                                    {environment_usage.unattributed_api_requests.toLocaleString()}
                                </td>
                                <td className="text-right">
                                    {percent(
                                        environment_usage.unattributed_api_requests /
                                            Math.max(1, environment_usage.api_requests),
                                    )}
                                </td>
                            </tr>
                        )}
                    </tbody>
                </table>
                <p className="mt-2 text-xs text-neutral-500">{environment_usage.compute_boundary}</p>
                <p className="mt-1 text-xs text-neutral-500">{environment_usage.api_request_boundary}</p>
                <a
                    className="mt-3 inline-block rounded-lg border px-3 py-2 text-sm font-medium"
                    href={`/api/usage/environments/export?days=${environment_usage.days}${filter}${appFilter}${envFilter}`}
                >
                    Download environment usage CSV
                </a>
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">API requests per day</h2>
                <div className="mt-3 flex h-24 items-end gap-1 rounded border p-2">
                    {series.map((point) => (
                        <div
                            key={point.period_start}
                            title={`${point.period_start.slice(0, 10)}: ${point.requests.toLocaleString()} requests`}
                            className="min-w-0 flex-1 rounded-sm bg-neutral-800"
                            style={{ height: `${Math.max(2, (point.requests / peak) * 100)}%` }}
                        />
                    ))}
                </div>
                <p className="mt-1 text-xs text-neutral-500">
                    {series.length} day(s), peak {peak.toLocaleString()} request(s).
                </p>
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">API requests by token</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    {api.requests.toLocaleString()} requests from {api.tokens_used} token(s) over the last{' '}
                    {api.days} day(s).{' '}
                    {api.price_micros_per_1k_requests > 0
                        ? `Priced at ${money(api.price_micros_per_1k_requests)} per 1,000 requests.`
                        : 'No per-request price configured.'}
                </p>
                <table className="mt-3 w-full text-left text-sm">
                    <thead className="text-neutral-500">
                        <tr>
                            <th className="py-2">Token</th>
                            <th>Actor</th>
                            <th>Clients</th>
                            <th className="text-right">Requests</th>
                            <th className="text-right">Share</th>
                            <th className="text-right">Cost</th>
                        </tr>
                    </thead>
                    <tbody className="divide-y">
                        {api.tokens.map((token) => (
                            <tr key={token.token_id}>
                                <td className="py-2">
                                    {token.token_name}
                                    <span className="ml-2 font-mono text-xs text-neutral-400">
                                        #{token.token_id}
                                    </span>
                                </td>
                                <td className={token.actor === 'agent' ? 'text-amber-700' : ''}>
                                    {token.actor}
                                </td>
                                <td className="text-neutral-500">
                                    {token.clients
                                        .map((client) => `${client.client} (${client.requests.toLocaleString()})`)
                                        .join(', ')}
                                </td>
                                <td className="text-right">{token.requests.toLocaleString()}</td>
                                <td className="text-right">{percent(token.share)}</td>
                                <td className="text-right">{money(token.cost_micros)}</td>
                            </tr>
                        ))}
                    </tbody>
                </table>
                {api.tokens.length === 0 && (
                    <p className="mt-2 text-sm text-neutral-500">
                        No metered API requests yet. Requests are bucketed hourly by token and client.
                    </p>
                )}
                <a
                    className="mt-3 inline-block rounded-lg border px-3 py-2 text-sm font-medium"
                    href={`/api/usage/api/export?days=${api.days}${filter}${appFilter}${envFilter}${actorFilter}`}
                >
                    Download API usage CSV
                </a>
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Live resources</h2>
                <ul className="mt-3 divide-y rounded border text-sm">
                    {current.map((record) => (
                        <li key={record.subject} className="flex justify-between gap-3 px-3 py-2">
                            <span className="font-mono text-xs">{record.subject}</span>
                            <span className="text-neutral-500">
                                {record.application} · {format(record.quantity)} {record.unit}
                            </span>
                        </li>
                    ))}
                </ul>
                {current.length === 0 && (
                    <p className="mt-2 text-sm text-neutral-500">No live resources.</p>
                )}
            </section>
        </main>
    );
}
