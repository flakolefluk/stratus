import { Link } from '@inertiajs/react';
import { Fragment } from 'react';

import AuditTimeline, { type AuditEntry } from '../../components/AuditTimeline';
import { Icon } from '../../components/icons';
import {
    Alert,
    Badge,
    EmptyState,
    Field,
    Input,
    Page,
    PageHeader,
    Panel,
    PanelHeader,
    Select,
    StatCard,
} from '../../components/ui';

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
    retention_tier?: string | null;
    usage_retention_days?: number | null;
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
        audit?: string | null;
        records?: number | null;
        audit_events?: number | null;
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
        <Page>
            <div className="ui-crumbs">
                <Link className="ui-link" href="/organizations">
                    Organizations
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">{organization.slug}</span>
            </div>

            <PageHeader
                eyebrow="Organization"
                title={organization.name}
                subtitle={<span className="ui-mono">{organization.slug}</span>}
            />

            {invitation_url ? (
                <Alert
                    tone="success"
                    className="mb-5"
                    title="Invitation created. Share this one-time link:"
                >
                    <a className="ui-link ui-mono mt-1 block break-all" href={invitation_url}>
                        {invitation_url}
                    </a>
                    <p className="ui-help mt-1">
                        The link expires in 7 days. It is not shown again.
                    </p>
                </Alert>
            ) : null}

            <section className="ui-stat-grid mb-5" aria-label="Quota summary">
                <StatCard label="Applications" value={quota(organization.max_applications)} />
                <StatCard label="Environments" value={quota(organization.max_environments)} />
                <StatCard label="Databases" value={quota(organization.max_databases)} />
                <StatCard label="Caches" value={quota(organization.max_caches)} />
                <StatCard label="Queues" value={quota(organization.max_queues)} />
                <StatCard label="Previews" value={quota(organization.max_previews)} />
            </section>

            <div className="flex flex-col gap-5">
                <Panel>
                    <PanelHeader title="Quotas" description="Leave a field blank for unlimited." />
                    <form method="post" action={`/organizations/${organization.slug}/quotas`}>
                        <input type="hidden" name="_token" value={csrf_token} />
                        <div className="ui-panel-body flex flex-col gap-6">
                            <div className="ui-form-grid-3">
                                {[
                                    ['max_applications', 'Applications', organization.max_applications],
                                    ['max_environments', 'Environments', organization.max_environments],
                                    ['max_databases', 'Databases', organization.max_databases],
                                    ['max_caches', 'Caches', organization.max_caches],
                                    ['max_queues', 'Queues', organization.max_queues],
                                    ['max_previews', 'Previews', organization.max_previews],
                                    [
                                        'max_compute_seconds',
                                        'Compute seconds (30d)',
                                        organization.max_compute_seconds,
                                    ],
                                    [
                                        'max_database_gib_seconds',
                                        'Database GiB-seconds (30d)',
                                        organization.max_database_gib_seconds,
                                    ],
                                    [
                                        'max_cache_mib_seconds',
                                        'Cache MiB-seconds (30d)',
                                        organization.max_cache_mib_seconds,
                                    ],
                                    [
                                        'max_queue_worker_seconds',
                                        'Queue worker-seconds (30d)',
                                        organization.max_queue_worker_seconds,
                                    ],
                                ].map(([name, label, value]) => (
                                    <Field key={String(name)} label={String(label)}>
                                        <Input
                                            type="number"
                                            name={String(name)}
                                            min={0}
                                            defaultValue={value === null ? '' : String(value)}
                                        />
                                    </Field>
                                ))}
                            </div>

                            <div className="ui-form-grid border-t border-white/8 pt-6">
                                <Field label="Usage alert webhook URL" className="ui-field-span">
                                    <Input
                                        type="url"
                                        name="notification_url"
                                        defaultValue={organization.notification_url ?? ''}
                                        placeholder="https://hooks.example.com/usage"
                                    />
                                </Field>
                                <Field label="Usage alert email" className="ui-field-span">
                                    <Input
                                        type="email"
                                        name="notification_email"
                                        defaultValue={organization.notification_email ?? ''}
                                        placeholder="ops@example.com"
                                    />
                                </Field>
                                <Field label="Retention tier">
                                    <Select
                                        name="retention_tier"
                                        defaultValue={organization.retention_tier ?? ''}
                                    >
                                        <option value="">Platform default</option>
                                        <option value="standard">Standard (30 days)</option>
                                        <option value="extended">Extended (90 days)</option>
                                        <option value="compliance">Compliance (365 days)</option>
                                    </Select>
                                </Field>
                                <Field label="Audit retention (days; blank = tier/default)">
                                    <Input
                                        type="number"
                                        name="audit_retention_days"
                                        min={1}
                                        defaultValue={
                                            organization.audit_retention_days === null ||
                                            organization.audit_retention_days === undefined
                                                ? ''
                                                : String(organization.audit_retention_days)
                                        }
                                    />
                                </Field>
                                <Field label="Usage retention (days; blank = tier/default)">
                                    <Input
                                        type="number"
                                        name="usage_retention_days"
                                        min={1}
                                        defaultValue={
                                            organization.usage_retention_days === null ||
                                            organization.usage_retention_days === undefined
                                                ? ''
                                                : String(organization.usage_retention_days)
                                        }
                                    />
                                </Field>
                                <Field
                                    label="API IP allowlist (comma-separated addresses or CIDRs; blank allows all)"
                                    className="ui-field-span"
                                >
                                    <Input
                                        type="text"
                                        name="api_ip_allowlist"
                                        defaultValue={organization.api_ip_allowlist ?? ''}
                                        placeholder="203.0.113.0/24, 2001:db8::/32"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field
                                    label="API request budget (30 days; blank is unlimited)"
                                    help={`${organization.api_requests_used ?? 0} used this window`}
                                >
                                    <Input
                                        type="number"
                                        name="api_request_budget"
                                        min={1}
                                        defaultValue={organization.api_request_budget ?? ''}
                                    />
                                </Field>
                                <Field label="Alert threshold (% of a quota)">
                                    <Input
                                        type="number"
                                        name="usage_alert_threshold"
                                        min={0}
                                        max={100}
                                        defaultValue={organization.usage_alert_threshold ?? 80}
                                    />
                                </Field>
                                <Field
                                    label="Usage export bucket (Bucket CR name; blank disables)"
                                    className="ui-field-span"
                                >
                                    <Input
                                        type="text"
                                        name="export_bucket"
                                        defaultValue={organization.export_bucket ?? ''}
                                        placeholder="siren-exports"
                                        className="ui-input-mono"
                                    />
                                </Field>
                            </div>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">
                                Quota limits apply across this organization and its environments.
                            </span>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Save quotas
                            </button>
                        </div>
                    </form>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Audit webhooks"
                        description={
                            <>
                                Post matching audit events for this organization to a webhook. Filter
                                with comma-separated actions such as{' '}
                                <span className="ui-mono">deployment.*</span> or{' '}
                                <span className="ui-mono">token.rotated</span>. A secret signs each
                                request with{' '}
                                <span className="ui-mono">X-Stratus-Signature: sha256=...</span>.
                            </>
                        }
                    />
                    <div className="ui-panel-body flex flex-col gap-5">
                        {subscriptions.length > 0 ? (
                            <div className="ui-table-wrap">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>Webhook</th>
                                            <th>Actions</th>
                                            <th>Actors</th>
                                            <th>State</th>
                                            <th>Last delivery</th>
                                            <th className="text-right">Controls</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {subscriptions.map((subscription) => (
                                            <Fragment key={subscription.id}>
                                                <tr>
                                                    <td className="max-w-[220px]">
                                                        <div className="flex flex-wrap items-center gap-1.5">
                                                            <span className="ui-mono truncate text-[var(--ink)]">
                                                                {subscription.url}
                                                            </span>
                                                            {subscription.has_secret ? (
                                                                <Badge>signed</Badge>
                                                            ) : null}
                                                        </div>
                                                    </td>
                                                    <td className="ui-mono">{subscription.actions}</td>
                                                    <td className="ui-mono">{subscription.actors}</td>
                                                    <td>
                                                        <Badge
                                                            tone={
                                                                subscription.active ? 'success' : 'neutral'
                                                            }
                                                            dot
                                                        >
                                                            {subscription.active ? 'active' : 'paused'}
                                                        </Badge>
                                                    </td>
                                                    <td className="ui-mono text-[var(--ink-muted)]">
                                                        {subscription.last_delivered_at ?? 'never'}
                                                    </td>
                                                    <td className="text-right">
                                                        {can_manage_subscriptions ? (
                                                            <div className="flex flex-wrap items-center justify-end gap-2 whitespace-nowrap">
                                                                <form
                                                                    method="post"
                                                                    action={`/organizations/${organization.slug}/audit-subscriptions/${subscription.id}/toggle`}
                                                                >
                                                                    <input
                                                                        type="hidden"
                                                                        name="_token"
                                                                        value={csrf_token}
                                                                    />
                                                                    <button
                                                                        type="submit"
                                                                        className="ui-btn ui-btn-secondary ui-btn-sm"
                                                                    >
                                                                        {subscription.active
                                                                            ? 'Pause'
                                                                            : 'Resume'}
                                                                    </button>
                                                                </form>
                                                                <form
                                                                    method="post"
                                                                    action={`/organizations/${organization.slug}/audit-subscriptions/${subscription.id}/test`}
                                                                >
                                                                    <input
                                                                        type="hidden"
                                                                        name="_token"
                                                                        value={csrf_token}
                                                                    />
                                                                    <button
                                                                        type="submit"
                                                                        className="ui-btn ui-btn-secondary ui-btn-sm"
                                                                    >
                                                                        Test
                                                                    </button>
                                                                </form>
                                                                <form
                                                                    method="post"
                                                                    action={`/organizations/${organization.slug}/audit-subscriptions/${subscription.id}/dispatch`}
                                                                >
                                                                    <input
                                                                        type="hidden"
                                                                        name="_token"
                                                                        value={csrf_token}
                                                                    />
                                                                    <button
                                                                        type="submit"
                                                                        className="ui-btn ui-btn-secondary ui-btn-sm"
                                                                    >
                                                                        Send now
                                                                    </button>
                                                                </form>
                                                                <form
                                                                    method="post"
                                                                    action={`/organizations/${organization.slug}/audit-subscriptions/${subscription.id}/redeliver`}
                                                                >
                                                                    <input
                                                                        type="hidden"
                                                                        name="_token"
                                                                        value={csrf_token}
                                                                    />
                                                                    <button
                                                                        type="submit"
                                                                        className="ui-btn ui-btn-secondary ui-btn-sm"
                                                                    >
                                                                        Redeliver
                                                                    </button>
                                                                </form>
                                                                <form
                                                                    method="post"
                                                                    action={`/organizations/${organization.slug}/audit-subscriptions/${subscription.id}/delete`}
                                                                >
                                                                    <input
                                                                        type="hidden"
                                                                        name="_token"
                                                                        value={csrf_token}
                                                                    />
                                                                    <button
                                                                        type="submit"
                                                                        className="ui-btn ui-btn-danger ui-btn-sm"
                                                                    >
                                                                        Delete
                                                                    </button>
                                                                </form>
                                                            </div>
                                                        ) : (
                                                            '-'
                                                        )}
                                                    </td>
                                                </tr>
                                                {can_manage_subscriptions ? (
                                                    <tr>
                                                        <td colSpan={6}>
                                                            <form
                                                                method="post"
                                                                action={`/organizations/${organization.slug}/audit-subscriptions/${subscription.id}/update`}
                                                                className="flex flex-wrap items-end gap-3"
                                                            >
                                                                <input
                                                                    type="hidden"
                                                                    name="_token"
                                                                    value={csrf_token}
                                                                />
                                                                <Field
                                                                    label="URL"
                                                                    className="min-w-[220px] flex-1"
                                                                >
                                                                    <Input
                                                                        type="url"
                                                                        name="url"
                                                                        defaultValue={subscription.url}
                                                                        className="ui-input-mono"
                                                                    />
                                                                </Field>
                                                                <Field
                                                                    label="Actions"
                                                                    className="min-w-[160px] flex-1"
                                                                >
                                                                    <Input
                                                                        type="text"
                                                                        name="actions"
                                                                        defaultValue={
                                                                            subscription.actions
                                                                        }
                                                                        className="ui-input-mono"
                                                                    />
                                                                </Field>
                                                                <Field
                                                                    label="Actors"
                                                                    className="min-w-[140px] flex-1"
                                                                >
                                                                    <Input
                                                                        type="text"
                                                                        name="actors"
                                                                        defaultValue={
                                                                            subscription.actors
                                                                        }
                                                                        className="ui-input-mono"
                                                                    />
                                                                </Field>
                                                                <button
                                                                    type="submit"
                                                                    className="ui-btn ui-btn-secondary"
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
                            </div>
                        ) : (
                            <EmptyState
                                title="No audit webhooks yet."
                                description={
                                    can_manage_subscriptions
                                        ? 'Add a webhook below to start posting matching audit events.'
                                        : undefined
                                }
                            />
                        )}

                        {can_manage_subscriptions ? (
                            <form
                                method="post"
                                action={`/organizations/${organization.slug}/audit-subscriptions`}
                                className="flex flex-wrap items-end gap-3 border-t border-white/8 pt-4"
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <Field label="Webhook URL" className="min-w-[240px] flex-1">
                                    <Input
                                        type="url"
                                        name="url"
                                        required
                                        placeholder="https://hooks.example.com/audit"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="Action filters" className="min-w-[150px] flex-1">
                                    <Input
                                        type="text"
                                        name="actions"
                                        defaultValue="*"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="Actor filters" className="min-w-[140px] flex-1">
                                    <Input
                                        type="text"
                                        name="actors"
                                        defaultValue="*"
                                        placeholder="system:*"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="Signing secret (optional)" className="min-w-[160px] flex-1">
                                    <Input
                                        type="password"
                                        name="secret"
                                        autoComplete="off"
                                    />
                                </Field>
                                <button type="submit" className="ui-btn ui-btn-primary">
                                    Add webhook
                                </button>
                            </form>
                        ) : null}

                        {audit_deliveries.length > 0 ? (
                            <div className="border-t border-white/8 pt-5">
                                <div className="mb-3 flex flex-wrap items-center justify-between gap-3">
                                    <h3 className="ui-section-title">Recent deliveries</h3>
                                    <a
                                        className="ui-btn ui-btn-secondary ui-btn-sm"
                                        href={`/organizations/${organization.slug}/audit-deliveries/export`}
                                    >
                                        <Icon name="download" />
                                        Download CSV
                                    </a>
                                </div>
                                <div className="ui-table-wrap">
                                    <table className="ui-table">
                                        <thead>
                                            <tr>
                                                <th>When</th>
                                                <th>Webhook</th>
                                                <th>Result</th>
                                                <th>Detail</th>
                                            </tr>
                                        </thead>
                                        <tbody>
                                            {audit_deliveries.map((delivery) => {
                                                const subscription = subscriptions.find(
                                                    (candidate) =>
                                                        candidate.id === delivery.subscription_id,
                                                );
                                                return (
                                                    <tr key={delivery.id}>
                                                        <td className="ui-mono whitespace-nowrap text-[var(--ink-muted)]">
                                                            {delivery.created_at}
                                                        </td>
                                                        <td className="ui-mono max-w-[220px] truncate">
                                                            {subscription?.url ??
                                                                `#${delivery.subscription_id ?? '-'}`}
                                                        </td>
                                                        <td className="whitespace-nowrap">
                                                            {delivery.event.replace('_', ' ')}
                                                        </td>
                                                        <td className="text-[var(--ink-muted)]">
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
                            </div>
                        ) : null}
                    </div>
                </Panel>

                {exports.length > 0 ? (
                    <Panel>
                        <PanelHeader title="Usage exports" />
                        <div className="ui-panel-body">
                            <div className="ui-table-wrap">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>Created</th>
                                            <th>Bucket</th>
                                            <th>Usage object</th>
                                            <th>Audit object</th>
                                            <th>Records</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {exports.map((entry) => (
                                            <tr key={entry.id}>
                                                <td className="ui-mono whitespace-nowrap text-[var(--ink-muted)]">
                                                    {entry.created_at}
                                                </td>
                                                <td className="ui-mono">{entry.bucket ?? '-'}</td>
                                                <td className="ui-mono">{entry.usage ?? '-'}</td>
                                                <td className="ui-mono">{entry.audit ?? '-'}</td>
                                                <td>
                                                    {entry.records ?? '-'} usage / {entry.audit_events ?? '-'} audit
                                                </td>
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            </div>
                        </div>
                    </Panel>
                ) : null}

                <Panel>
                    <PanelHeader title="Metered usage (30 days)" />
                    <div className="ui-panel-body">
                        <div className="ui-table-wrap">
                            <table className="ui-table">
                                <thead>
                                    <tr>
                                        <th>Kind</th>
                                        <th>Used</th>
                                        <th>Limit</th>
                                        <th className="text-right">Percent</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    {usage.map((row) => (
                                        <tr key={row.kind}>
                                            <td className="text-[var(--ink)]">{row.kind}</td>
                                            <td>{row.used.toFixed(0)}</td>
                                            <td>{row.limit === null ? 'unlimited' : row.limit}</td>
                                            <td className="text-right">
                                                {row.percent === null
                                                    ? '-'
                                                    : `${row.percent.toFixed(0)}%`}
                                            </td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </div>
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Git providers"
                        description="Connect a provider for repository discovery and private clones. Tokens are stored sealed and never returned."
                    />
                    <div className="ui-panel-body flex flex-col gap-6">
                        <section aria-labelledby="provider-github" className="flex flex-col gap-3">
                            <div>
                                <h3 id="provider-github" className="ui-section-title">
                                    GitHub
                                </h3>
                                <p className="ui-section-desc">
                                    Connect a token with repository access to pick repositories and
                                    clone private repositories during builds. The token is stored
                                    sealed and never returned.
                                </p>
                            </div>
                            {github.connected ? (
                                <div className="flex flex-wrap items-center justify-between gap-3">
                                    <span className="text-[13px] text-[var(--ink-soft)]">
                                        Connected as{' '}
                                        <span className="ui-mono text-[var(--ink)]">
                                            @{github.login}
                                        </span>
                                    </span>
                                    {can_manage_secrets && (
                                        <form
                                            method="post"
                                            action={`/organizations/${organization.slug}/github/disconnect`}
                                        >
                                            <input
                                                type="hidden"
                                                name="_token"
                                                value={csrf_token}
                                            />
                                            <button
                                                type="submit"
                                                className="ui-btn ui-btn-danger ui-btn-sm"
                                            >
                                                Disconnect
                                            </button>
                                        </form>
                                    )}
                                </div>
                            ) : can_manage_secrets ? (
                                <div className="flex flex-col gap-4">
                                    {github.oauth && (
                                        <div className="ui-actions">
                                            <a
                                                className="ui-btn ui-btn-secondary"
                                                href={`/auth/github?organization=${organization.slug}`}
                                            >
                                                Connect with GitHub
                                            </a>
                                        </div>
                                    )}
                                    <form
                                        method="post"
                                        action={`/organizations/${organization.slug}/github`}
                                        className="flex flex-wrap items-end gap-3"
                                    >
                                        <input type="hidden" name="_token" value={csrf_token} />
                                        <Field
                                            label="Personal access token"
                                            className="w-full max-w-md"
                                        >
                                            <Input
                                                type="password"
                                                name="token"
                                                autoComplete="off"
                                                required
                                            />
                                        </Field>
                                        <button
                                            type="submit"
                                            className="ui-btn ui-btn-secondary"
                                        >
                                            Connect
                                        </button>
                                    </form>
                                </div>
                            ) : (
                                <p className="text-xs text-[var(--ink-muted)]">Not connected.</p>
                            )}
                        </section>

                        <section
                            aria-labelledby="provider-gitlab"
                            className="flex flex-col gap-3 border-t border-white/8 pt-6"
                        >
                            <div>
                                <h3 id="provider-gitlab" className="ui-section-title">
                                    GitLab
                                </h3>
                                <p className="ui-section-desc">
                                    Connect a personal access token with <code>api</code> and{' '}
                                    <code>read_repository</code> scopes. The token is stored sealed
                                    and never returned.
                                </p>
                            </div>
                            {gitlab.connected ? (
                                <div className="flex flex-wrap items-center justify-between gap-3">
                                    <span className="text-[13px] text-[var(--ink-soft)]">
                                        Connected as{' '}
                                        <span className="ui-mono text-[var(--ink)]">
                                            @{gitlab.login}
                                        </span>
                                    </span>
                                    {can_manage_secrets && (
                                        <form
                                            method="post"
                                            action={`/organizations/${organization.slug}/gitlab/disconnect`}
                                        >
                                            <input
                                                type="hidden"
                                                name="_token"
                                                value={csrf_token}
                                            />
                                            <button
                                                type="submit"
                                                className="ui-btn ui-btn-danger ui-btn-sm"
                                            >
                                                Disconnect
                                            </button>
                                        </form>
                                    )}
                                </div>
                            ) : can_manage_secrets ? (
                                <div className="flex flex-col gap-4">
                                    {gitlab.oauth && (
                                        <div className="ui-actions">
                                            <a
                                                className="ui-btn ui-btn-secondary"
                                                href={`/auth/gitlab?organization=${organization.slug}`}
                                            >
                                                Connect with GitLab
                                            </a>
                                        </div>
                                    )}
                                    <form
                                        method="post"
                                        action={`/organizations/${organization.slug}/gitlab`}
                                        className="flex flex-wrap items-end gap-3"
                                    >
                                        <input type="hidden" name="_token" value={csrf_token} />
                                        <Field
                                            label="Personal access token"
                                            className="w-full max-w-md"
                                        >
                                            <Input
                                                type="password"
                                                name="token"
                                                autoComplete="off"
                                                required
                                            />
                                        </Field>
                                        <button
                                            type="submit"
                                            className="ui-btn ui-btn-secondary"
                                        >
                                            Connect
                                        </button>
                                    </form>
                                </div>
                            ) : (
                                <p className="text-xs text-[var(--ink-muted)]">Not connected.</p>
                            )}
                        </section>

                        <section
                            aria-labelledby="provider-bitbucket"
                            className="flex flex-col gap-3 border-t border-white/8 pt-6"
                        >
                            <div>
                                <h3 id="provider-bitbucket" className="ui-section-title">
                                    Bitbucket
                                </h3>
                                <p className="ui-section-desc">
                                    Connect an access token with repository read access. The token
                                    is stored sealed and never returned.
                                </p>
                            </div>
                            {bitbucket.connected ? (
                                <div className="flex flex-wrap items-center justify-between gap-3">
                                    <span className="text-[13px] text-[var(--ink-soft)]">
                                        Connected as{' '}
                                        <span className="ui-mono text-[var(--ink)]">
                                            @{bitbucket.login}
                                        </span>
                                    </span>
                                    {can_manage_secrets && (
                                        <form
                                            method="post"
                                            action={`/organizations/${organization.slug}/bitbucket/disconnect`}
                                        >
                                            <input
                                                type="hidden"
                                                name="_token"
                                                value={csrf_token}
                                            />
                                            <button
                                                type="submit"
                                                className="ui-btn ui-btn-danger ui-btn-sm"
                                            >
                                                Disconnect
                                            </button>
                                        </form>
                                    )}
                                </div>
                            ) : can_manage_secrets ? (
                                <div className="flex flex-col gap-4">
                                    {bitbucket.oauth && (
                                        <div className="ui-actions">
                                            <a
                                                className="ui-btn ui-btn-secondary"
                                                href={`/auth/bitbucket?organization=${organization.slug}`}
                                            >
                                                Connect with Bitbucket
                                            </a>
                                        </div>
                                    )}
                                    <form
                                        method="post"
                                        action={`/organizations/${organization.slug}/bitbucket`}
                                        className="flex flex-wrap items-end gap-3"
                                    >
                                        <input type="hidden" name="_token" value={csrf_token} />
                                        <Field label="Access token" className="w-full max-w-md">
                                            <Input
                                                type="password"
                                                name="token"
                                                autoComplete="off"
                                                required
                                            />
                                        </Field>
                                        <button
                                            type="submit"
                                            className="ui-btn ui-btn-secondary"
                                        >
                                            Connect
                                        </button>
                                    </form>
                                </div>
                            ) : (
                                <p className="text-xs text-[var(--ink-muted)]">Not connected.</p>
                            )}
                        </section>
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Organization secrets"
                        description="Injected into every environment in this organization at the lowest priority; environment secrets and variables override them."
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        {org_secrets.length === 0 ? (
                            <p className="text-xs text-[var(--ink-muted)]">
                                No organization secrets.
                            </p>
                        ) : (
                            <div className="ui-list">
                                {org_secrets.map((key) => (
                                    <div key={key} className="ui-list-row">
                                        <span className="ui-mono text-[var(--ink)]">{key}</span>
                                        {can_manage_secrets && (
                                            <form
                                                method="post"
                                                action={`/organizations/${organization.slug}/secrets/${key}/delete`}
                                            >
                                                <input
                                                    type="hidden"
                                                    name="_token"
                                                    value={csrf_token}
                                                />
                                                <button
                                                    type="submit"
                                                    className="ui-btn ui-btn-danger ui-btn-sm"
                                                >
                                                    Remove
                                                </button>
                                            </form>
                                        )}
                                    </div>
                                ))}
                            </div>
                        )}

                        {can_manage_secrets && (
                            <form
                                method="post"
                                action={`/organizations/${organization.slug}/secrets/add`}
                                className="flex flex-wrap items-end gap-3 border-t border-white/8 pt-4"
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <Field label="Key" className="min-w-[180px] flex-1">
                                    <Input name="key" required className="ui-input-mono" />
                                </Field>
                                <Field label="Value" className="min-w-[220px] flex-1">
                                    <Input name="value" className="ui-input-mono" />
                                </Field>
                                <button type="submit" className="ui-btn ui-btn-primary">
                                    Save secret
                                </button>
                            </form>
                        )}
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Members"
                        description="Assign dashboard users to this organization and manage their roles."
                        actions={
                            <a
                                className="ui-btn ui-btn-secondary ui-btn-sm"
                                href={`/organizations/${organization.slug}/members/export`}
                            >
                                <Icon name="download" />
                                Download members CSV
                            </a>
                        }
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        <form
                            method="post"
                            action={`/organizations/${organization.slug}/members`}
                            className="flex flex-wrap items-end gap-3"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <Field label="User email" className="min-w-[220px] flex-1">
                                <Input type="email" name="user" required />
                            </Field>
                            <Field label="Role" className="min-w-[180px]">
                                <Select name="role" defaultValue="member">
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
                                </Select>
                            </Field>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Add
                            </button>
                        </form>

                        {members.length === 0 ? (
                            <EmptyState
                                title="No members yet."
                                description="Add a dashboard user by email and assign a role."
                            />
                        ) : (
                            <div className="ui-table-wrap">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>Member</th>
                                            <th>Role</th>
                                            <th className="text-right">Actions</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {members.map((member) => (
                                            <tr key={member.id}>
                                                <td>
                                                    <span className="font-[560] text-[var(--ink)]">
                                                        {member.user?.name ?? 'Unknown'}
                                                    </span>
                                                    <span className="ui-mono ml-2 text-[var(--ink-muted)]">
                                                        {member.user?.email}
                                                    </span>
                                                </td>
                                                <td>
                                                    <form
                                                        method="post"
                                                        action={`/organizations/${organization.slug}/members/${member.id}`}
                                                        className="flex items-center gap-2 whitespace-nowrap"
                                                    >
                                                        <input
                                                            type="hidden"
                                                            name="_token"
                                                            value={csrf_token}
                                                        />
                                                        <Select
                                                            name="role"
                                                            defaultValue={member.role}
                                                            style={{
                                                                width: 160,
                                                                height: 32,
                                                                minHeight: 32,
                                                                fontSize: 12.5,
                                                            }}
                                                        >
                                                            <option value="viewer">viewer</option>
                                                            <option value="finance">finance</option>
                                                            <option value="restricted">
                                                                restricted
                                                            </option>
                                                            <option value="developer">
                                                                developer
                                                            </option>
                                                            <option value="member">member</option>
                                                            <option value="manager">manager</option>
                                                            <option value="admin">admin</option>
                                                            <option value="owner">owner</option>
                                                            {roles.map((role) => (
                                                                <option key={role.slug} value={role.role}>
                                                                    {role.name} ({role.base_role})
                                                                </option>
                                                            ))}
                                                        </Select>
                                                        <button
                                                            type="submit"
                                                            className="ui-btn ui-btn-secondary ui-btn-sm"
                                                        >
                                                            Save
                                                        </button>
                                                    </form>
                                                </td>
                                                <td className="text-right">
                                                    <form
                                                        method="post"
                                                        action={`/organizations/${organization.slug}/members/${member.id}/delete`}
                                                        className="inline-block"
                                                        onSubmit={(event) => {
                                                            if (
                                                                !window.confirm(
                                                                    `Remove ${member.user?.email}?`,
                                                                )
                                                            ) {
                                                                event.preventDefault();
                                                            }
                                                        }}
                                                    >
                                                        <input
                                                            type="hidden"
                                                            name="_token"
                                                            value={csrf_token}
                                                        />
                                                        <button
                                                            type="submit"
                                                            className="ui-btn ui-btn-danger ui-btn-sm"
                                                        >
                                                            Remove
                                                        </button>
                                                    </form>
                                                </td>
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            </div>
                        )}
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Custom roles"
                        description={
                            'Named roles backed by a built-in role. Assign them as custom:<slug> in the member and invitation forms.'
                        }
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        {can_invite ? (
                            <form
                                method="post"
                                action={`/organizations/${organization.slug}/roles`}
                                className="flex flex-wrap items-end gap-3"
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <Field label="Name" className="min-w-[180px] flex-1">
                                    <Input
                                        type="text"
                                        name="name"
                                        placeholder="Release manager"
                                        required
                                    />
                                </Field>
                                <Field label="Base role" className="min-w-[160px]">
                                    <Select name="base_role" defaultValue="developer">
                                        <option value="viewer">viewer</option>
                                        <option value="finance">finance</option>
                                        <option value="restricted">restricted</option>
                                        <option value="developer">developer</option>
                                        <option value="member">member</option>
                                        <option value="manager">manager</option>
                                    </Select>
                                </Field>
                                <Field
                                    label="Permissions"
                                    help="Comma-separated; blank copies the base role's defaults."
                                    className="min-w-[260px] flex-1"
                                >
                                    <Input
                                        type="text"
                                        name="permissions"
                                        placeholder="deployments:deploy, applications:write"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <button type="submit" className="ui-btn ui-btn-primary">
                                    Create
                                </button>
                            </form>
                        ) : null}
                        {roles.length === 0 ? (
                            <EmptyState
                                title="None yet."
                                description="Create a custom role to grant a named subset of permissions."
                            />
                        ) : (
                            <div className="ui-table-wrap">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>Name</th>
                                            <th>Assigned as</th>
                                            <th>Base</th>
                                            <th>Permissions</th>
                                            <th className="text-right">Actions</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {roles.map((role) => (
                                            <tr key={role.slug}>
                                                <td className="font-[560] text-[var(--ink)]">
                                                    {role.name}
                                                </td>
                                                <td className="ui-mono">{role.role}</td>
                                                <td>{role.base_role}</td>
                                                <td>
                                                    <form
                                                        method="post"
                                                        action={`/organizations/${organization.slug}/roles/${role.slug}/permissions`}
                                                        className="flex items-center gap-2 whitespace-nowrap"
                                                    >
                                                        <input
                                                            type="hidden"
                                                            name="_token"
                                                            value={csrf_token}
                                                        />
                                                        <Input
                                                            type="text"
                                                            name="permissions"
                                                            defaultValue={role.permissions.join(
                                                                ', ',
                                                            )}
                                                            className="ui-input-mono"
                                                            style={{
                                                                width: 230,
                                                                height: 32,
                                                                minHeight: 32,
                                                                fontSize: 12,
                                                            }}
                                                        />
                                                        <button
                                                            type="submit"
                                                            className="ui-btn ui-btn-secondary ui-btn-sm"
                                                        >
                                                            Save
                                                        </button>
                                                    </form>
                                                </td>
                                                <td className="text-right">
                                                    {can_invite ? (
                                                        <form
                                                            method="post"
                                                            action={`/organizations/${organization.slug}/roles/${role.slug}/delete`}
                                                            className="inline-block"
                                                            onSubmit={(event) => {
                                                                if (
                                                                    !window.confirm(
                                                                        `Delete ${role.name}?`,
                                                                    )
                                                                ) {
                                                                    event.preventDefault();
                                                                }
                                                            }}
                                                        >
                                                            <input
                                                                type="hidden"
                                                                name="_token"
                                                                value={csrf_token}
                                                            />
                                                            <button
                                                                type="submit"
                                                                className="ui-btn ui-btn-danger ui-btn-sm"
                                                            >
                                                                Delete
                                                            </button>
                                                        </form>
                                                    ) : null}
                                                </td>
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            </div>
                        )}
                    </div>
                </Panel>

                {can_invite ? (
                    <Panel>
                        <PanelHeader
                            title="Invitations"
                            description="Invite people by email and manage pending one-time links."
                            actions={
                                <a
                                    className="ui-btn ui-btn-secondary ui-btn-sm"
                                    href={`/organizations/${organization.slug}/invitations/export`}
                                >
                                    <Icon name="download" />
                                    Download invitations CSV
                                </a>
                            }
                        />
                        <div className="ui-panel-body flex flex-col gap-4">
                            <form
                                method="post"
                                action={`/organizations/${organization.slug}/invitations`}
                                className="flex flex-wrap items-end gap-3"
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <Field label="Email" className="min-w-[220px] flex-1">
                                    <Input type="email" name="email" required />
                                </Field>
                                <Field label="Role" className="min-w-[180px]">
                                    <Select name="role" defaultValue="member">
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
                                    </Select>
                                </Field>
                                <button type="submit" className="ui-btn ui-btn-primary">
                                    Invite
                                </button>
                            </form>

                            {invitations.length === 0 ? (
                                <p className="text-xs text-[var(--ink-muted)]">
                                    No pending invitations.
                                </p>
                            ) : (
                                <div className="ui-table-wrap">
                                    <table className="ui-table">
                                        <thead>
                                            <tr>
                                                <th>Email</th>
                                                <th>Role</th>
                                                <th>Expires</th>
                                                <th className="text-right">Actions</th>
                                            </tr>
                                        </thead>
                                        <tbody>
                                            {invitations.map((invitation) => (
                                                <tr key={invitation.id}>
                                                    <td>{invitation.email}</td>
                                                    <td>{invitation.role}</td>
                                                    <td className="ui-mono whitespace-nowrap text-[var(--ink-muted)]">
                                                        {invitation.expires_at}
                                                    </td>
                                                    <td className="text-right">
                                                        <div className="flex items-center justify-end gap-2 whitespace-nowrap">
                                                            <form
                                                                method="post"
                                                                action={`/organizations/${organization.slug}/invitations/${invitation.id}/resend`}
                                                            >
                                                                <input
                                                                    type="hidden"
                                                                    name="_token"
                                                                    value={csrf_token}
                                                                />
                                                                <button
                                                                    type="submit"
                                                                    className="ui-btn ui-btn-secondary ui-btn-sm"
                                                                >
                                                                    Resend
                                                                </button>
                                                            </form>
                                                            <form
                                                                method="post"
                                                                action={`/organizations/${organization.slug}/invitations/${invitation.id}/revoke`}
                                                            >
                                                                <input
                                                                    type="hidden"
                                                                    name="_token"
                                                                    value={csrf_token}
                                                                />
                                                                <button
                                                                    type="submit"
                                                                    className="ui-btn ui-btn-danger ui-btn-sm"
                                                                >
                                                                    Revoke
                                                                </button>
                                                            </form>
                                                        </div>
                                                    </td>
                                                </tr>
                                            ))}
                                        </tbody>
                                    </table>
                                </div>
                            )}
                        </div>
                    </Panel>
                ) : null}

                <Panel>
                    <PanelHeader title="Applications" />
                    <div className="ui-panel-body">
                        {applications.length === 0 ? (
                            <EmptyState
                                title="No applications yet"
                                description="Applications in this organization will appear here."
                            />
                        ) : (
                            <div className="ui-list">
                                {applications.map((application) => (
                                    <div key={application.id} className="ui-list-row">
                                        <span className="text-[13px] font-[560] text-[var(--ink)]">
                                            {application.name}
                                        </span>
                                        <Link
                                            href={`/applications/${application.slug}`}
                                            className="ui-btn ui-btn-secondary ui-btn-sm"
                                        >
                                            Open
                                            <Icon name="arrow-right" />
                                        </Link>
                                    </div>
                                ))}
                            </div>
                        )}
                    </div>
                </Panel>
            </div>

            <AuditTimeline
                entries={activity}
                csvHref={`/organizations/${organization.slug}/activity.csv`}
                showSubject
            />
        </Page>
    );
}
