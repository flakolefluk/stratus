import { Fragment } from 'react';

import AuditTimeline, { type AuditEntry } from '../../components/AuditTimeline';

type Organization = {
    id: number;
    name: string;
    slug: string;
    max_applications: number | null;
    max_environments: number | null;
    max_databases: number | null;
    max_caches: number | null;
    max_queues: number | null;
    max_previews: number | null;
    max_compute_seconds: number | null;
    max_database_gib_seconds: number | null;
    max_cache_mib_seconds: number | null;
    max_queue_worker_seconds: number | null;
    notification_url: string | null;
    notification_email: string | null;
    usage_alert_threshold: number;
    export_bucket?: string | null;
    audit_retention_days?: number | null;
    api_ip_allowlist?: string | null;
    api_request_budget?: number | null;
    api_requests_used?: number | null;
};

type Member = {
    id: number;
    role: string;
    user: {
        id: number;
        name: string;
        email: string;
    } | null;
};

type Application = {
    id: number;
    name: string;
    slug: string;
};

type CustomRole = {
    id: number;
    name: string;
    slug: string;
    role: string;
    base_role: string;
    permissions: string[];
};

type Invitation = {
    id: number;
    email: string;
    role: string;
    expires_at: string;
};

type Subscription = {
    id: number;
    url: string;
    actions: string;
    actors: string;
    active: boolean;
    has_secret: boolean;
    last_delivered_at: string | null;
};

type Delivery = {
    id: number;
    subscription_id: number | null;
    event: string;
    status: number | null;
    events: number | null;
    error: string | null;
    created_at: string;
};

type Usage = {
    kind: string;
    unit: string;
    label: string;
    used: number;
    limit: number | null;
    percent: number | null;
};

function quota(value: number | null): string {
    return value === null ? 'unlimited' : String(value);
}

export default function OrganizationShow({
    organization,
    applications,
    members,
    roles,
    usage,
    invitations,
    can_invite,
    invitation_url,
    exports,
    subscriptions,
    audit_deliveries,
    can_manage_subscriptions,
    activity,
    org_secrets,
    can_manage_secrets,
    csrf_token,
    github,
    gitlab,
    bitbucket,
}: {
    organization: Organization;
    applications: Application[];
    usage: Usage[];
    members: Member[];
    roles: CustomRole[];
    invitations: Invitation[];
    can_invite: boolean;
    invitation_url: string | null;
    exports: {
        id: number;
        created_at: string;
        bucket?: string | null;
        usage?: string | null;
        records?: number | null;
        days?: number | null;
    }[];
    subscriptions: Subscription[];
    audit_deliveries: Delivery[];
    can_manage_subscriptions: boolean;
    activity: AuditEntry[];
    org_secrets: string[];
    can_manage_secrets: boolean;
    csrf_token: string;
    github: { connected: boolean; login: string | null; oauth: boolean };
    gitlab: { connected: boolean; login: string | null; oauth: boolean };
    bitbucket: { connected: boolean; login: string | null; oauth: boolean };
}) {
    return (
        <main className="mx-auto max-w-4xl p-8">
            <a className="text-sm underline" href="/organizations">
                Organizations
            </a>

            <h1 className="mt-4 text-3xl font-semibold">{organization.name}</h1>
            <p className="mt-1 text-sm text-neutral-500">{organization.slug}</p>

            {invitation_url ? (
                <div className="mt-4 rounded-lg border border-green-300 bg-green-50 p-4 text-sm">
                    <p className="font-medium">Invitation created. Share this one-time link:</p>
                    <a className="mt-1 block break-all font-mono text-xs underline" href={invitation_url}>
                        {invitation_url}
                    </a>
                    <p className="mt-1 text-neutral-600">
                        The link expires in 7 days. It is not shown again.
                    </p>
                </div>
            ) : null}

            <dl className="mt-6 grid grid-cols-3 gap-4 text-sm">
                <div>
                    <dt className="text-neutral-500">Applications</dt>
                    <dd>{quota(organization.max_applications)}</dd>
                </div>
                <div>
                    <dt className="text-neutral-500">Environments</dt>
                    <dd>{quota(organization.max_environments)}</dd>
                </div>
                <div>
                    <dt className="text-neutral-500">Databases</dt>
                    <dd>{quota(organization.max_databases)}</dd>
                </div>
                <div>
                    <dt className="text-neutral-500">Caches</dt>
                    <dd>{quota(organization.max_caches)}</dd>
                </div>
                <div>
                    <dt className="text-neutral-500">Queues</dt>
                    <dd>{quota(organization.max_queues)}</dd>
                </div>
                <div>
                    <dt className="text-neutral-500">Previews</dt>
                    <dd>{quota(organization.max_previews)}</dd>
                </div>
            </dl>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Quotas</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    Leave a field blank for unlimited.
                </p>
                <form
                    method="post"
                    action={`/organizations/${organization.slug}/quotas`}
                    className="mt-3 grid grid-cols-3 items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    {[
                        ['max_applications', 'Applications', organization.max_applications],
                        ['max_environments', 'Environments', organization.max_environments],
                        ['max_databases', 'Databases', organization.max_databases],
                        ['max_caches', 'Caches', organization.max_caches],
                        ['max_queues', 'Queues', organization.max_queues],
                        ['max_previews', 'Previews', organization.max_previews],
                        ['max_compute_seconds', 'Compute seconds (30d)', organization.max_compute_seconds],
                        [
                            'max_database_gib_seconds',
                            'Database GiB-seconds (30d)',
                            organization.max_database_gib_seconds,
                        ],
                        ['max_cache_mib_seconds', 'Cache MiB-seconds (30d)', organization.max_cache_mib_seconds],
                        [
                            'max_queue_worker_seconds',
                            'Queue worker-seconds (30d)',
                            organization.max_queue_worker_seconds,
                        ],
                    ].map(([name, label, value]) => (
                        <label key={String(name)} className="text-sm">
                            <span className="block text-neutral-500">{label}</span>
                            <input
                                type="number"
                                name={String(name)}
                                min={0}
                                defaultValue={value === null ? '' : String(value)}
                                className="mt-1 w-full rounded border px-3 py-2"
                            />
                        </label>
                    ))}
                    <label className="col-span-3 text-sm">
                        <span className="block text-neutral-500">Usage alert webhook URL</span>
                        <input
                            type="url"
                            name="notification_url"
                            defaultValue={organization.notification_url ?? ''}
                            placeholder="https://hooks.example.com/usage"
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="col-span-3 text-sm">
                        <span className="block text-neutral-500">Usage alert email</span>
                        <input
                            type="email"
                            name="notification_email"
                            defaultValue={organization.notification_email ?? ''}
                            placeholder="ops@example.com"
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="col-span-3 text-sm">
                        <span className="block text-neutral-500">
                            Audit retention (days; blank = platform default)
                        </span>
                        <input
                            type="number"
                            name="audit_retention_days"
                            min={1}
                            defaultValue={
                                organization.audit_retention_days === null ||
                                organization.audit_retention_days === undefined
                                    ? ''
                                    : String(organization.audit_retention_days)
                            }
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="col-span-3 text-sm">
                        <span className="block text-neutral-500">
                            API IP allowlist (comma-separated addresses or CIDRs; blank allows all)
                        </span>
                        <input
                            type="text"
                            name="api_ip_allowlist"
                            defaultValue={organization.api_ip_allowlist ?? ''}
                            placeholder="203.0.113.0/24, 2001:db8::/32"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">
                            API request budget (30 days; blank is unlimited)
                        </span>
                        <input
                            type="number"
                            name="api_request_budget"
                            min={1}
                            defaultValue={organization.api_request_budget ?? ''}
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                        <span className="mt-1 block text-xs text-neutral-500">
                            {organization.api_requests_used ?? 0} used this window
                        </span>
                    </label>
                    <label className="col-span-3 text-sm">
                        <span className="block text-neutral-500">
                            Alert threshold (% of a quota)
                        </span>
                        <input
                            type="number"
                            name="usage_alert_threshold"
                            min={0}
                            max={100}
                            defaultValue={organization.usage_alert_threshold ?? 80}
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="col-span-3 text-sm">
                        <span className="block text-neutral-500">
                            Usage export bucket (Bucket CR name; blank disables)
                        </span>
                        <input
                            type="text"
                            name="export_bucket"
                            defaultValue={organization.export_bucket ?? ''}
                            placeholder="siren-exports"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <button
                        type="submit"
                        className="w-fit rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Save quotas
                    </button>
                </form>
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Audit webhooks</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    Post matching audit events for this organization to a webhook. Filter with
                    comma-separated actions such as <span className="font-mono">deployment.*</span> or{' '}
                    <span className="font-mono">token.rotated</span>. A secret signs each request with{' '}
                    <span className="font-mono">X-Stratus-Signature: sha256=...</span>.
                </p>

                {subscriptions.length > 0 ? (
                    <table className="mt-3 w-full text-left text-sm">
                        <thead className="text-neutral-500">
                            <tr>
                                <th className="py-2">Webhook</th>
                                <th>Actions</th>
                                <th>Actors</th>
                                <th>State</th>
                                <th>Last delivery</th>
                                <th className="text-right">Controls</th>
                            </tr>
                        </thead>
                        <tbody className="divide-y">
                            {subscriptions.map((subscription) => (
                                <Fragment key={subscription.id}>
                                <tr>
                                    <td className="max-w-[220px] truncate py-2 font-mono text-xs">
                                        {subscription.url}
                                        {subscription.has_secret ? (
                                            <span className="ml-1 rounded bg-neutral-100 px-1 text-[10px] uppercase">
                                                signed
                                            </span>
                                        ) : null}
                                    </td>
                                    <td className="font-mono text-xs">{subscription.actions}</td>
                                    <td className="font-mono text-xs">{subscription.actors}</td>
                                    <td>{subscription.active ? 'active' : 'paused'}</td>
                                    <td className="font-mono text-xs">
                                        {subscription.last_delivered_at ?? 'never'}
                                    </td>
                                    <td className="py-2 text-right">
                                        {can_manage_subscriptions ? (
                                            <span className="inline-flex gap-3">
                                                <form
                                                    method="post"
                                                    action={`/organizations/${organization.slug}/audit-subscriptions/${subscription.id}/toggle`}
                                                >
                                                    <input type="hidden" name="_token" value={csrf_token} />
                                                    <button type="submit" className="underline">
                                                        {subscription.active ? 'Pause' : 'Resume'}
                                                    </button>
                                                </form>
                                                <form
                                                    method="post"
                                                    action={`/organizations/${organization.slug}/audit-subscriptions/${subscription.id}/test`}
                                                >
                                                    <input type="hidden" name="_token" value={csrf_token} />
                                                    <button type="submit" className="underline">
                                                        Test
                                                    </button>
                                                </form>
                                                <form
                                                    method="post"
                                                    action={`/organizations/${organization.slug}/audit-subscriptions/${subscription.id}/dispatch`}
                                                >
                                                    <input type="hidden" name="_token" value={csrf_token} />
                                                    <button type="submit" className="underline">
                                                        Send now
                                                    </button>
                                                </form>
                                                <form
                                                    method="post"
                                                    action={`/organizations/${organization.slug}/audit-subscriptions/${subscription.id}/redeliver`}
                                                >
                                                    <input type="hidden" name="_token" value={csrf_token} />
                                                    <button type="submit" className="underline">
                                                        Redeliver
                                                    </button>
                                                </form>
                                                <form
                                                    method="post"
                                                    action={`/organizations/${organization.slug}/audit-subscriptions/${subscription.id}/delete`}
                                                >
                                                    <input type="hidden" name="_token" value={csrf_token} />
                                                    <button type="submit" className="underline">
                                                        Delete
                                                    </button>
                                                </form>
                                            </span>
                                        ) : (
                                            '-'
                                        )}
                                    </td>
                                </tr>
                                {can_manage_subscriptions ? (
                                    <tr>
                                        <td colSpan={6} className="pb-4">
                                            <form
                                                method="post"
                                                action={`/organizations/${organization.slug}/audit-subscriptions/${subscription.id}/update`}
                                                className="grid grid-cols-4 items-end gap-2"
                                            >
                                                <input type="hidden" name="_token" value={csrf_token} />
                                                <label className="text-xs">
                                                    <span className="block text-neutral-500">URL</span>
                                                    <input
                                                        type="url"
                                                        name="url"
                                                        defaultValue={subscription.url}
                                                        className="mt-1 w-full rounded border px-2 py-1 font-mono text-xs"
                                                    />
                                                </label>
                                                <label className="text-xs">
                                                    <span className="block text-neutral-500">Actions</span>
                                                    <input
                                                        type="text"
                                                        name="actions"
                                                        defaultValue={subscription.actions}
                                                        className="mt-1 w-full rounded border px-2 py-1 font-mono text-xs"
                                                    />
                                                </label>
                                                <label className="text-xs">
                                                    <span className="block text-neutral-500">Actors</span>
                                                    <input
                                                        type="text"
                                                        name="actors"
                                                        defaultValue={subscription.actors}
                                                        className="mt-1 w-full rounded border px-2 py-1 font-mono text-xs"
                                                    />
                                                </label>
                                                <button
                                                    type="submit"
                                                    className="w-fit rounded-lg border px-3 py-1 text-xs font-medium"
                                                >
                                                    Save webhook
                                                </button>
                                            </form>
                                        </td>
                                    </tr>
                                ) : null}
                                </Fragment>
                            ))}
                        </tbody>
                    </table>
                ) : (
                    <p className="mt-3 text-sm text-neutral-500">No audit webhooks yet.</p>
                )}

                {can_manage_subscriptions ? (
                    <form
                        method="post"
                        action={`/organizations/${organization.slug}/audit-subscriptions`}
                        className="mt-4 grid grid-cols-3 items-end gap-3"
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <label className="col-span-3 text-sm">
                            <span className="block text-neutral-500">Webhook URL</span>
                            <input
                                type="url"
                                name="url"
                                required
                                placeholder="https://hooks.example.com/audit"
                                className="mt-1 w-full rounded border px-3 py-2"
                            />
                        </label>
                        <label className="col-span-2 text-sm">
                            <span className="block text-neutral-500">Action filters</span>
                            <input
                                type="text"
                                name="actions"
                                defaultValue="*"
                                className="mt-1 w-full rounded border px-3 py-2 font-mono"
                            />
                        </label>
                        <label className="text-sm">
                            <span className="block text-neutral-500">Actor filters</span>
                            <input
                                type="text"
                                name="actors"
                                defaultValue="*"
                                placeholder="system:*"
                                className="mt-1 w-full rounded border px-3 py-2 font-mono"
                            />
                        </label>
                        <label className="text-sm">
                            <span className="block text-neutral-500">Signing secret (optional)</span>
                            <input
                                type="password"
                                name="secret"
                                autoComplete="off"
                                className="mt-1 w-full rounded border px-3 py-2"
                            />
                        </label>
                        <button
                            type="submit"
                            className="w-fit rounded-lg border px-3 py-2 text-sm font-medium"
                        >
                            Add webhook
                        </button>
                    </form>
                ) : null}

                {audit_deliveries.length > 0 ? (
                    <div className="mt-6">
                        <div className="flex items-center justify-between">
                            <h3 className="text-sm font-semibold">Recent deliveries</h3>
                            <a
                                className="text-sm underline"
                                href={`/organizations/${organization.slug}/audit-deliveries/export`}
                            >
                                Download CSV
                            </a>
                        </div>
                        <table className="mt-2 w-full text-left text-sm">
                            <thead className="text-neutral-500">
                                <tr>
                                    <th className="py-2">When</th>
                                    <th>Webhook</th>
                                    <th>Result</th>
                                    <th>Detail</th>
                                </tr>
                            </thead>
                            <tbody className="divide-y">
                                {audit_deliveries.map((delivery) => {
                                    const subscription = subscriptions.find(
                                        (candidate) => candidate.id === delivery.subscription_id,
                                    );
                                    return (
                                        <tr key={delivery.id}>
                                            <td className="py-2 font-mono text-xs">{delivery.created_at}</td>
                                            <td className="max-w-[220px] truncate font-mono text-xs">
                                                {subscription?.url ?? `#${delivery.subscription_id ?? '-'}`}
                                            </td>
                                            <td className="text-xs">{delivery.event.replace('_', ' ')}</td>
                                            <td className="text-xs text-neutral-500">
                                                {delivery.error
                                                    ? delivery.error
                                                    : `${delivery.events ?? '-'} event(s) · HTTP ${delivery.status ?? '-'}`}
                                            </td>
                                        </tr>
                                    );
                                })}
                            </tbody>
                        </table>
                    </div>
                ) : null}
            </section>

            {exports.length > 0 ? (
                <section className="mt-10">
                    <h2 className="text-xl font-semibold">Usage exports</h2>
                    <table className="mt-3 w-full text-left text-sm">
                        <thead className="text-neutral-500">
                            <tr>
                                <th className="py-2">Created</th>
                                <th>Bucket</th>
                                <th>Object</th>
                                <th>Records</th>
                            </tr>
                        </thead>
                        <tbody className="divide-y">
                            {exports.map((entry) => (
                                <tr key={entry.id}>
                                    <td className="py-2 font-mono text-xs">{entry.created_at}</td>
                                    <td className="font-mono text-xs">{entry.bucket ?? '-'}</td>
                                    <td className="font-mono text-xs">{entry.usage ?? '-'}</td>
                                    <td>{entry.records ?? '-'}</td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </section>
            ) : null}

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Metered usage (30 days)</h2>
                <table className="mt-3 w-full text-left text-sm">
                    <thead className="text-neutral-500">
                        <tr>
                            <th className="py-2">Kind</th>
                            <th>Used</th>
                            <th>Limit</th>
                            <th className="text-right">Percent</th>
                        </tr>
                    </thead>
                    <tbody className="divide-y">
                        {usage.map((row) => (
                            <tr key={row.kind}>
                                <td className="py-2">{row.kind}</td>
                                <td>{row.used.toFixed(0)}</td>
                                <td>{row.limit === null ? 'unlimited' : row.limit}</td>
                                <td className="text-right">
                                    {row.percent === null ? '-' : `${row.percent.toFixed(0)}%`}
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">GitHub</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    Connect a token with repository access to pick repositories and clone private
                    repositories during builds. The token is stored sealed and never returned.
                </p>
                {github.connected ? (
                    <div className="mt-3 flex items-center gap-3 text-sm">
                        <span>
                            Connected as <span className="font-mono">@{github.login}</span>
                        </span>
                        {can_manage_secrets && (
                            <form
                                method="post"
                                action={`/organizations/${organization.slug}/github/disconnect`}
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="text-xs underline">
                                    Disconnect
                                </button>
                            </form>
                        )}
                    </div>
                ) : can_manage_secrets ? (
                    <>
                    {github.oauth && (
                        <p className="mt-3">
                            <a
                                className="rounded-lg border px-3 py-2 text-sm font-medium"
                                href={`/auth/github?organization=${organization.slug}`}
                            >
                                Connect with GitHub
                            </a>
                        </p>
                    )}
                    <form
                        method="post"
                        action={`/organizations/${organization.slug}/github`}
                        className="mt-3 flex items-end gap-3"
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <label className="text-sm">
                            <span className="block text-neutral-500">Personal access token</span>
                            <input
                                type="password"
                                name="token"
                                autoComplete="off"
                                required
                                className="mt-1 w-96 rounded border px-3 py-2"
                            />
                        </label>
                        <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                            Connect
                        </button>
                    </form>
                    </>
                ) : (
                    <p className="mt-2 text-sm text-neutral-500">Not connected.</p>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">GitLab</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    Connect a personal access token with <code>api</code> and{' '}
                    <code>read_repository</code> scopes. The token is stored sealed and never
                    returned.
                </p>
                {gitlab.connected ? (
                    <div className="mt-3 flex items-center gap-3 text-sm">
                        <span>
                            Connected as <span className="font-mono">@{gitlab.login}</span>
                        </span>
                        {can_manage_secrets && (
                            <form
                                method="post"
                                action={`/organizations/${organization.slug}/gitlab/disconnect`}
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="text-xs underline">
                                    Disconnect
                                </button>
                            </form>
                        )}
                    </div>
                ) : can_manage_secrets ? (
                    <>
                    {gitlab.oauth && (
                        <p className="mt-3">
                            <a
                                className="rounded-lg border px-3 py-2 text-sm font-medium"
                                href={`/auth/gitlab?organization=${organization.slug}`}
                            >
                                Connect with GitLab
                            </a>
                        </p>
                    )}
                    <form
                        method="post"
                        action={`/organizations/${organization.slug}/gitlab`}
                        className="mt-3 flex items-end gap-3"
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <label className="text-sm">
                            <span className="block text-neutral-500">Personal access token</span>
                            <input
                                type="password"
                                name="token"
                                autoComplete="off"
                                required
                                className="mt-1 w-96 rounded border px-3 py-2"
                            />
                        </label>
                        <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                            Connect
                        </button>
                    </form>
                    </>
                ) : (
                    <p className="mt-2 text-sm text-neutral-500">Not connected.</p>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Bitbucket</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    Connect an access token with repository read access. The token is stored
                    sealed and never returned.
                </p>
                {bitbucket.connected ? (
                    <div className="mt-3 flex items-center gap-3 text-sm">
                        <span>
                            Connected as <span className="font-mono">@{bitbucket.login}</span>
                        </span>
                        {can_manage_secrets && (
                            <form
                                method="post"
                                action={`/organizations/${organization.slug}/bitbucket/disconnect`}
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="text-xs underline">
                                    Disconnect
                                </button>
                            </form>
                        )}
                    </div>
                ) : can_manage_secrets ? (
                    <>
                    {bitbucket.oauth && (
                        <p className="mt-3">
                            <a
                                className="rounded-lg border px-3 py-2 text-sm font-medium"
                                href={`/auth/bitbucket?organization=${organization.slug}`}
                            >
                                Connect with Bitbucket
                            </a>
                        </p>
                    )}
                    <form
                        method="post"
                        action={`/organizations/${organization.slug}/bitbucket`}
                        className="mt-3 flex items-end gap-3"
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <label className="text-sm">
                            <span className="block text-neutral-500">Access token</span>
                            <input
                                type="password"
                                name="token"
                                autoComplete="off"
                                required
                                className="mt-1 w-96 rounded border px-3 py-2"
                            />
                        </label>
                        <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                            Connect
                        </button>
                    </form>
                    </>
                ) : (
                    <p className="mt-2 text-sm text-neutral-500">Not connected.</p>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Organization secrets</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    Injected into every environment in this organization at the lowest priority;
                    environment secrets and variables override them.
                </p>
                {org_secrets.length === 0 ? (
                    <p className="mt-2 text-sm text-neutral-500">No organization secrets.</p>
                ) : (
                    <ul className="mt-3 space-y-1 text-sm">
                        {org_secrets.map((key) => (
                            <li key={key} className="flex items-center gap-3">
                                <span className="font-mono text-xs">{key}</span>
                                {can_manage_secrets && (
                                    <form
                                        method="post"
                                        action={`/organizations/${organization.slug}/secrets/${key}/delete`}
                                    >
                                        <input type="hidden" name="_token" value={csrf_token} />
                                        <button type="submit" className="text-xs underline">
                                            Remove
                                        </button>
                                    </form>
                                )}
                            </li>
                        ))}
                    </ul>
                )}
                {can_manage_secrets && (
                    <form
                        method="post"
                        action={`/organizations/${organization.slug}/secrets/add`}
                        className="mt-4 flex items-end gap-3"
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <label className="text-sm">
                            <span className="block text-neutral-500">Key</span>
                            <input
                                name="key"
                                required
                                className="mt-1 rounded border px-3 py-2 font-mono"
                            />
                        </label>
                        <label className="text-sm">
                            <span className="block text-neutral-500">Value</span>
                            <input
                                name="value"
                                className="mt-1 rounded border px-3 py-2 font-mono"
                            />
                        </label>
                        <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                            Save secret
                        </button>
                    </form>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Members</h2>
                <a
                    className="mt-1 inline-block text-sm underline"
                    href={`/organizations/${organization.slug}/members/export`}
                >
                    Download members CSV
                </a>
                <form
                    method="post"
                    action={`/organizations/${organization.slug}/members`}
                    className="mt-3 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">User email</span>
                        <input
                            type="email"
                            name="user"
                            required
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Role</span>
                        <select name="role" defaultValue="member" className="mt-1 rounded border px-3 py-2">
                            <option value="viewer">viewer</option>
                            <option value="finance">finance</option>
                            <option value="restricted">restricted</option>
                            <option value="developer">developer</option>
                            <option value="member">member</option>
                            <option value="manager">manager</option>
                            <option value="admin">admin</option>
                            <option value="owner">owner</option>
                            {roles.map((role) => (
                                <option key={role.slug} value={role.role}>
                                    {role.name} ({role.base_role})
                                </option>
                            ))}
                        </select>
                    </label>
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        Add
                    </button>
                </form>

                <table className="mt-4 w-full text-left text-sm">
                    <thead>
                        <tr>
                            <th className="border-b py-2">Member</th>
                            <th className="border-b py-2">Role</th>
                            <th className="border-b py-2"></th>
                        </tr>
                    </thead>
                    <tbody>
                        {members.map((member) => (
                            <tr key={member.id}>
                                <td className="border-b py-2">
                                    <span className="font-medium">{member.user?.name ?? 'Unknown'}</span>
                                    <span className="ml-2 text-xs text-neutral-500">
                                        {member.user?.email}
                                    </span>
                                </td>
                                <td className="border-b py-2">
                                    <form
                                        method="post"
                                        action={`/organizations/${organization.slug}/members/${member.id}`}
                                        className="flex items-center gap-2"
                                    >
                                        <input type="hidden" name="_token" value={csrf_token} />
                                        <select name="role" defaultValue={member.role} className="rounded border px-2 py-1">
                                            <option value="viewer">viewer</option>
                                            <option value="finance">finance</option>
                                            <option value="restricted">restricted</option>
                                            <option value="developer">developer</option>
                                            <option value="member">member</option>
                                            <option value="manager">manager</option>
                                            <option value="admin">admin</option>
                                            <option value="owner">owner</option>
                                            {roles.map((role) => (
                                                <option key={role.slug} value={role.role}>
                                                    {role.name} ({role.base_role})
                                                </option>
                                            ))}
                                        </select>
                                        <button type="submit" className="text-xs underline">
                                            Save
                                        </button>
                                    </form>
                                </td>
                                <td className="border-b py-2 text-right">
                                    <form
                                        method="post"
                                        action={`/organizations/${organization.slug}/members/${member.id}/delete`}
                                        onSubmit={(event) => {
                                            if (!window.confirm(`Remove ${member.user?.email}?`)) {
                                                event.preventDefault();
                                            }
                                        }}
                                    >
                                        <input type="hidden" name="_token" value={csrf_token} />
                                        <button type="submit" className="text-xs underline">
                                            Remove
                                        </button>
                                    </form>
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Custom roles</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    Named roles backed by a built-in role. Assign them as
                    custom:&lt;slug&gt; in the member and invitation forms.
                </p>
                {can_invite ? (
                    <form
                        method="post"
                        action={`/organizations/${organization.slug}/roles`}
                        className="mt-3 flex items-end gap-3"
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <label className="text-sm">
                            <span className="block text-neutral-500">Name</span>
                            <input
                                type="text"
                                name="name"
                                placeholder="Release manager"
                                required
                                className="mt-1 rounded border px-3 py-2"
                            />
                        </label>
                        <label className="text-sm">
                            <span className="block text-neutral-500">Base role</span>
                            <select name="base_role" defaultValue="developer" className="mt-1 rounded border px-3 py-2">
                                <option value="viewer">viewer</option>
                                <option value="finance">finance</option>
                                <option value="restricted">restricted</option>
                                <option value="developer">developer</option>
                                <option value="member">member</option>
                                <option value="manager">manager</option>
                            </select>
                        </label>
                        <label className="text-sm">
                            <span className="block text-neutral-500">Permissions</span>
                            <input
                                type="text"
                                name="permissions"
                                placeholder="deployments:deploy, applications:write"
                                className="mt-1 w-72 rounded border px-3 py-2 font-mono text-xs"
                            />
                            <span className="mt-1 block text-xs text-neutral-500">
                                Comma-separated; blank copies the base role's defaults.
                            </span>
                        </label>
                        <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                            Create
                        </button>
                    </form>
                ) : null}
                {roles.length === 0 ? (
                    <p className="mt-3 text-sm text-neutral-500">None yet.</p>
                ) : (
                    <table className="mt-3 w-full text-left text-sm">
                        <thead>
                            <tr>
                                <th className="border-b py-2">Name</th>
                                <th className="border-b py-2">Assigned as</th>
                                <th className="border-b py-2">Base</th>
                                <th className="border-b py-2">Permissions</th>
                                <th className="border-b py-2" />
                            </tr>
                        </thead>
                        <tbody>
                            {roles.map((role) => (
                                <tr key={role.slug}>
                                    <td className="border-b py-2">{role.name}</td>
                                    <td className="border-b py-2 font-mono text-xs">{role.role}</td>
                                    <td className="border-b py-2">{role.base_role}</td>
                                    <td className="border-b py-2">
                                        <form
                                            method="post"
                                            action={`/organizations/${organization.slug}/roles/${role.slug}/permissions`}
                                            className="flex items-center gap-2"
                                        >
                                            <input type="hidden" name="_token" value={csrf_token} />
                                            <input
                                                type="text"
                                                name="permissions"
                                                defaultValue={role.permissions.join(', ')}
                                                className="w-64 rounded border px-2 py-1 font-mono text-xs"
                                            />
                                            <button type="submit" className="text-xs underline">
                                                Save
                                            </button>
                                        </form>
                                    </td>
                                    <td className="border-b py-2 text-right">
                                        {can_invite ? (
                                            <form
                                                method="post"
                                                action={`/organizations/${organization.slug}/roles/${role.slug}/delete`}
                                                onSubmit={(event) => {
                                                    if (!window.confirm(`Delete ${role.name}?`)) {
                                                        event.preventDefault();
                                                    }
                                                }}
                                            >
                                                <input type="hidden" name="_token" value={csrf_token} />
                                                <button type="submit" className="text-xs underline">
                                                    Delete
                                                </button>
                                            </form>
                                        ) : null}
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                )}
            </section>

            {can_invite ? (
                <section className="mt-10">
                    <h2 className="text-xl font-semibold">Invitations</h2>
                    <a
                        className="mt-1 inline-block text-sm underline"
                        href={`/organizations/${organization.slug}/invitations/export`}
                    >
                        Download invitations CSV
                    </a>
                    <form
                        method="post"
                        action={`/organizations/${organization.slug}/invitations`}
                        className="mt-3 flex items-end gap-3"
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <label className="text-sm">
                            <span className="block text-neutral-500">Email</span>
                            <input
                                type="email"
                                name="email"
                                required
                                className="mt-1 rounded border px-3 py-2"
                            />
                        </label>
                        <label className="text-sm">
                            <span className="block text-neutral-500">Role</span>
                            <select name="role" defaultValue="member" className="mt-1 rounded border px-3 py-2">
                                <option value="viewer">viewer</option>
                                <option value="finance">finance</option>
                                <option value="restricted">restricted</option>
                                <option value="developer">developer</option>
                                <option value="member">member</option>
                                <option value="manager">manager</option>
                                <option value="admin">admin</option>
                                <option value="owner">owner</option>
                                {roles.map((role) => (
                                    <option key={role.slug} value={role.role}>
                                        {role.name} ({role.base_role})
                                    </option>
                                ))}
                            </select>
                        </label>
                        <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                            Invite
                        </button>
                    </form>

                    {invitations.length === 0 ? (
                        <p className="mt-3 text-sm text-neutral-500">No pending invitations.</p>
                    ) : (
                        <table className="mt-4 w-full text-left text-sm">
                            <thead>
                                <tr>
                                    <th className="border-b py-2">Email</th>
                                    <th className="border-b py-2">Role</th>
                                    <th className="border-b py-2">Expires</th>
                                    <th className="border-b py-2"></th>
                                </tr>
                            </thead>
                            <tbody>
                                {invitations.map((invitation) => (
                                    <tr key={invitation.id}>
                                        <td className="border-b py-2">{invitation.email}</td>
                                        <td className="border-b py-2">{invitation.role}</td>
                                        <td className="border-b py-2 font-mono text-xs">
                                            {invitation.expires_at}
                                        </td>
                                        <td className="border-b py-2 text-right">
                                            <div className="flex items-center justify-end gap-3">
                                                <form
                                                    method="post"
                                                    action={`/organizations/${organization.slug}/invitations/${invitation.id}/resend`}
                                                >
                                                    <input type="hidden" name="_token" value={csrf_token} />
                                                    <button type="submit" className="text-xs underline">
                                                        Resend
                                                    </button>
                                                </form>
                                                <form
                                                    method="post"
                                                    action={`/organizations/${organization.slug}/invitations/${invitation.id}/revoke`}
                                                >
                                                    <input type="hidden" name="_token" value={csrf_token} />
                                                    <button type="submit" className="text-xs underline">
                                                        Revoke
                                                    </button>
                                                </form>
                                            </div>
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    )}
                </section>
            ) : null}

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Applications</h2>
                <ul className="mt-2 divide-y rounded-lg border">
                    {applications.map((application) => (
                        <li
                            key={application.id}
                            className="flex items-center justify-between p-3 text-sm"
                        >
                            <span className="font-medium">{application.name}</span>
                            <a className="underline" href={`/applications/${application.slug}`}>
                                Open
                            </a>
                        </li>
                    ))}
                </ul>
            </section>

            <AuditTimeline entries={activity} csvHref={`/organizations/${organization.slug}/activity.csv`} showSubject />
        </main>
    );
}
