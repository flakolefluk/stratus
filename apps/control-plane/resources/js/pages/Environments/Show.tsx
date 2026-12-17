import AuditTimeline, { type AuditEntry } from '../../components/AuditTimeline';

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
        <main className="mx-auto max-w-3xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>
            <h1 className="mt-4 text-3xl font-semibold">{environment.name}</h1>
            <a
                className="mt-1 inline-block text-sm underline"
                href={`/environments/${environment.slug}/health-history/export?hours=24`}
            >
                Download health CSV
            </a>
            <p className="mt-1 text-neutral-500">
                {environment.slug} · {environment.branch} · {environment.status}
                {health.uptime_percent !== null
                    ? ` · ${health.uptime_percent.toFixed(1)}% uptime (24h)`
                    : ''}
            </p>
            <p className="mt-1 text-sm text-neutral-500">
                Rollout {deployment.rollout ?? 'unknown'} · ready {deployment.ready_replicas ?? 0}/
                {deployment.desired ?? 0} · updated {deployment.updated_replicas ?? 0}
                {deployment.unavailable_replicas ? ` · unavailable ${deployment.unavailable_replicas}` : ''}
                {spec.paused ? ' · paused' : ''}
                {spec.deployLocked ? ' · deploys locked' : ''}
            </p>
            <a
                className="mt-2 inline-block text-sm underline"
                href={`/environments/${environment.slug}/metrics`}
            >
                Metrics and pods
            </a>
            <a
                className="mt-2 ml-4 inline-block text-sm underline"
                href={`/environments/${environment.slug}/deployments`}
            >
                Deployments
            </a>
            <a
                className="mt-2 ml-4 inline-block text-sm underline"
                href={`/environments/${environment.slug}/logs`}
            >
                Logs
            </a>
            <a
                className="mt-2 ml-4 inline-block text-sm underline"
                href={`/environments/${environment.slug}/events`}
            >
                Events
            </a>

            <form
                method="post"
                action={`/environments/${environment.slug}/deploy`}
                className="mt-6 flex items-end gap-3"
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <label className="text-sm">
                    <span className="block text-neutral-500">Prebuilt image</span>
                    <input
                        type="text"
                        name="image"
                        placeholder="registry/app:tag"
                        className="mt-1 rounded border px-3 py-2"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Commit (optional)</span>
                    <input
                        type="text"
                        name="commit"
                        placeholder="7-40 hex SHA"
                        className="mt-1 rounded border px-3 py-2"
                    />
                </label>
                <button
                    type="submit"
                    className="rounded-lg border px-3 py-2 text-sm font-medium"
                >
                    Deploy
                </button>
            </form>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Canary</h2>
                {spec.canaryImage ? (
                    <div className="mt-2 rounded-lg border border-amber-300 bg-amber-50 p-4 text-sm">
                        <p>
                            Candidate <span className="font-mono">{spec.canaryImage}</span> ·{' '}
                            {canary_ready}/{spec.canaryReplicas ?? 1} ready ·{' '}
                            {spec.canaryWeight ?? 0}% weighted
                        </p>
                        <p className="mt-1 text-neutral-600">
                            Reach it with <code className="font-mono">x-stratus-canary: 1</code> or
                            the <code className="font-mono">stratus-canary=1</code> cookie.
                        </p>
                        {spec.canaryAutoPromote ? (
                            <p className="mt-1 text-neutral-600">
                                Auto-promote is on: a healthy canary is promoted after enough traffic.
                            </p>
                        ) : null}
                        {canary_analysis ? (
                            <p className="mt-2 text-neutral-700">
                                Health: <span className="font-medium">{canary_analysis.verdict.replaceAll('_', ' ')}</span>{' '}
                                ({canary_analysis.reason}) — {canary_analysis.canary.requests} canary requests,{' '}
                                {(canary_analysis.canary.error_rate * 100).toFixed(1)}% 5xx vs{' '}
                                {(canary_analysis.baseline.error_rate * 100).toFixed(1)}% baseline over{' '}
                                {canary_analysis.baseline.requests} requests.
                            </p>
                        ) : null}
                        <div className="mt-3 flex gap-4">
                            <form method="post" action={`/environments/${environment.slug}/canary/promote`}>
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="rounded-lg border px-3 py-1 text-sm font-medium">
                                    Promote
                                </button>
                            </form>
                            <form method="post" action={`/environments/${environment.slug}/canary/abort`}>
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="text-sm underline text-red-700">
                                    Abort
                                </button>
                            </form>
                        </div>
                    </div>
                ) : (
                    <form
                        method="post"
                        action={`/environments/${environment.slug}/canary/start`}
                        className="mt-3 flex items-end gap-3"
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <label className="text-sm">
                            <span className="block text-neutral-500">Candidate image</span>
                            <input
                                type="text"
                                name="image"
                                required
                                placeholder="registry/siren:next"
                                className="mt-1 rounded border px-3 py-2 font-mono"
                            />
                        </label>
                        <label className="text-sm">
                            <span className="block text-neutral-500">Replicas</span>
                            <input
                                type="number"
                                name="replicas"
                                min={1}
                                max={5}
                                defaultValue={1}
                                className="mt-1 w-24 rounded border px-3 py-2"
                            />
                        </label>
                        <label className="text-sm">
                            <span className="block text-neutral-500">Weight %</span>
                            <input
                                type="number"
                                name="weight"
                                min={0}
                                max={100}
                                defaultValue={0}
                                className="mt-1 w-24 rounded border px-3 py-2"
                            />
                        </label>
                        <label className="flex items-center gap-2 pb-2 text-sm">
                            <input type="checkbox" name="auto_promote" value="true" />
                            Auto-promote when healthy
                        </label>
                        <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                            Start canary
                        </button>
                    </form>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Maintenance</h2>
                {spec.maintenance ? (
                    <div className="mt-2 rounded-lg border border-red-300 bg-red-50 p-4 text-sm">
                        <p>
                            Maintenance mode is on. The gateway serves a 503 page
                            {spec.maintenanceMessage ? `: “${spec.maintenanceMessage}”` : '.'}
                        </p>
                        <form
                            method="post"
                            action={`/environments/${environment.slug}/maintenance/disable`}
                            className="mt-3"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <button type="submit" className="rounded-lg border px-3 py-1 text-sm font-medium">
                                Disable maintenance
                            </button>
                        </form>
                    </div>
                ) : (
                    <form
                        method="post"
                        action={`/environments/${environment.slug}/maintenance/enable`}
                        className="mt-3 flex items-end gap-3"
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <label className="flex-1 text-sm">
                            <span className="block text-neutral-500">Message (optional)</span>
                            <input
                                type="text"
                                name="message"
                                placeholder="Back at 18:00 UTC"
                                className="mt-1 w-full rounded border px-3 py-2"
                            />
                        </label>
                        <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                            Enable maintenance
                        </button>
                    </form>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Commands</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    Run a one-off shell command in this environment's image with its
                    variables and secrets.
                </p>
                <form
                    method="post"
                    action={`/environments/${environment.slug}/commands`}
                    className="mt-3 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="flex-1 text-sm">
                        <span className="block text-neutral-500">Command</span>
                        <input
                            type="text"
                            name="command"
                            required
                            placeholder="./app migrate --force"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        Run
                    </button>
                </form>

                <form
                    method="post"
                    action={`/environments/${environment.slug}/schedule`}
                    className="mt-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        List scheduled tasks
                    </button>
                </form>

                {commands.length === 0 ? (
                    <p className="mt-3 text-sm text-neutral-500">No commands yet.</p>
                ) : (
                    <table className="mt-4 w-full text-left text-sm">
                        <thead>
                            <tr>
                                <th className="border-b py-2">Command</th>
                                <th className="border-b py-2">Status</th>
                                <th className="border-b py-2">Started</th>
                                <th className="border-b py-2"></th>
                            </tr>
                        </thead>
                        <tbody>
                            {commands.slice(0, 10).map((command) => (
                                <tr key={command.name}>
                                    <td className="border-b py-2 font-mono text-xs">
                                        {command.command ?? command.name}
                                    </td>
                                    <td className="border-b py-2">{command.status}</td>
                                    <td className="border-b py-2 font-mono text-xs">
                                        {command.started_at ?? '-'}
                                    </td>
                                    <td className="border-b py-2 text-right">
                                        <a
                                            className="text-xs underline"
                                            href={`/environments/${environment.slug}/commands/${command.name}/logs`}
                                        >
                                            Logs
                                        </a>
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Failed jobs</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    {failed_jobs.total} failed in the queue · newest{' '}
                    {failed_jobs.jobs.length} shown
                </p>
                {failed_jobs.total > 0 ? (
                    <form
                        method="post"
                        action={`/environments/${environment.slug}/failed-jobs/retry-all`}
                        className="mt-3 flex items-end gap-3"
                        onSubmit={(event) => {
                            if (!window.confirm('Retry the oldest failed jobs?')) {
                                event.preventDefault();
                            }
                        }}
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <label className="text-sm">
                            <span className="block text-neutral-500">Limit</span>
                            <input
                                type="number"
                                name="limit"
                                min={1}
                                max={200}
                                defaultValue={50}
                                className="mt-1 w-24 rounded border px-3 py-2"
                            />
                        </label>
                        <label className="flex items-center gap-2 text-sm">
                            <input type="checkbox" name="confirm" value="true" required />
                            Confirm
                        </label>
                        <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                            Retry all
                        </button>
                    </form>
                ) : null}
                {failed_jobs.total > 0 ? (
                    <form
                        method="post"
                        action={`/environments/${environment.slug}/failed-jobs/purge`}
                        className="mt-3 flex items-end gap-3"
                        onSubmit={(event) => {
                            if (!window.confirm('Delete the oldest failed jobs without retrying?')) {
                                event.preventDefault();
                            }
                        }}
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <label className="text-sm">
                            <span className="block text-neutral-500">Limit</span>
                            <input
                                type="number"
                                name="limit"
                                min={1}
                                max={200}
                                defaultValue={50}
                                className="mt-1 w-24 rounded border px-3 py-2"
                            />
                        </label>
                        <label className="flex items-center gap-2 text-sm">
                            <input type="checkbox" name="confirm" value="true" required />
                            Confirm
                        </label>
                        <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium text-red-700">
                            Purge
                        </button>
                    </form>
                ) : null}
                {!failed_jobs.available ? (
                    <p className="mt-3 text-sm text-neutral-500">
                        {failed_jobs.error ?? 'No failed_jobs table in the environment database.'}
                    </p>
                ) : failed_jobs.jobs.length === 0 ? (
                    <p className="mt-3 text-sm text-neutral-500">No failed jobs.</p>
                ) : (
                    <ul className="mt-4 space-y-4">
                        {failed_jobs.jobs.map((job) => (
                            <li key={job.id} className="rounded border p-3 text-sm">
                                <div className="flex justify-between gap-3">
                                    <span className="font-mono text-xs">
                                        #{job.id} · {job.queue ?? 'default'} ·{' '}
                                        {job.connection ?? 'redis'}
                                    </span>
                                    <span className="font-mono text-xs text-neutral-500">
                                        {job.failed_at ?? '-'}
                                    </span>
                                </div>
                                <pre className="mt-2 max-h-32 overflow-auto whitespace-pre-wrap text-xs text-red-700">
                                    {job.exception}
                                </pre>
                                <div className="mt-2 flex gap-4">
                                    <form
                                        method="post"
                                        action={`/environments/${environment.slug}/failed-jobs/${job.id}/retry`}
                                    >
                                        <input type="hidden" name="_token" value={csrf_token} />
                                        <button type="submit" className="text-xs underline">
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
                                        <input type="hidden" name="_token" value={csrf_token} />
                                        <input type="hidden" name="confirm" value="true" />
                                        <button
                                            type="submit"
                                            className="text-xs underline text-red-700"
                                        >
                                            Forget
                                        </button>
                                    </form>
                                </div>
                            </li>
                        ))}
                    </ul>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Instance sizing</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    Kubernetes quantities, e.g. CPU <code className="font-mono">250m</code> or{' '}
                    <code className="font-mono">1</code>, memory <code className="font-mono">256Mi</code>.
                    Clear a field to remove it.
                </p>
                <form
                    method="post"
                    action={`/environments/${environment.slug}/update`}
                    className="mt-3 grid grid-cols-4 items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">CPU request</span>
                        <input
                            type="text"
                            name="cpu_request"
                            defaultValue={spec.cpuRequest ?? ''}
                            placeholder="250m"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">CPU limit</span>
                        <input
                            type="text"
                            name="cpu_limit"
                            defaultValue={spec.cpuLimit ?? ''}
                            placeholder="1"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Memory request</span>
                        <input
                            type="text"
                            name="memory_request"
                            defaultValue={spec.memoryRequest ?? ''}
                            placeholder="256Mi"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Memory limit</span>
                        <input
                            type="text"
                            name="memory_limit"
                            defaultValue={spec.memoryLimit ?? ''}
                            placeholder="512Mi"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <button
                        type="submit"
                        className="col-span-4 w-fit rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Save sizing
                    </button>
                </form>
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Scaling and scheduler</h2>
                <p className="mt-2 text-sm text-neutral-500">
                    Captured scheduled wakes ({schedule_wake_times.length}):{' '}
                    {schedule_wake_times.length === 0 ? (
                        'none'
                    ) : (
                        <span className="font-mono text-xs text-neutral-700">
                            {schedule_wake_times.join(', ')}
                        </span>
                    )}
                </p>
                {schedule_next_wake_at ? (
                    <p className="mt-1 text-sm text-neutral-500">
                        Next scheduled wake (UTC):{' '}
                        <span className="font-mono text-xs text-neutral-700">
                            {schedule_next_wake_at}
                        </span>
                    </p>
                ) : null}
                <form
                    method="post"
                    action={`/environments/${environment.slug}/update`}
                    className="mt-3 grid grid-cols-3 items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Replicas</span>
                        <input
                            type="number"
                            name="replicas"
                            min={0}
                            defaultValue={1}
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Scale to zero</span>
                        <select name="scale_to_zero" className="mt-1 w-full rounded border px-3 py-2">
                            <option value="">unchanged</option>
                            <option value="true">enabled</option>
                            <option value="false">disabled</option>
                        </select>
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Sleep after (seconds)</span>
                        <input
                            type="number"
                            name="sleep_timeout_seconds"
                            min={1}
                            placeholder="300"
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Require deploy approval</span>
                        <select name="require_approval" className="mt-1 w-full rounded border px-3 py-2">
                            <option value="">unchanged</option>
                            <option value="true">enabled</option>
                            <option value="false">disabled</option>
                        </select>
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Security headers</span>
                        <select name="security_headers" className="mt-1 w-full rounded border px-3 py-2">
                            <option value="">unchanged</option>
                            <option value="true">enabled</option>
                            <option value="false">disabled</option>
                        </select>
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Force HTTPS</span>
                        <select name="force_https" className="mt-1 w-full rounded border px-3 py-2">
                            <option value="">unchanged</option>
                            <option value="true">enabled</option>
                            <option value="false">disabled</option>
                        </select>
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Rate limit (req/s)</span>
                        <input
                            type="number"
                            name="rate_limit_per_second"
                            min={0}
                            defaultValue={spec.rateLimitPerSecond ?? 0}
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Rate burst</span>
                        <input
                            type="number"
                            name="rate_limit_burst"
                            min={0}
                            defaultValue={spec.rateLimitBurst ?? 0}
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Scheduler</span>
                        <select name="scheduler" className="mt-1 w-full rounded border px-3 py-2">
                            <option value="">unchanged</option>
                            <option value="true">enabled</option>
                            <option value="false">disabled</option>
                        </select>
                    </label>
                    <label className="col-span-3 text-sm">
                        <span className="block text-neutral-500">
                            Deploy command (one-shot before traffic switches)
                        </span>
                        <input
                            type="text"
                            name="deploy_command"
                            placeholder="./siren migrate --force"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="col-span-3 text-sm">
                        <span className="block text-neutral-500">
                            Post-deploy command (one-shot after the new image is live)
                        </span>
                        <input
                            type="text"
                            name="post_deploy_command"
                            defaultValue={spec.postDeployCommand ?? ''}
                            placeholder="./siren cache:clear"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Awake from (UTC HH:MM)</span>
                        <input
                            type="text"
                            name="awake_start_utc"
                            placeholder="08:00"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Awake until (UTC HH:MM)</span>
                        <input
                            type="text"
                            name="awake_end_utc"
                            placeholder="18:00"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Scheduled replicas (UTC window)</span>
                        <input
                            type="number"
                            name="scheduled_replicas"
                            min={0}
                            defaultValue={spec.scheduledReplicas ?? ''}
                            placeholder="e.g. 3 (0 clears)"
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Schedule from (UTC HH:MM)</span>
                        <input
                            type="text"
                            name="schedule_start_utc"
                            defaultValue={spec.scheduleStartUtc ?? ''}
                            placeholder="08:00"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Schedule until (UTC HH:MM)</span>
                        <input
                            type="text"
                            name="schedule_end_utc"
                            defaultValue={spec.scheduleEndUtc ?? ''}
                            placeholder="18:00"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <button
                        type="submit"
                        className="w-fit rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Save
                    </button>
                </form>

                <form method="post" action={`/environments/${environment.slug}/scheduler/run`} className="mt-4">
                    <input type="hidden" name="_token" value={csrf_token} />
                    <button type="submit" className="text-sm underline">
                        Run scheduler now
                    </button>
                </form>

                <form method="post" action={`/environments/${environment.slug}/cidrs`} className="mt-6">
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="block text-sm">
                        <span className="block text-neutral-500">
                            Allowed CIDRs (comma separated; blank allows everyone)
                        </span>
                        <input
                            type="text"
                            name="allowed_cidrs"
                            defaultValue={(spec.allowedCidrs ?? []).join(', ')}
                            placeholder="203.0.113.0/24, 10.0.0.0/8"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <button type="submit" className="mt-2 rounded-lg border px-3 py-2 text-sm font-medium">
                        Save allowlist
                    </button>
                </form>

                <form
                    method="post"
                    action={`/environments/${environment.slug}/blocked-paths`}
                    className="mt-6"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">
                            Edge-blocked path prefixes (comma-separated)
                        </span>
                        <input
                            name="blocked_paths"
                            defaultValue={(spec.blockedPaths ?? []).join(', ')}
                            placeholder="/admin, /.env"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <button
                        type="submit"
                        className="mt-2 rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Save blocked paths
                    </button>
                </form>

                <form
                    method="post"
                    action={`/environments/${environment.slug}`}
                    className="mt-6 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">
                            Max request body bytes (0 clears)
                        </span>
                        <input
                            type="number"
                            name="max_body_bytes"
                            min={0}
                            defaultValue={spec.maxBodyBytes ?? 0}
                            className="mt-1 w-40 rounded border px-3 py-2"
                        />
                    </label>
                    <button
                        type="submit"
                        className="rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Save limit
                    </button>
                </form>
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Domains</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    Point a CNAME (or A record) at the gateway, then use Verify DNS to mark the
                    domain verified.
                </p>
                {pendingHosts.length > 0 && (
                    <p className="mt-2 text-sm text-amber-700">
                        Domain changes apply on the next deploy ({pendingHosts.length} host
                        {pendingHosts.length === 1 ? '' : 's'} staged).
                    </p>
                )}
                <form
                    method="post"
                    action={`/environments/${environment.slug}/domains`}
                    className="mt-3 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Hostname</span>
                        <input
                            type="text"
                            name="hostname"
                            placeholder="app.example.com"
                            className="mt-1 rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <button
                        type="submit"
                        className="rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Add domain
                    </button>
                </form>
                <ul className="mt-3 divide-y rounded border">
                    {domains.map((domain, index) => {
                        const certificate = certificates[index];
                        return (
                        <li key={domain.id} className="flex items-center justify-between gap-3 px-3 py-2 text-sm">
                            <span className="font-mono">
                                {domain.hostname}
                                <span className="ml-2 font-sans text-neutral-500">{domain.status}</span>
                                {domain.updated_at ? (
                                    <span className="ml-2 font-sans text-xs text-neutral-400">
                                        checked {domain.updated_at}
                                    </span>
                                ) : null}
                                {certificate ? (
                                    certificate.state === 'missing' ? (
                                        <span className="ml-2 font-sans text-xs text-neutral-500">
                                            no certificate
                                        </span>
                                    ) : (
                                        <span
                                            className={`ml-2 font-sans text-xs ${
                                                certificate.state === 'expired'
                                                    ? 'text-red-700'
                                                    : certificate.state === 'due'
                                                      ? 'text-amber-700'
                                                      : 'text-neutral-500'
                                            }`}
                                        >
                                            {certificate.issuer} · {certificate.days_remaining} days ·{' '}
                                            {certificate.state}
                                        </span>
                                    )
                                ) : null}
                            </span>
                            <span className="flex items-center gap-3">
                                <form method="post" action={`/domains/${domain.hostname}/verify`}>
                                    <input type="hidden" name="_token" value={csrf_token} />
                                    <button type="submit" className="underline">
                                        Verify DNS
                                    </button>
                                </form>
                                <form method="post" action={`/domains/${domain.hostname}/certificate`}>
                                    <input type="hidden" name="_token" value={csrf_token} />
                                    <button type="submit" className="underline">
                                        Issue certificate
                                    </button>
                                </form>
                                <form method="post" action={`/domains/${domain.hostname}/delete`}>
                                    <input type="hidden" name="_token" value={csrf_token} />
                                    <button type="submit" className="text-red-700 underline">
                                        Remove
                                    </button>
                                </form>
                            </span>
                        </li>
                        );
                    })}
                </ul>
                {domains.length === 0 && (
                    <p className="mt-2 text-sm text-neutral-500">No custom domains yet.</p>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Linked resources</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    Databases, caches, queues, and buckets whose <span className="font-mono">-env</span>{' '}
                    Secrets should be injected into this environment.
                </p>
                <p className="mt-2 text-sm">
                    {resources.length > 0 ? (
                        <span className="font-mono text-xs">{resources.join(', ')}</span>
                    ) : (
                        <span className="text-neutral-500">No linked resources.</span>
                    )}
                </p>
                <form
                    method="post"
                    action={`/environments/${environment.slug}/resources`}
                    className="mt-3 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Resource names (comma-separated)</span>
                        <input
                            name="resources"
                            defaultValue={resources.join(', ')}
                            placeholder="siren-db, siren-cache"
                            className="mt-1 rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        Save resources
                    </button>
                </form>
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Managed Reverb</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    A per-environment WebSocket server for Laravel Reverb broadcasting. Enabling
                    creates the <span className="font-mono">Reverb</span> resource, routes its host
                    through the gateway, and injects the <span className="font-mono">REVERB_*</span>{' '}
                    variables into this environment.
                </p>
                <p className="mt-2 text-sm">
                    {reverb.enabled ? (
                        <span>
                            <span className="font-mono text-xs">{reverb.name}</span> ·{' '}
                            {(reverb.hosts ?? []).join(', ') || 'no host'} ·{' '}
                            {reverb.ready_replicas ?? 0}/{reverb.replicas ?? 0} ready
                        </span>
                    ) : (
                        <span className="text-neutral-500">Reverb is not enabled.</span>
                    )}
                </p>
                <form
                    method="post"
                    action={`/environments/${environment.slug}/reverb`}
                    className="mt-3 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <input type="hidden" name="action" value={reverb.enabled ? 'disable' : 'enable'} />
                    {!reverb.enabled && (
                        <>
                            <label className="text-sm">
                                <span className="block text-neutral-500">WebSocket host</span>
                                <input
                                    name="host"
                                    placeholder="ws.siren.local"
                                    className="mt-1 rounded border px-3 py-2 font-mono"
                                />
                            </label>
                            <label className="text-sm">
                                <span className="block text-neutral-500">Replicas</span>
                                <input
                                    name="replicas"
                                    type="number"
                                    min={1}
                                    max={10}
                                    defaultValue={1}
                                    className="mt-1 w-24 rounded border px-3 py-2 font-mono"
                                />
                            </label>
                            <label className="text-sm">
                                <span className="block text-neutral-500">
                                    Allowed origins (optional)
                                </span>
                                <input
                                    name="allowed_origins"
                                    placeholder="https://app.example.com"
                                    className="mt-1 w-72 rounded border px-3 py-2 font-mono"
                                />
                            </label>
                        </>
                    )}
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        {reverb.enabled ? 'Disable Reverb' : 'Enable Reverb'}
                    </button>
                </form>
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Runtime</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    Effective runtime, server mode, worker sizing, and default commands for this environment.
                </p>
                <dl className="mt-3 grid grid-cols-1 gap-x-6 gap-y-2 text-sm sm:grid-cols-2">
                    <div>
                        <dt className="text-xs uppercase tracking-wide text-neutral-500">Runtime</dt>
                        <dd className="font-mono text-xs">{doctor.runtime.runtime}</dd>
                    </div>
                    {doctor.runtime.php_version ? (
                        <div>
                            <dt className="text-xs uppercase tracking-wide text-neutral-500">PHP version</dt>
                            <dd className="font-mono text-xs">{doctor.runtime.php_version}</dd>
                        </div>
                    ) : null}
                    {doctor.runtime.server ? (
                        <div>
                            <dt className="text-xs uppercase tracking-wide text-neutral-500">Server mode</dt>
                            <dd className="font-mono text-xs">
                                {doctor.runtime.server}
                                {doctor.runtime.octane_workers !== null
                                    ? ` · ${doctor.runtime.octane_workers} workers (${doctor.runtime.octane_workers_source ?? 'derived'})`
                                    : ''}
                            </dd>
                        </div>
                    ) : null}
                    <div>
                        <dt className="text-xs uppercase tracking-wide text-neutral-500">Schedule command</dt>
                        <dd className="font-mono text-xs">{doctor.runtime.schedule_command}</dd>
                    </div>
                    <div>
                        <dt className="text-xs uppercase tracking-wide text-neutral-500">Queue default</dt>
                        <dd className="font-mono text-xs">{doctor.runtime.queue_command}</dd>
                    </div>
                    <div>
                        <dt className="text-xs uppercase tracking-wide text-neutral-500">Deploy command</dt>
                        <dd className="font-mono text-xs">{doctor.runtime.deploy_command ?? 'none'}</dd>
                    </div>
                    <div>
                        <dt className="text-xs uppercase tracking-wide text-neutral-500">Health probe</dt>
                        <dd className="font-mono text-xs">
                            {doctor.runtime.health_path}
                            {doctor.runtime.health_initial_delay_seconds !== null
                                ? ` · delay ${doctor.runtime.health_initial_delay_seconds}s / period ${doctor.runtime.health_period_seconds ?? 0}s`
                                : ''}
                        </dd>
                    </div>
                </dl>
                <p className="mt-3 text-xs text-neutral-500">{doctor.runtime.worker_sizing}</p>
            </section>

            <section className="mt-10">
                <div className="flex items-baseline justify-between">
                    <h2 className="text-xl font-semibold">Doctor</h2>
                    <span
                        className={
                            doctor.status === 'blockers'
                                ? 'rounded-full bg-red-100 px-3 py-1 text-xs font-medium text-red-800'
                                : doctor.status === 'warnings'
                                  ? 'rounded-full bg-amber-100 px-3 py-1 text-xs font-medium text-amber-800'
                                  : 'rounded-full bg-green-100 px-3 py-1 text-xs font-medium text-green-800'
                        }
                    >
                        {doctor.counts.blockers} blockers · {doctor.counts.warnings} warnings
                    </span>
                </div>
                <p className="mt-1 text-sm text-neutral-500">
                    Configuration checks from the application runtime's doctor rules.
                </p>
                <ul className="mt-3 space-y-2">
                    {doctor.checks.map((check) => (
                        <li key={check.id} className="flex gap-3 text-sm">
                            <span
                                className={
                                    'w-16 shrink-0 font-mono text-xs uppercase ' +
                                    (check.severity === 'blocker'
                                        ? 'text-red-700'
                                        : check.severity === 'warning'
                                          ? 'text-amber-700'
                                          : 'text-neutral-500')
                                }
                            >
                                {check.severity}
                            </span>
                            <span>
                                <span className="font-mono text-xs text-neutral-500">{check.id}</span> —{' '}
                                {check.message}
                            </span>
                        </li>
                    ))}
                </ul>
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Gateway cache</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    Clear cached public responses for this environment's hosts. Deploys purge
                    them automatically. Set a tag to clear only the responses your app marked
                    with <code className="font-mono text-xs">Cache-Tag</code>.
                </p>
                <form
                    method="post"
                    action={`/environments/${environment.slug}/purge-cache`}
                    className="mt-3 flex flex-wrap items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="flex flex-col gap-1 text-sm">
                        <span className="font-medium">Cache tag</span>
                        <input
                            type="text"
                            name="tag"
                            placeholder="optional, e.g. sitemap"
                            className="w-56 rounded-lg border px-3 py-2 font-mono text-sm"
                        />
                    </label>
                    <label className="flex flex-col gap-1 text-sm">
                        <span className="font-medium">or path</span>
                        <input
                            type="text"
                            name="path"
                            placeholder="optional, e.g. /blog?page=2"
                            className="w-64 rounded-lg border px-3 py-2 font-mono text-sm"
                        />
                    </label>
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        Purge cache
                    </button>
                </form>
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Deploy hook</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    A public URL that starts a deployment from CI. Treat it as a secret; rotate
                    it if it leaks.
                </p>
                {deploy_hook.enabled ? (
                    <input
                        readOnly
                        value={deploy_hook.url ?? ''}
                        className="mt-2 w-full rounded border px-3 py-2 font-mono text-xs"
                    />
                ) : (
                    <p className="mt-2 text-sm text-neutral-500">No deploy hook.</p>
                )}
                <div className="mt-3 flex flex-wrap gap-3">
                    <form method="post" action={`/environments/${environment.slug}/deploy-hook`}>
                        <input type="hidden" name="_token" value={csrf_token} />
                        <input type="hidden" name="action" value={deploy_hook.enabled ? 'revoke' : 'rotate'} />
                        <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                            {deploy_hook.enabled ? 'Revoke hook' : 'Create hook'}
                        </button>
                    </form>
                    {deploy_hook.enabled ? (
                        <form method="post" action={`/environments/${environment.slug}/deploy-hook`}>
                            <input type="hidden" name="_token" value={csrf_token} />
                            <input type="hidden" name="action" value="rotate" />
                            <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                                Rotate token
                            </button>
                        </form>
                    ) : null}
                </div>
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Environment access</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    Optional grants for this environment. A grant lets a user work here even
                    when the application access list would deny them; application roles still
                    apply as the baseline.
                </p>
                {can_manage_members ? (
                    <>
                        <ul className="mt-3 divide-y rounded border">
                            {members.map((member) => (
                                <li
                                    key={member.id}
                                    className="flex items-center justify-between gap-3 px-3 py-2 text-sm"
                                >
                                    <span>
                                        {member.user?.name ?? `user ${member.user_id}`}
                                        <span className="ml-2 font-mono text-xs text-neutral-500">
                                            {member.user?.email}
                                        </span>
                                        <span className="ml-2 text-neutral-500">{member.role}</span>
                                    </span>
                                    <form
                                        method="post"
                                        action={`/environments/${environment.slug}/members/${member.id}/delete`}
                                    >
                                        <input type="hidden" name="_token" value={csrf_token} />
                                        <button type="submit" className="text-red-700 underline">
                                            Remove
                                        </button>
                                    </form>
                                </li>
                            ))}
                        </ul>
                        {members.length === 0 && (
                            <p className="mt-2 text-sm text-neutral-500">No environment grants.</p>
                        )}
                        <form
                            method="post"
                            action={`/environments/${environment.slug}/members`}
                            className="mt-3 flex items-end gap-3"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <label className="text-sm">
                                <span className="block text-neutral-500">User (email or id)</span>
                                <input
                                    type="text"
                                    name="user"
                                    placeholder="bob@example.test"
                                    className="mt-1 rounded border px-3 py-2"
                                />
                            </label>
                            <label className="text-sm">
                                <span className="block text-neutral-500">Role</span>
                                <select name="role" className="mt-1 rounded border px-3 py-2">
                                    <option value="viewer">viewer</option>
                                    <option value="developer">developer</option>
                                    <option value="admin">admin</option>
                                </select>
                            </label>
                            <button
                                type="submit"
                                className="rounded-lg border px-3 py-2 text-sm font-medium"
                            >
                                Save grant
                            </button>
                        </form>
                    </>
                ) : (
                    <p className="mt-2 text-sm text-neutral-500">
                        Only application or environment admins can change grants.
                    </p>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Releases</h2>
                {releases.length === 0 ? (
                    <p className="mt-2 text-sm text-neutral-500">No releases yet.</p>
                ) : (
                    <ul className="mt-2 divide-y rounded-lg border">
                        {releases.map((release) => (
                            <li
                                key={release.id}
                                className="flex items-center justify-between p-3 text-sm"
                            >
                                <div>
                                    <p className="font-medium">#{release.id}</p>
                                    <p className="text-xs text-neutral-500">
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
                                    <input type="hidden" name="_token" value={csrf_token} />
                                    <input type="hidden" name="release" value={release.id} />
                                    <button type="submit" className="text-xs underline">
                                        Roll back
                                    </button>
                                </form>
                            </li>
                        ))}
                    </ul>
                )}
            </section>

            <section className="mt-10">
                <div className="flex items-center justify-between">
                    <h2 className="text-xl font-semibold">Environment variables</h2>
                    <div className="flex items-center gap-4">
                        {secretInSpec && (
                            <form
                                method="post"
                                action={`/environments/${environment.slug}/secrets/promote`}
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="text-sm underline">
                                    Move sensitive values to secrets
                                </button>
                            </form>
                        )}
                        {can_reveal && (
                            <a
                                className="text-sm underline"
                                href={
                                    revealed
                                        ? `/environments/${environment.slug}`
                                        : `/environments/${environment.slug}?reveal=1`
                                }
                            >
                                {revealed ? 'Hide sensitive values' : 'Reveal sensitive values'}
                            </a>
                        )}
                        <a
                            className="text-sm underline"
                            href={`/environments/${environment.slug}/variables/diff`}
                        >
                            Compare with another environment
                        </a>
                    </div>
                </div>
                {pendingCount > 0 && (
                    <div className="mt-2 flex items-center justify-between rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-sm text-amber-900">
                        <span>
                            {pendingCount} staged change{pendingCount === 1 ? '' : 's'} — applied on
                            the next deploy
                            {pendingDetails.length > 0 ? `: ${pendingDetails.join(', ')}` : ''}.
                        </span>
                        <form
                            method="post"
                            action={`/environments/${environment.slug}/pending/discard`}
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <button type="submit" className="text-xs underline">
                                Discard
                            </button>
                        </form>
                    </div>
                )}
                {Object.keys(effective).length === 0 ? (
                    <p className="mt-2 text-sm text-neutral-500">No variables set.</p>
                ) : (
                    <table className="mt-2 w-full text-left text-sm">
                        <tbody>
                            {Object.entries(effective).map(([key, value]) => (
                                <tr key={key}>
                                    <td className="border-b py-2 font-mono text-xs">
                                        {key}
                                        {(key in pendingEnv || pendingSecrets.has(key)) && (
                                            <span className="ml-2 text-xs text-amber-700">
                                                pending
                                            </span>
                                        )}
                                    </td>
                                    <td className="border-b py-2 font-mono text-xs text-neutral-500">
                                        {value}
                                    </td>
                                    <td className="border-b py-2 text-right">
                                        <form
                                            method="post"
                                            action={`/environments/${environment.slug}/variables/${key}/delete`}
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
                )}
                <a
                    className="mt-2 inline-block text-sm underline"
                    href={`/environments/${environment.slug}/variables/export`}
                >
                    Download .env
                </a>
                <form
                    method="post"
                    action={`/environments/${environment.slug}/variables/add`}
                    className="mt-4 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Key</span>
                        <input
                            type="text"
                            name="key"
                            required
                            className="mt-1 rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Value</span>
                        <input
                            type="text"
                            name="value"
                            className="mt-1 rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        Add variable
                    </button>
                </form>

                <form
                    method="post"
                    action={`/environments/${environment.slug}/variables/import`}
                    className="mt-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <textarea
                        name="content"
                        rows={5}
                        placeholder={'KEY=value\n# comments are ignored'}
                        className="w-full rounded border px-3 py-2 font-mono text-xs"
                    />
                    <button
                        type="submit"
                        className="mt-2 rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Import .env
                    </button>
                </form>
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Clone</h2>
                <form
                    method="post"
                    action={`/environments/${environment.slug}/clone`}
                    className="mt-3 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Name</span>
                        <input
                            type="text"
                            name="name"
                            required
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Slug</span>
                        <input
                            type="text"
                            name="slug"
                            required
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="flex items-center gap-2 text-sm">
                        <input type="checkbox" name="copy_secrets" value="true" />
                        Copy secrets
                    </label>
                    <button
                        type="submit"
                        className="rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Clone
                    </button>
                </form>
            </section>

            <form
                method="post"
                action={`/environments/${environment.slug}/delete`}
                className="mt-8"
                onSubmit={(event) => {
                    if (!window.confirm(`Delete ${environment.name}?`)) {
                        event.preventDefault();
                    }
                }}
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <button type="submit" className="text-xs underline text-red-700">
                    Delete environment
                </button>
            </form>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Private registry</h2>
                <p className="mt-1 text-sm text-neutral-600">
                    {registry
                        ? `Pulling this environment's image with credentials for ${registry}.`
                        : 'Public images only. Add credentials when the image lives in a private registry.'}
                </p>
                <form
                    method="post"
                    action={`/environments/${environment.slug}/registry`}
                    className="mt-3 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Server</span>
                        <input
                            type="text"
                            name="server"
                            placeholder="ghcr.io"
                            required
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Username</span>
                        <input
                            type="text"
                            name="username"
                            required
                            autoComplete="off"
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Password / token</span>
                        <input
                            type="password"
                            name="password"
                            required
                            autoComplete="new-password"
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <button
                        type="submit"
                        className="rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Save credentials
                    </button>
                </form>

                {registry && (
                    <form
                        method="post"
                        action={`/environments/${environment.slug}/registry/remove`}
                        className="mt-3"
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <button type="submit" className="text-xs underline">
                            Remove credentials
                        </button>
                    </form>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Password protection</h2>
                <form
                    method="post"
                    action={`/environments/${environment.slug}/protect`}
                    className="mt-3 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Username</span>
                        <input
                            type="text"
                            name="username"
                            required
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Password</span>
                        <input
                            type="password"
                            name="password"
                            minLength={6}
                            required
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <button
                        type="submit"
                        className="rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Protect
                    </button>
                </form>

                <form
                    method="post"
                    action={`/environments/${environment.slug}/unprotect`}
                    className="mt-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <button type="submit" className="text-xs underline">
                        Remove protection
                    </button>
                </form>
            </section>

            <form
                method="post"
                action={`/environments/${environment.slug}/restart`}
                className="mt-6"
                onSubmit={(event) => {
                    if (!window.confirm(`Restart ${environment.name}?`)) {
                        event.preventDefault();
                    }
                }}
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <button
                    type="submit"
                    className="rounded-lg border px-3 py-2 text-sm font-medium"
                >
                    Restart
                </button>
            </form>

            <form
                method="post"
                action={`/environments/${environment.slug}/${spec.deployLocked ? 'unlock' : 'lock'}`}
                className="mt-3"
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    {spec.deployLocked ? 'Unlock deploys' : 'Lock deploys'}
                </button>
            </form>

            <form
                method="post"
                action={`/environments/${environment.slug}/${spec.paused ? 'resume' : 'pause'}`}
                className="mt-3"
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    {spec.paused ? 'Resume environment' : 'Pause environment'}
                </button>
            </form>

            <AuditTimeline
                entries={activity}
                csvHref={`/environments/${environment.slug}/activity.csv`}
                auditHref={`/audit?subject_id=${encodeURIComponent(environment.slug)}`}
            />
        </main>
    );
}
