import { Link } from '@inertiajs/react';

import AuditTimeline, { type AuditEntry } from '../../components/AuditTimeline';
import { Icon } from '../../components/icons';
import {
    Alert,
    Avatar,
    Badge,
    EmptyState,
    Field,
    Input,
    Page,
    PageHeader,
    Panel,
    PanelHeader,
    Select,
    StatusBadge,
    Textarea,
} from '../../components/ui';

type Command = {
    name: string;
    command?: string | null;
    status: string;
    started_at?: string | null;
};

type Environment = {
    id: number;
    name: string;
    slug: string;
    branch: string;
    status: string;
};

type Release = {
    id: number;
    image?: string | null;
    status: string;
    created_at: string;
};

type Domain = {
    id: number;
    hostname: string;
    status: string;
    updated_at?: string;
};

type EnvironmentMember = {
    id: number;
    role: string;
    user_id: number;
    user: { name: string; email: string } | null;
};

export default function EnvironmentShow({
    environment,
    releases,
    variables,
    domains,
    members,
    can_manage_members,
    deployment,
    resources,
    spec,
    schedule_wake_times,
    schedule_next_wake_at,
    commands,
    canary_ready,
    canary_analysis,
    health,
    failed_jobs,
    certificates,
    reverb,
    deploy_hook,
    activity,
    doctor,
    pending,
    can_reveal,
    revealed,
    registry,
    csrf_token,
}: {
    environment: Environment;
    releases: Release[];
    variables: Record<string, string>;
    domains: Domain[];
    members: EnvironmentMember[];
    can_manage_members: boolean;
    deployment: {
        rollout?: string;
        desired?: number;
        ready_replicas?: number;
        updated_replicas?: number;
        unavailable_replicas?: number;
    };
    resources: string[];
    spec: Record<string, any>;
    schedule_wake_times: string[];
    schedule_next_wake_at: string | null;
    commands: Command[];
    canary_ready: number;
    canary_analysis: {
        verdict: string;
        reason: string;
        canary: { requests: number; errors_5xx: number; error_rate: number };
        baseline: { requests: number; errors_5xx: number; error_rate: number };
    } | null;
    health: { uptime_percent: number | null; samples: unknown[] };
    certificates: {
        hostname: string;
        issuer: string | null;
        expires_at: string | null;
        days_remaining: number | null;
        state: string;
    }[];
    reverb: {
        enabled: boolean;
        name?: string;
        hosts?: string[];
        replicas?: number;
        ready_replicas?: number;
        allowed_origins?: string[];
        url?: string | null;
    };
    deploy_hook: { enabled: boolean; url?: string | null; created_at?: string };
    failed_jobs: {
        available: boolean;
        total: number;
        error?: string;
        jobs: {
            id: number;
            uuid?: string;
            connection?: string;
            queue?: string;
            exception?: string;
            failed_at?: string;
        }[];
    };
    activity: AuditEntry[];
    doctor: {
        status: 'ok' | 'warnings' | 'blockers';
        counts: { blockers: number; warnings: number; info: number };
        checks: { id: string; severity: 'blocker' | 'warning' | 'info'; message: string }[];
        runtime: {
            runtime: string;
            php_version: string | null;
            go_version: string | null;
            server: string | null;
            octane_workers: number | null;
            octane_workers_source: string | null;
            schedule_command: string;
            queue_command: string;
            deploy_command: string | null;
            health_path: string;
            health_initial_delay_seconds: number | null;
            health_period_seconds: number | null;
            worker_sizing: string;
        };
    };
    pending: { env?: Record<string, string | null>; hosts?: string[] };
    can_reveal: boolean;
    revealed: boolean;
    registry: string | null;
    csrf_token: string;
}) {
    const pendingEnv = pending?.env ?? {};
    const secretInSpec = doctor.checks.some((check) => check.id === 'secret_in_spec');
    const pendingSecrets = new Set(
        Object.keys(((pending as { secrets?: Record<string, boolean> })?.secrets) ?? {}),
    );
    const pendingHosts = pending?.hosts ?? [];
    const pendingCount = Object.values(pending ?? {}).reduce(
        (total, section) =>
            total +
            (section && typeof section === 'object' && !Array.isArray(section)
                ? Object.keys(section).length
                : 1),
        0,
    );
    const pendingDetails = Object.entries(pending ?? {}).flatMap(([section, value]) => {
        if ((section === 'env' || section === 'secrets') && value && typeof value === 'object') {
            return Object.keys(value).map((key) => (section === 'secrets' ? `${key} (secret)` : key));
        }
        if (section === 'hosts') {
            return ['domains'];
        }
        return [section];
    });
    const effective = { ...variables };
    for (const [key, value] of Object.entries(pendingEnv)) {
        if (value === null) {
            delete effective[key];
        } else {
            effective[key] = value;
        }
    }

    return (
        <Page>
            <div className="ui-crumbs">
                <Link className="ui-link" href="/">
                    Applications
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">{environment.slug}</span>
            </div>

            <PageHeader
                eyebrow="Environment"
                title={environment.name}
                subtitle={
                    <>
                        <span className="ui-mono">{environment.slug}</span> ·{' '}
                        <span className="ui-mono">{environment.branch}</span> · {environment.status}
                        {health.uptime_percent !== null
                            ? ` · ${health.uptime_percent.toFixed(1)}% uptime (24h)`
                            : ''}
                    </>
                }
                actions={
                    <>
                        <Link
                            href={`/environments/${environment.slug}/metrics`}
                            className="ui-btn ui-btn-secondary"
                        >
                            Metrics and pods
                        </Link>
                        <Link
                            href={`/environments/${environment.slug}/deployments`}
                            className="ui-btn ui-btn-secondary"
                        >
                            Deployments
                        </Link>
                        <Link
                            href={`/environments/${environment.slug}/logs`}
                            className="ui-btn ui-btn-secondary"
                        >
                            Logs
                        </Link>
                        <Link
                            href={`/environments/${environment.slug}/events`}
                            className="ui-btn ui-btn-secondary"
                        >
                            Events
                        </Link>
                        <a
                            href={`/environments/${environment.slug}/health-history/export?hours=24`}
                            className="ui-btn ui-btn-secondary"
                        >
                            <Icon name="download" />
                            Download health CSV
                        </a>
                    </>
                }
            >
                <div className="flex flex-wrap items-center gap-2">
                    <StatusBadge status={environment.status} />
                    {spec.paused ? <Badge tone="warning">paused</Badge> : null}
                    {spec.deployLocked ? <Badge tone="warning">deploys locked</Badge> : null}
                </div>
                <p className="text-[11.5px] text-[var(--ink-muted)]">
                    Rollout {deployment.rollout ?? 'unknown'} · ready{' '}
                    {deployment.ready_replicas ?? 0}/{deployment.desired ?? 0} · updated{' '}
                    {deployment.updated_replicas ?? 0}
                    {deployment.unavailable_replicas
                        ? ` · unavailable ${deployment.unavailable_replicas}`
                        : ''}
                    {spec.paused ? ' · paused' : ''}
                    {spec.deployLocked ? ' · deploys locked' : ''}
                </p>
            </PageHeader>

            <div className="flex flex-col gap-5">
                <Panel>
                    <form method="post" action={`/environments/${environment.slug}/deploy`}>
                        <input type="hidden" name="_token" value={csrf_token} />
                        <PanelHeader
                            title="Deploy"
                            description="Deploy a prebuilt image or a specific commit into this environment."
                        />
                        <div className="ui-panel-body">
                            <div className="ui-form-grid">
                                <Field label="Prebuilt image" hint="Optional">
                                    <Input
                                        type="text"
                                        name="image"
                                        placeholder="registry/app:tag"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="Commit (optional)" hint="7-40 hex SHA">
                                    <Input
                                        type="text"
                                        name="commit"
                                        placeholder="7-40 hex SHA"
                                        className="ui-input-mono"
                                    />
                                </Field>
                            </div>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">
                                Deploys use the environment branch and current staged changes.
                            </span>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Deploy
                            </button>
                        </div>
                    </form>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Canary"
                        description="Route a share of traffic to a candidate image and assess its health before promoting."
                    />
                    <div className="ui-panel-body">
                        {spec.canaryImage ? (
                            <Alert tone="warning">
                                <p>
                                    Candidate <span className="ui-mono">{spec.canaryImage}</span> ·{' '}
                                    {canary_ready}/{spec.canaryReplicas ?? 1} ready ·{' '}
                                    {spec.canaryWeight ?? 0}% weighted
                                </p>
                                <p className="mt-1">
                                    Reach it with <code className="ui-mono">x-stratus-canary: 1</code>{' '}
                                    or the <code className="ui-mono">stratus-canary=1</code> cookie.
                                </p>
                                {spec.canaryAutoPromote ? (
                                    <p className="mt-1">
                                        Auto-promote is on: a healthy canary is promoted after enough
                                        traffic.
                                    </p>
                                ) : null}
                                {canary_analysis ? (
                                    <p className="mt-2">
                                        Health:{' '}
                                        <span className="font-medium">
                                            {canary_analysis.verdict.replaceAll('_', ' ')}
                                        </span>{' '}
                                        ({canary_analysis.reason}) — {canary_analysis.canary.requests}{' '}
                                        canary requests,{' '}
                                        {(canary_analysis.canary.error_rate * 100).toFixed(1)}% 5xx vs{' '}
                                        {(canary_analysis.baseline.error_rate * 100).toFixed(1)}%
                                        baseline over {canary_analysis.baseline.requests} requests.
                                    </p>
                                ) : null}
                                <div className="ui-actions mt-3">
                                    <form
                                        method="post"
                                        action={`/environments/${environment.slug}/canary/promote`}
                                    >
                                        <input type="hidden" name="_token" value={csrf_token} />
                                        <button
                                            type="submit"
                                            className="ui-btn ui-btn-success ui-btn-sm"
                                        >
                                            Promote
                                        </button>
                                    </form>
                                    <form
                                        method="post"
                                        action={`/environments/${environment.slug}/canary/abort`}
                                    >
                                        <input type="hidden" name="_token" value={csrf_token} />
                                        <button
                                            type="submit"
                                            className="ui-btn ui-btn-danger ui-btn-sm"
                                        >
                                            Abort
                                        </button>
                                    </form>
                                </div>
                            </Alert>
                        ) : (
                            <form
                                method="post"
                                action={`/environments/${environment.slug}/canary/start`}
                                className="flex flex-wrap items-end gap-3"
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <Field
                                    label="Candidate image"
                                    className="min-w-[220px] flex-1"
                                >
                                    <Input
                                        type="text"
                                        name="image"
                                        required
                                        placeholder="registry/siren:next"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="Replicas" className="w-24">
                                    <Input
                                        type="number"
                                        name="replicas"
                                        min={1}
                                        max={5}
                                        defaultValue={1}
                                    />
                                </Field>
                                <Field label="Weight %" className="w-24">
                                    <Input
                                        type="number"
                                        name="weight"
                                        min={0}
                                        max={100}
                                        defaultValue={0}
                                    />
                                </Field>
                                <label className="ui-checkbox-row pb-2">
                                    <input type="checkbox" name="auto_promote" value="true" />
                                    <span>Auto-promote when healthy</span>
                                </label>
                                <button type="submit" className="ui-btn ui-btn-primary">
                                    Start canary
                                </button>
                            </form>
                        )}
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Maintenance"
                        description="Serve a maintenance page from the gateway while this environment is unavailable."
                    />
                    <div className="ui-panel-body">
                        {spec.maintenance ? (
                            <Alert tone="danger">
                                <p>
                                    {`Maintenance mode is on. The gateway serves a 503 page${
                                        spec.maintenanceMessage
                                            ? `: “${spec.maintenanceMessage}”`
                                            : '.'
                                    }`}
                                </p>
                                <form
                                    method="post"
                                    action={`/environments/${environment.slug}/maintenance/disable`}
                                    className="mt-3"
                                >
                                    <input type="hidden" name="_token" value={csrf_token} />
                                    <button type="submit" className="ui-btn ui-btn-success">
                                        Disable maintenance
                                    </button>
                                </form>
                            </Alert>
                        ) : (
                            <form
                                method="post"
                                action={`/environments/${environment.slug}/maintenance/enable`}
                                className="flex flex-wrap items-end gap-3"
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <Field
                                    label="Message (optional)"
                                    className="min-w-[240px] flex-1"
                                >
                                    <Input
                                        type="text"
                                        name="message"
                                        placeholder="Back at 18:00 UTC"
                                    />
                                </Field>
                                <button type="submit" className="ui-btn ui-btn-secondary">
                                    Enable maintenance
                                </button>
                            </form>
                        )}
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Commands"
                        description="Run a one-off shell command in this environment's image with its variables and secrets."
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        <form
                            method="post"
                            action={`/environments/${environment.slug}/commands`}
                            className="flex flex-wrap items-end gap-3"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <Field label="Command" className="min-w-[240px] flex-1">
                                <Input
                                    type="text"
                                    name="command"
                                    required
                                    placeholder="./app migrate --force"
                                    className="ui-input-mono"
                                />
                            </Field>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Run
                            </button>
                        </form>

                        <form
                            method="post"
                            action={`/environments/${environment.slug}/schedule`}
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <button type="submit" className="ui-btn ui-btn-secondary">
                                List scheduled tasks
                            </button>
                        </form>

                        {commands.length === 0 ? (
                            <EmptyState
                                title="No commands yet"
                                description="One-off commands you run appear here with logs and status."
                            />
                        ) : (
                            <div className="ui-table-wrap">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>Command</th>
                                            <th>Status</th>
                                            <th>Started</th>
                                            <th className="text-right">Logs</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {commands.slice(0, 10).map((command) => (
                                            <tr key={command.name}>
                                                <td className="ui-mono">
                                                    {command.command ?? command.name}
                                                </td>
                                                <td>
                                                    <StatusBadge status={command.status} />
                                                </td>
                                                <td className="ui-mono text-[var(--ink-muted)]">
                                                    {command.started_at ?? '-'}
                                                </td>
                                                <td className="text-right">
                                                    <Link
                                                        href={`/environments/${environment.slug}/commands/${command.name}/logs`}
                                                        className="ui-btn ui-btn-secondary ui-btn-sm"
                                                    >
                                                        Logs
                                                    </Link>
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
                        title="Failed jobs"
                        description={`${failed_jobs.total} failed in the queue · newest ${failed_jobs.jobs.length} shown`}
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        {failed_jobs.total > 0 ? (
                            <div className="grid gap-3 md:grid-cols-2">
                                <form
                                    method="post"
                                    action={`/environments/${environment.slug}/failed-jobs/retry-all`}
                                    className="flex flex-wrap items-end gap-3 rounded-lg border border-white/8 p-3"
                                    onSubmit={(event) => {
                                        if (!window.confirm('Retry the oldest failed jobs?')) {
                                            event.preventDefault();
                                        }
                                    }}
                                >
                                    <input type="hidden" name="_token" value={csrf_token} />
                                    <Field label="Limit" className="w-24">
                                        <Input
                                            type="number"
                                            name="limit"
                                            min={1}
                                            max={200}
                                            defaultValue={50}
                                        />
                                    </Field>
                                    <label className="ui-checkbox-row pb-2">
                                        <input
                                            type="checkbox"
                                            name="confirm"
                                            value="true"
                                            required
                                        />
                                        <span>Confirm</span>
                                    </label>
                                    <button
                                        type="submit"
                                        className="ui-btn ui-btn-secondary"
                                    >
                                        Retry all
                                    </button>
                                </form>
                                <form
                                    method="post"
                                    action={`/environments/${environment.slug}/failed-jobs/purge`}
                                    className="flex flex-wrap items-end gap-3 rounded-lg border border-white/8 p-3"
                                    onSubmit={(event) => {
                                        if (
                                            !window.confirm(
                                                'Delete the oldest failed jobs without retrying?',
                                            )
                                        ) {
                                            event.preventDefault();
                                        }
                                    }}
                                >
                                    <input type="hidden" name="_token" value={csrf_token} />
                                    <Field label="Limit" className="w-24">
                                        <Input
                                            type="number"
                                            name="limit"
                                            min={1}
                                            max={200}
                                            defaultValue={50}
                                        />
                                    </Field>
                                    <label className="ui-checkbox-row pb-2">
                                        <input
                                            type="checkbox"
                                            name="confirm"
                                            value="true"
                                            required
                                        />
                                        <span>Confirm</span>
                                    </label>
                                    <button type="submit" className="ui-btn ui-btn-danger">
                                        Purge
                                    </button>
                                </form>
                            </div>
                        ) : null}

                        {!failed_jobs.available ? (
                            <p className="text-xs text-[var(--ink-muted)]">
                                {failed_jobs.error ??
                                    'No failed_jobs table in the environment database.'}
                            </p>
                        ) : failed_jobs.jobs.length === 0 ? (
                            <p className="text-xs text-[var(--ink-muted)]">No failed jobs.</p>
                        ) : (
                            <ul className="flex flex-col gap-3">
                                {failed_jobs.jobs.map((job) => (
                                    <li
                                        key={job.id}
                                        className="rounded-lg border border-white/8 bg-white/[0.015] p-3 text-sm"
                                    >
                                        <div className="flex flex-wrap justify-between gap-3">
                                            <span className="ui-mono">
                                                #{job.id} · {job.queue ?? 'default'} ·{' '}
                                                {job.connection ?? 'redis'}
                                            </span>
                                            <span className="ui-mono text-[var(--ink-muted)]">
                                                {job.failed_at ?? '-'}
                                            </span>
                                        </div>
                                        <pre className="mt-2 max-h-32 overflow-auto whitespace-pre-wrap text-[#ffb1b1]">
                                            {job.exception}
                                        </pre>
                                        <div className="mt-2 flex items-center gap-2">
                                            <form
                                                method="post"
                                                action={`/environments/${environment.slug}/failed-jobs/${job.id}/retry`}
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
                                                    Retry
                                                </button>
                                            </form>
                                            <form
                                                method="post"
                                                action={`/environments/${environment.slug}/failed-jobs/${job.id}/forget`}
                                                onSubmit={(event) => {
                                                    if (
                                                        !window.confirm(
                                                            `Forget failed job #${job.id}? Its payload will be lost.`,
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
                                                <input
                                                    type="hidden"
                                                    name="confirm"
                                                    value="true"
                                                />
                                                <button
                                                    type="submit"
                                                    className="ui-btn ui-btn-danger ui-btn-sm"
                                                >
                                                    Forget
                                                </button>
                                            </form>
                                        </div>
                                    </li>
                                ))}
                            </ul>
                        )}
                    </div>
                </Panel>

                <Panel>
                    <form
                        method="post"
                        action={`/environments/${environment.slug}/update`}
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <PanelHeader
                            title="Instance sizing"
                            description={
                                <>
                                    Kubernetes quantities, e.g. CPU{' '}
                                    <code className="ui-mono">250m</code> or{' '}
                                    <code className="ui-mono">1</code>, memory{' '}
                                    <code className="ui-mono">256Mi</code>. Clear a field to remove it.
                                </>
                            }
                        />
                        <div className="ui-panel-body">
                            <div className="ui-form-grid">
                                <Field label="CPU request">
                                    <Input
                                        type="text"
                                        name="cpu_request"
                                        defaultValue={spec.cpuRequest ?? ''}
                                        placeholder="250m"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="CPU limit">
                                    <Input
                                        type="text"
                                        name="cpu_limit"
                                        defaultValue={spec.cpuLimit ?? ''}
                                        placeholder="1"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="Memory request">
                                    <Input
                                        type="text"
                                        name="memory_request"
                                        defaultValue={spec.memoryRequest ?? ''}
                                        placeholder="256Mi"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="Memory limit">
                                    <Input
                                        type="text"
                                        name="memory_limit"
                                        defaultValue={spec.memoryLimit ?? ''}
                                        placeholder="512Mi"
                                        className="ui-input-mono"
                                    />
                                </Field>
                            </div>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">
                                Sizing changes apply to new pods on the next rollout.
                            </span>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Save sizing
                            </button>
                        </div>
                    </form>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Scaling and scheduler"
                        description="Replicas, scale-to-zero, edge policies, schedules, and request limits."
                    />
                    <div className="ui-panel-body flex flex-col gap-5">
                        <div className="text-xs text-[var(--ink-muted)]">
                            <p>
                                Captured scheduled wakes ({schedule_wake_times.length}):{' '}
                                {schedule_wake_times.length === 0 ? (
                                    'none'
                                ) : (
                                    <span className="ui-mono">
                                        {schedule_wake_times.join(', ')}
                                    </span>
                                )}
                            </p>
                            {schedule_next_wake_at ? (
                                <p className="mt-1">
                                    Next scheduled wake (UTC):{' '}
                                    <span className="ui-mono">{schedule_next_wake_at}</span>
                                </p>
                            ) : null}
                        </div>

                        <form
                            method="post"
                            action={`/environments/${environment.slug}/update`}
                            className="flex flex-col gap-4"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <div className="ui-form-grid">
                                <Field label="Replicas">
                                    <Input
                                        type="number"
                                        name="replicas"
                                        min={0}
                                        defaultValue={1}
                                    />
                                </Field>
                                <Field label="Scale to zero">
                                    <Select name="scale_to_zero">
                                        <option value="">unchanged</option>
                                        <option value="true">enabled</option>
                                        <option value="false">disabled</option>
                                    </Select>
                                </Field>
                                <Field label="Sleep after (seconds)">
                                    <Input
                                        type="number"
                                        name="sleep_timeout_seconds"
                                        min={1}
                                        placeholder="300"
                                    />
                                </Field>
                                <Field label="Require deploy approval">
                                    <Select name="require_approval">
                                        <option value="">unchanged</option>
                                        <option value="true">enabled</option>
                                        <option value="false">disabled</option>
                                    </Select>
                                </Field>
                                <Field label="Security headers">
                                    <Select name="security_headers">
                                        <option value="">unchanged</option>
                                        <option value="true">enabled</option>
                                        <option value="false">disabled</option>
                                    </Select>
                                </Field>
                                <Field label="Force HTTPS">
                                    <Select name="force_https">
                                        <option value="">unchanged</option>
                                        <option value="true">enabled</option>
                                        <option value="false">disabled</option>
                                    </Select>
                                </Field>
                                <Field
                                    label="Rate limit (req/s)"
                                    help="Only tightens the gateway global ceiling; raising it above gateway.rateLimit has no effect."
                                >
                                    <Input
                                        type="number"
                                        name="rate_limit_per_second"
                                        min={0}
                                        defaultValue={spec.rateLimitPerSecond ?? 0}
                                    />
                                </Field>
                                <Field
                                    label="Rate burst"
                                    help="Only tightens the gateway global burst ceiling."
                                >
                                    <Input
                                        type="number"
                                        name="rate_limit_burst"
                                        min={0}
                                        defaultValue={spec.rateLimitBurst ?? 0}
                                    />
                                </Field>
                                <Field label="Scheduler">
                                    <Select name="scheduler">
                                        <option value="">unchanged</option>
                                        <option value="true">enabled</option>
                                        <option value="false">disabled</option>
                                    </Select>
                                </Field>
                                <Field
                                    label="Deploy command (one-shot before traffic switches)"
                                    className="ui-field-span"
                                >
                                    <Input
                                        type="text"
                                        name="deploy_command"
                                        placeholder="./siren migrate --force"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field
                                    label="Post-deploy command (one-shot after the new image is live)"
                                    className="ui-field-span"
                                >
                                    <Input
                                        type="text"
                                        name="post_deploy_command"
                                        defaultValue={spec.postDeployCommand ?? ''}
                                        placeholder="./siren cache:clear"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="Awake from (UTC HH:MM)">
                                    <Input
                                        type="text"
                                        name="awake_start_utc"
                                        placeholder="08:00"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="Awake until (UTC HH:MM)">
                                    <Input
                                        type="text"
                                        name="awake_end_utc"
                                        placeholder="18:00"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="Scheduled replicas (UTC window)">
                                    <Input
                                        type="number"
                                        name="scheduled_replicas"
                                        min={0}
                                        defaultValue={spec.scheduledReplicas ?? ''}
                                        placeholder="e.g. 3 (0 clears)"
                                    />
                                </Field>
                                <Field label="Schedule from (UTC HH:MM)">
                                    <Input
                                        type="text"
                                        name="schedule_start_utc"
                                        defaultValue={spec.scheduleStartUtc ?? ''}
                                        placeholder="08:00"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="Schedule until (UTC HH:MM)">
                                    <Input
                                        type="text"
                                        name="schedule_end_utc"
                                        defaultValue={spec.scheduleEndUtc ?? ''}
                                        placeholder="18:00"
                                        className="ui-input-mono"
                                    />
                                </Field>
                            </div>
                            <div className="ui-form-footer">
                                <span className="ui-help">
                                    Empty fields leave the current value unchanged.
                                </span>
                                <button type="submit" className="ui-btn ui-btn-primary">
                                    Save
                                </button>
                            </div>
                        </form>

                        <div className="flex flex-col gap-4 border-t border-white/8 pt-5">
                            <form
                                method="post"
                                action={`/environments/${environment.slug}/scheduler/run`}
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="ui-btn ui-btn-secondary">
                                    Run scheduler now
                                </button>
                            </form>

                            <form
                                method="post"
                                action={`/environments/${environment.slug}/cidrs`}
                                className="flex flex-col gap-3"
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <Field label="Allowed CIDRs (comma separated; blank allows everyone)">
                                    <Input
                                        type="text"
                                        name="allowed_cidrs"
                                        defaultValue={(spec.allowedCidrs ?? []).join(', ')}
                                        placeholder="203.0.113.0/24, 10.0.0.0/8"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <div className="ui-actions">
                                    <button type="submit" className="ui-btn ui-btn-primary">
                                        Save allowlist
                                    </button>
                                </div>
                            </form>

                            <form
                                method="post"
                                action={`/environments/${environment.slug}/blocked-paths`}
                                className="flex flex-col gap-3"
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <Field label="Edge-blocked path prefixes (comma-separated)">
                                    <Input
                                        name="blocked_paths"
                                        defaultValue={(spec.blockedPaths ?? []).join(', ')}
                                        placeholder="/admin, /.env"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <div className="ui-actions">
                                    <button type="submit" className="ui-btn ui-btn-primary">
                                        Save blocked paths
                                    </button>
                                </div>
                            </form>

                            <form
                                method="post"
                                action={`/environments/${environment.slug}`}
                                className="flex flex-wrap items-end gap-3"
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <Field label="Max request body bytes (0 clears)" className="w-64">
                                    <Input
                                        type="number"
                                        name="max_body_bytes"
                                        min={0}
                                        defaultValue={spec.maxBodyBytes ?? 0}
                                    />
                                </Field>
                                <button type="submit" className="ui-btn ui-btn-primary">
                                    Save limit
                                </button>
                            </form>
                        </div>
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Domains"
                        description="Point a CNAME (or A record) at the gateway, then use Verify DNS to mark the domain verified."
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        {pendingHosts.length > 0 && (
                            <Alert tone="warning">
                                Domain changes apply on the next deploy ({pendingHosts.length} host
                                {pendingHosts.length === 1 ? '' : 's'} staged).
                            </Alert>
                        )}

                        <form
                            method="post"
                            action={`/environments/${environment.slug}/domains`}
                            className="flex flex-wrap items-end gap-3"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <Field label="Hostname" className="min-w-[220px] flex-1">
                                <Input
                                    type="text"
                                    name="hostname"
                                    placeholder="app.example.com"
                                    className="ui-input-mono"
                                />
                            </Field>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Add domain
                            </button>
                        </form>

                        {domains.length === 0 ? (
                            <p className="text-xs text-[var(--ink-muted)]">No custom domains yet.</p>
                        ) : (
                            <div className="ui-list">
                                {domains.map((domain, index) => {
                                    const certificate = certificates[index];
                                    return (
                                        <div key={domain.id} className="ui-list-row">
                                            <div className="min-w-0">
                                                <div className="flex flex-wrap items-center gap-2">
                                                    <span className="ui-mono text-[var(--ink)]">
                                                        {domain.hostname}
                                                    </span>
                                                    <Badge>{domain.status}</Badge>
                                                    {certificate ? (
                                                        certificate.state === 'missing' ? (
                                                            <Badge>no certificate</Badge>
                                                        ) : (
                                                            <Badge
                                                                tone={
                                                                    certificate.state === 'expired'
                                                                        ? 'danger'
                                                                        : certificate.state === 'due'
                                                                          ? 'warning'
                                                                          : 'neutral'
                                                                }
                                                            >
                                                                {certificate.issuer} ·{' '}
                                                                {certificate.days_remaining} days ·{' '}
                                                                {certificate.state}
                                                            </Badge>
                                                        )
                                                    ) : null}
                                                </div>
                                                {domain.updated_at ? (
                                                    <p className="mt-1 text-[11px] text-[var(--ink-muted)]">
                                                        checked {domain.updated_at}
                                                    </p>
                                                ) : null}
                                            </div>
                                            <div className="flex flex-none flex-wrap items-center justify-end gap-2">
                                                <form
                                                    method="post"
                                                    action={`/domains/${domain.hostname}/verify`}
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
                                                        Verify DNS
                                                    </button>
                                                </form>
                                                <form
                                                    method="post"
                                                    action={`/domains/${domain.hostname}/certificate`}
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
                                                        Issue certificate
                                                    </button>
                                                </form>
                                                <form
                                                    method="post"
                                                    action={`/domains/${domain.hostname}/delete`}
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
                                            </div>
                                        </div>
                                    );
                                })}
                            </div>
                        )}
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Linked resources"
                        description={
                            <>
                                Databases, caches, queues, and buckets whose{' '}
                                <span className="ui-mono">-env</span> Secrets should be injected into
                                this environment.
                            </>
                        }
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        {resources.length > 0 ? (
                            <div className="flex flex-wrap items-center gap-2">
                                {resources.map((resource) => (
                                    <Badge key={resource} mono>
                                        {resource}
                                    </Badge>
                                ))}
                            </div>
                        ) : (
                            <p className="text-xs text-[var(--ink-muted)]">No linked resources.</p>
                        )}

                        <form
                            method="post"
                            action={`/environments/${environment.slug}/resources`}
                            className="flex flex-wrap items-end gap-3"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <Field
                                label="Resource names (comma-separated)"
                                className="min-w-[240px] flex-1"
                            >
                                <Input
                                    name="resources"
                                    defaultValue={resources.join(', ')}
                                    placeholder="siren-db, siren-cache"
                                    className="ui-input-mono"
                                />
                            </Field>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Save resources
                            </button>
                        </form>
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Managed Reverb"
                        description={
                            <>
                                A per-environment WebSocket server for Laravel Reverb broadcasting.
                                Enabling creates the <span className="ui-mono">Reverb</span> resource,
                                routes its host through the gateway, and injects the{' '}
                                <span className="ui-mono">REVERB_*</span> variables into this
                                environment.
                            </>
                        }
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        <p className="text-xs text-[var(--ink-muted)]">
                            {reverb.enabled ? (
                                <span>
                                    <span className="ui-mono">{reverb.name}</span> ·{' '}
                                    {(reverb.hosts ?? []).join(', ') || 'no host'} ·{' '}
                                    {reverb.ready_replicas ?? 0}/{reverb.replicas ?? 0} ready
                                </span>
                            ) : (
                                'Reverb is not enabled.'
                            )}
                        </p>

                        <form
                            method="post"
                            action={`/environments/${environment.slug}/reverb`}
                            className="flex flex-wrap items-end gap-3"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <input
                                type="hidden"
                                name="action"
                                value={reverb.enabled ? 'disable' : 'enable'}
                            />
                            {!reverb.enabled && (
                                <>
                                    <Field
                                        label="WebSocket host"
                                        className="min-w-[200px] flex-1"
                                    >
                                        <Input
                                            name="host"
                                            placeholder="ws.siren.local"
                                            className="ui-input-mono"
                                        />
                                    </Field>
                                    <Field label="Replicas" className="w-24">
                                        <Input
                                            name="replicas"
                                            type="number"
                                            min={1}
                                            max={10}
                                            defaultValue={1}
                                            className="ui-input-mono"
                                        />
                                    </Field>
                                    <Field
                                        label="Allowed origins (optional)"
                                        className="min-w-[240px] flex-1"
                                    >
                                        <Input
                                            name="allowed_origins"
                                            placeholder="https://app.example.com"
                                            className="ui-input-mono"
                                        />
                                    </Field>
                                </>
                            )}
                            <button type="submit" className="ui-btn ui-btn-secondary">
                                {reverb.enabled ? 'Disable Reverb' : 'Enable Reverb'}
                            </button>
                        </form>
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Runtime"
                        description="Effective runtime, server mode, worker sizing, and default commands for this environment."
                    />
                    <div className="ui-panel-body">
                        <dl className="ui-kv">
                            <dt>Runtime</dt>
                            <dd className="ui-mono">{doctor.runtime.runtime}</dd>
                            {doctor.runtime.php_version ? (
                                <>
                                    <dt>PHP version</dt>
                                    <dd className="ui-mono">{doctor.runtime.php_version}</dd>
                                </>
                            ) : null}
                            {doctor.runtime.go_version ? (
                                <>
                                    <dt>Go version</dt>
                                    <dd className="ui-mono">{doctor.runtime.go_version}</dd>
                                </>
                            ) : null}
                            {doctor.runtime.server ? (
                                <>
                                    <dt>Server mode</dt>
                                    <dd className="ui-mono">
                                        {doctor.runtime.server}
                                        {doctor.runtime.octane_workers !== null
                                            ? ` · ${doctor.runtime.octane_workers} workers (${doctor.runtime.octane_workers_source ?? 'derived'})`
                                            : ''}
                                    </dd>
                                </>
                            ) : null}
                            <dt>Schedule command</dt>
                            <dd className="ui-mono">{doctor.runtime.schedule_command}</dd>
                            <dt>Queue default</dt>
                            <dd className="ui-mono">{doctor.runtime.queue_command}</dd>
                            <dt>Deploy command</dt>
                            <dd className="ui-mono">
                                {doctor.runtime.deploy_command ?? 'none'}
                            </dd>
                            <dt>Health probe</dt>
                            <dd className="ui-mono">
                                {doctor.runtime.health_path}
                                {doctor.runtime.health_initial_delay_seconds !== null
                                    ? ` · delay ${doctor.runtime.health_initial_delay_seconds}s / period ${doctor.runtime.health_period_seconds ?? 0}s`
                                    : ''}
                            </dd>
                        </dl>
                        <p className="ui-help mt-3">{doctor.runtime.worker_sizing}</p>
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Doctor"
                        description="Configuration checks from the application runtime's doctor rules."
                        actions={
                            <Badge
                                tone={
                                    doctor.status === 'blockers'
                                        ? 'danger'
                                        : doctor.status === 'warnings'
                                          ? 'warning'
                                          : 'success'
                                }
                                dot
                            >
                                {doctor.counts.blockers} blockers · {doctor.counts.warnings} warnings
                            </Badge>
                        }
                    />
                    <div className="ui-panel-body">
                        <ul className="flex flex-col gap-2">
                            {doctor.checks.map((check) => (
                                <li key={check.id} className="flex items-start gap-3 text-xs">
                                    <Badge
                                        tone={
                                            check.severity === 'blocker'
                                                ? 'danger'
                                                : check.severity === 'warning'
                                                  ? 'warning'
                                                  : 'neutral'
                                        }
                                        className="w-16 shrink-0 justify-center uppercase"
                                    >
                                        {check.severity}
                                    </Badge>
                                    <span>
                                        <span className="ui-mono text-[var(--ink-muted)]">
                                            {check.id}
                                        </span>{' '}
                                        — {check.message}
                                    </span>
                                </li>
                            ))}
                        </ul>
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Gateway cache"
                        description={
                            <>
                                Clear cached public responses for this environment's hosts. Deploys
                                purge them automatically. Set a tag to clear only the responses your
                                app marked with{' '}
                                <code className="ui-mono text-xs">Cache-Tag</code>.
                            </>
                        }
                    />
                    <div className="ui-panel-body">
                        <form
                            method="post"
                            action={`/environments/${environment.slug}/purge-cache`}
                            className="flex flex-wrap items-end gap-3"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <Field label="Cache tag" className="min-w-[200px] flex-1">
                                <Input
                                    type="text"
                                    name="tag"
                                    placeholder="optional, e.g. sitemap"
                                    className="ui-input-mono"
                                />
                            </Field>
                            <Field label="or path" className="min-w-[240px] flex-1">
                                <Input
                                    type="text"
                                    name="path"
                                    placeholder="optional, e.g. /blog?page=2"
                                    className="ui-input-mono"
                                />
                            </Field>
                            <button type="submit" className="ui-btn ui-btn-secondary">
                                Purge cache
                            </button>
                        </form>
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Deploy hook"
                        description="A public URL that starts a deployment from CI. Treat it as a secret; rotate it if it leaks."
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        {deploy_hook.enabled ? (
                            <Input
                                readOnly
                                value={deploy_hook.url ?? ''}
                                className="ui-input-mono"
                            />
                        ) : (
                            <p className="text-xs text-[var(--ink-muted)]">No deploy hook.</p>
                        )}
                        <div className="ui-actions">
                            <form
                                method="post"
                                action={`/environments/${environment.slug}/deploy-hook`}
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <input
                                    type="hidden"
                                    name="action"
                                    value={deploy_hook.enabled ? 'revoke' : 'rotate'}
                                />
                                <button
                                    type="submit"
                                    className={
                                        deploy_hook.enabled
                                            ? 'ui-btn ui-btn-danger'
                                            : 'ui-btn ui-btn-secondary'
                                    }
                                >
                                    {deploy_hook.enabled ? 'Revoke hook' : 'Create hook'}
                                </button>
                            </form>
                            {deploy_hook.enabled ? (
                                <form
                                    method="post"
                                    action={`/environments/${environment.slug}/deploy-hook`}
                                >
                                    <input type="hidden" name="_token" value={csrf_token} />
                                    <input type="hidden" name="action" value="rotate" />
                                    <button type="submit" className="ui-btn ui-btn-secondary">
                                        Rotate token
                                    </button>
                                </form>
                            ) : null}
                        </div>
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Environment access"
                        description="Optional grants for this environment. A grant lets a user work here even when the application access list would deny them; application roles still apply as the baseline."
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        {can_manage_members ? (
                            <>
                                {members.length === 0 ? (
                                    <p className="text-xs text-[var(--ink-muted)]">
                                        No environment grants.
                                    </p>
                                ) : (
                                    <div className="ui-list">
                                        {members.map((member) => (
                                            <div key={member.id} className="ui-list-row">
                                                <div className="flex min-w-0 items-center gap-3">
                                                    <Avatar
                                                        label={
                                                            member.user?.name ??
                                                            `user ${member.user_id}`
                                                        }
                                                    />
                                                    <div className="min-w-0">
                                                        <p className="text-[13px] font-[530] text-[var(--ink)]">
                                                            {member.user?.name ??
                                                                `user ${member.user_id}`}
                                                        </p>
                                                        <p className="ui-mono text-[var(--ink-muted)]">
                                                            {member.user?.email}
                                                        </p>
                                                    </div>
                                                    <Badge>{member.role}</Badge>
                                                </div>
                                                <form
                                                    method="post"
                                                    action={`/environments/${environment.slug}/members/${member.id}/delete`}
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
                                            </div>
                                        ))}
                                    </div>
                                )}
                                <form
                                    method="post"
                                    action={`/environments/${environment.slug}/members`}
                                    className="flex flex-wrap items-end gap-3 border-t border-white/8 pt-4"
                                >
                                    <input type="hidden" name="_token" value={csrf_token} />
                                    <Field
                                        label="User (email or id)"
                                        className="min-w-[220px] flex-1"
                                    >
                                        <Input
                                            type="text"
                                            name="user"
                                            placeholder="bob@example.test"
                                        />
                                    </Field>
                                    <Field label="Role" className="w-40">
                                        <Select name="role">
                                            <option value="viewer">viewer</option>
                                            <option value="developer">developer</option>
                                            <option value="admin">admin</option>
                                        </Select>
                                    </Field>
                                    <button type="submit" className="ui-btn ui-btn-primary">
                                        Save grant
                                    </button>
                                </form>
                            </>
                        ) : (
                            <p className="text-xs text-[var(--ink-muted)]">
                                Only application or environment admins can change grants.
                            </p>
                        )}
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Releases"
                        description="Roll this environment back to a previously deployed image."
                    />
                    <div className="ui-panel-body">
                        {releases.length === 0 ? (
                            <p className="text-xs text-[var(--ink-muted)]">No releases yet.</p>
                        ) : (
                            <div className="ui-list">
                                {releases.map((release) => (
                                    <div key={release.id} className="ui-list-row">
                                        <div className="min-w-0">
                                            <p className="text-[13px] font-[540] text-[var(--ink)]">
                                                #{release.id}
                                            </p>
                                            <p className="ui-mono mt-0.5 text-[var(--ink-muted)]">
                                                {release.image ?? '—'} · {release.created_at}
                                            </p>
                                        </div>
                                        <form
                                            method="post"
                                            action={`/environments/${environment.slug}/rollback`}
                                            onSubmit={(event) => {
                                                if (
                                                    !window.confirm(
                                                        `Roll ${environment.name} back to #${release.id}?`,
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
                                            <input
                                                type="hidden"
                                                name="release"
                                                value={release.id}
                                            />
                                            <button
                                                type="submit"
                                                className="ui-btn ui-btn-secondary ui-btn-sm"
                                            >
                                                Roll back
                                            </button>
                                        </form>
                                    </div>
                                ))}
                            </div>
                        )}
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Environment variables"
                        description="Variables and secrets staged here apply on the next deploy."
                        actions={
                            <>
                                {secretInSpec && (
                                    <form
                                        method="post"
                                        action={`/environments/${environment.slug}/secrets/promote`}
                                    >
                                        <input type="hidden" name="_token" value={csrf_token} />
                                        <button
                                            type="submit"
                                            className="ui-btn ui-btn-secondary ui-btn-sm"
                                        >
                                            Move sensitive values to secrets
                                        </button>
                                    </form>
                                )}
                                {can_reveal && (
                                    <Link
                                        href={
                                            revealed
                                                ? `/environments/${environment.slug}`
                                                : `/environments/${environment.slug}?reveal=1`
                                        }
                                        className="ui-btn ui-btn-secondary ui-btn-sm"
                                    >
                                        {revealed
                                            ? 'Hide sensitive values'
                                            : 'Reveal sensitive values'}
                                    </Link>
                                )}
                                <Link
                                    href={`/environments/${environment.slug}/variables/diff`}
                                    className="ui-btn ui-btn-secondary ui-btn-sm"
                                >
                                    Compare with another environment
                                </Link>
                            </>
                        }
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        {pendingCount > 0 && (
                            <Alert tone="warning">
                                <div className="flex flex-wrap items-center justify-between gap-3">
                                    <span>
                                        {pendingCount} staged change
                                        {pendingCount === 1 ? '' : 's'} — applied on the next deploy
                                        {pendingDetails.length > 0
                                            ? `: ${pendingDetails.join(', ')}`
                                            : ''}
                                        .
                                    </span>
                                    <form
                                        method="post"
                                        action={`/environments/${environment.slug}/pending/discard`}
                                    >
                                        <input type="hidden" name="_token" value={csrf_token} />
                                        <button
                                            type="submit"
                                            className="ui-btn ui-btn-danger ui-btn-sm"
                                        >
                                            Discard
                                        </button>
                                    </form>
                                </div>
                            </Alert>
                        )}

                        {Object.keys(effective).length === 0 ? (
                            <p className="text-xs text-[var(--ink-muted)]">No variables set.</p>
                        ) : (
                            <div className="ui-table-wrap">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>Key</th>
                                            <th>Value</th>
                                            <th className="text-right">Actions</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {Object.entries(effective).map(([key, value]) => (
                                            <tr key={key}>
                                                <td className="ui-mono">
                                                    {key}
                                                    {(key in pendingEnv ||
                                                        pendingSecrets.has(key)) && (
                                                        <Badge tone="warning" className="ml-2">
                                                            pending
                                                        </Badge>
                                                    )}
                                                </td>
                                                <td className="ui-mono text-[var(--ink-muted)]">
                                                    {value}
                                                </td>
                                                <td className="text-right">
                                                    <form
                                                        method="post"
                                                        action={`/environments/${environment.slug}/variables/${key}/delete`}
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

                        <div className="ui-actions">
                            <a
                                href={`/environments/${environment.slug}/variables/export`}
                                className="ui-btn ui-btn-secondary ui-btn-sm"
                            >
                                <Icon name="download" />
                                Download .env
                            </a>
                        </div>

                        <form
                            method="post"
                            action={`/environments/${environment.slug}/variables/add`}
                            className="flex flex-wrap items-end gap-3 border-t border-white/8 pt-4"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <Field label="Key" className="min-w-[160px] flex-1">
                                <Input
                                    type="text"
                                    name="key"
                                    required
                                    className="ui-input-mono"
                                />
                            </Field>
                            <Field label="Value" className="min-w-[200px] flex-[2]">
                                <Input type="text" name="value" className="ui-input-mono" />
                            </Field>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Add variable
                            </button>
                        </form>

                        <form
                            method="post"
                            action={`/environments/${environment.slug}/variables/import`}
                            className="flex flex-col gap-3 border-t border-white/8 pt-4"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <Field label="Import .env" help="KEY=value, one per line; # comments are ignored">
                                <Textarea
                                    name="content"
                                    rows={5}
                                    placeholder={'KEY=value\n# comments are ignored'}
                                    className="ui-textarea-mono"
                                />
                            </Field>
                            <div className="ui-actions">
                                <button type="submit" className="ui-btn ui-btn-primary">
                                    Import .env
                                </button>
                            </div>
                        </form>
                    </div>
                </Panel>

                <Panel>
                    <form method="post" action={`/environments/${environment.slug}/clone`}>
                        <input type="hidden" name="_token" value={csrf_token} />
                        <PanelHeader
                            title="Clone"
                            description="Create a copy of this environment with its variables and settings."
                        />
                        <div className="ui-panel-body">
                            <div className="ui-form-grid">
                                <Field label="Name" hint="Required">
                                    <Input type="text" name="name" required />
                                </Field>
                                <Field label="Slug" hint="Required">
                                    <Input type="text" name="slug" required />
                                </Field>
                                <label className="ui-checkbox-row ui-field-span">
                                    <input
                                        type="checkbox"
                                        name="copy_secrets"
                                        value="true"
                                    />
                                    <span>Copy secrets</span>
                                </label>
                            </div>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">
                                The cloned environment starts with the same configuration.
                            </span>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Clone
                            </button>
                        </div>
                    </form>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Private registry"
                        description={
                            registry
                                ? `Pulling this environment's image with credentials for ${registry}.`
                                : 'Public images only. Add credentials when the image lives in a private registry.'
                        }
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        <form
                            method="post"
                            action={`/environments/${environment.slug}/registry`}
                            className="flex flex-wrap items-end gap-3"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <Field label="Server" className="min-w-[160px] flex-1">
                                <Input
                                    type="text"
                                    name="server"
                                    placeholder="ghcr.io"
                                    required
                                />
                            </Field>
                            <Field label="Username" className="min-w-[160px] flex-1">
                                <Input
                                    type="text"
                                    name="username"
                                    required
                                    autoComplete="off"
                                />
                            </Field>
                            <Field label="Password / token" className="min-w-[180px] flex-1">
                                <Input
                                    type="password"
                                    name="password"
                                    required
                                    autoComplete="new-password"
                                />
                            </Field>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Save credentials
                            </button>
                        </form>

                        {registry && (
                            <form
                                method="post"
                                action={`/environments/${environment.slug}/registry/remove`}
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="ui-btn ui-btn-danger">
                                    Remove credentials
                                </button>
                            </form>
                        )}
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Password protection"
                        description="Require HTTP basic authentication before the gateway serves this environment."
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        <form
                            method="post"
                            action={`/environments/${environment.slug}/protect`}
                            className="flex flex-wrap items-end gap-3"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <Field label="Username" className="min-w-[180px] flex-1">
                                <Input type="text" name="username" required />
                            </Field>
                            <Field label="Password" className="min-w-[180px] flex-1">
                                <Input
                                    type="password"
                                    name="password"
                                    minLength={6}
                                    required
                                />
                            </Field>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Protect
                            </button>
                        </form>

                        <form
                            method="post"
                            action={`/environments/${environment.slug}/unprotect`}
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <button type="submit" className="ui-btn ui-btn-danger">
                                Remove protection
                            </button>
                        </form>
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Environment controls"
                        description="Restart pods, lock deployments, or pause the environment."
                    />
                    <div className="ui-panel-body">
                        <div className="ui-actions">
                            <form
                                method="post"
                                action={`/environments/${environment.slug}/restart`}
                                onSubmit={(event) => {
                                    if (!window.confirm(`Restart ${environment.name}?`)) {
                                        event.preventDefault();
                                    }
                                }}
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="ui-btn ui-btn-secondary">
                                    Restart
                                </button>
                            </form>
                            <form
                                method="post"
                                action={`/environments/${environment.slug}/${spec.deployLocked ? 'unlock' : 'lock'}`}
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="ui-btn ui-btn-secondary">
                                    {spec.deployLocked ? 'Unlock deploys' : 'Lock deploys'}
                                </button>
                            </form>
                            <form
                                method="post"
                                action={`/environments/${environment.slug}/${spec.paused ? 'resume' : 'pause'}`}
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="ui-btn ui-btn-secondary">
                                    {spec.paused ? 'Resume environment' : 'Pause environment'}
                                </button>
                            </form>
                        </div>
                    </div>
                </Panel>

                <Panel style={{ borderColor: 'rgba(255,107,107,.22)' }}>
                    <PanelHeader
                        title="Danger zone"
                        description="Deleting this environment removes its deployments, variables, domains, and releases."
                    />
                    <form
                        method="post"
                        action={`/environments/${environment.slug}/delete`}
                        onSubmit={(event) => {
                            if (!window.confirm(`Delete ${environment.name}?`)) {
                                event.preventDefault();
                            }
                        }}
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <div className="ui-panel-footer">
                            <span className="ui-help">This cannot be undone.</span>
                            <button type="submit" className="ui-btn ui-btn-danger">
                                Delete environment
                            </button>
                        </div>
                    </form>
                </Panel>
            </div>

            <AuditTimeline
                entries={activity}
                csvHref={`/environments/${environment.slug}/activity.csv`}
                auditHref={`/audit?subject_id=${encodeURIComponent(environment.slug)}`}
            />
        </Page>
    );
}
