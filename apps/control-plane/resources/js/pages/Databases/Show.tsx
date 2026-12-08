import AuditTimeline, { type AuditEntry } from "../../components/AuditTimeline";
import ResourceGrants from "../../components/ResourceGrants";

type Resource = {
    name: string;
    spec: Record<string, any>;
    status: Record<string, any> | null;
};

export default function DatabaseShow({
    resource,
    grants,
    can_manage_grants,
    users,
    can_manage_users,
    stats,
    tables,
    extensions,
    activity,
    slow_queries,
    parameters,
    parameter_changes,
    audit,
    csrf_token,
}: {
    resource: Resource;
    tables: {
        schema: string;
        table: string;
        rows: number;
        size_bytes: number;
        size: string;
    }[];
    extensions: { name: string; version: string }[];
    parameters: {
        name: string;
        setting: string;
        unit?: string | null;
        pending_restart: boolean;
        source?: string | null;
        requires_restart: boolean;
    }[];
    activity: {
        pid?: number | null;
        client: string;
        state: string;
        wait_event: string;
        query: string;
        seconds: number;
    }[];
    slow_queries: {
        available: boolean;
        queries: {
            queryid?: number;
            calls?: number;
            total_ms?: number;
            mean_ms?: number;
            rows?: number;
            query: string;
        }[];
    } | null;
    stats: {
        size_bytes: number;
        connections: number;
        active_connections: number;
        tables: number;
        cache_hit_percent: number;
        uptime_seconds: number;
        replicas: number;
        replica_lag_bytes: number;
    } | null;
    users: {
        name: string;
        privileges: string;
        url: string;
        created_at: string | null;
    }[];
    parameter_changes: {
        actor: string;
        metadata: { parameter?: string; value?: string } | null;
        created_at: string;
    }[];
    audit: AuditEntry[];
    can_manage_users: boolean;
    grants: {
        id: number;
        user_id: number;
        role: string;
        user: { name: string; email: string } | null;
    }[];
    can_manage_grants: boolean;
    csrf_token: string;
}) {
    const { spec, status } = resource;

    return (
        <main className="mx-auto max-w-3xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>

            <h1 className="mt-4 text-3xl font-semibold">{resource.name}</h1>
            <p className="mt-1 text-sm text-neutral-500">
                {spec.engine} {spec.version} ·{' '}
                {status?.sleeping ? 'asleep' : status?.ready ? 'ready' : 'provisioning'}
                {status?.host ? ` · ${status.host}:${status.port}` : ''}
            </p>

            <div className="mt-4 flex gap-4 text-sm">
                <a className="underline" href={`/databases/${resource.name}/backups`}>
                    Backups
                </a>
                <form method="post" action={`/databases/${resource.name}/${spec.paused ? 'resume' : 'pause'}`}>
                    <input type="hidden" name="_token" value={csrf_token} />
                    <button type="submit" className="underline">
                        {spec.paused ? 'Resume' : 'Pause'}
                    </button>
                </form>
                <form
                    method="post"
                    action={`/databases/${resource.name}/restart`}
                    onSubmit={(event) => {
                        if (!window.confirm(`Restart ${resource.name}?`)) {
                            event.preventDefault();
                        }
                    }}
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <button type="submit" className="underline">
                        Restart
                    </button>
                </form>
            </div>

            <dl className="mt-8 grid grid-cols-2 gap-4 text-sm">
                <dt className="text-neutral-500">Storage</dt>
                <dd>{spec.storageGb} GB</dd>
                <dt className="text-neutral-500">Extensions</dt>
                <dd className="font-mono text-xs">
                    {(spec.extensions ?? []).join(', ') || 'none'}
                </dd>
                <dt className="text-neutral-500">Backup retention</dt>
                <dd>{spec.retention ?? 'platform default'}</dd>
                <dt className="text-neutral-500">Backup schedule</dt>
                <dd className="font-mono text-xs">{spec.backupSchedule ?? 'not scheduled'}</dd>
                <dt className="text-neutral-500">Paused</dt>
                <dd>{spec.paused ? 'yes' : 'no'}</dd>
                <dt className="text-neutral-500">Read replicas</dt>
                <dd>
                    {status?.readReplicasReady ?? 0}/{spec.readReplicas ?? 0} ready
                </dd>
                {spec.promotedReplica !== undefined && spec.promotedReplica !== null && (
                    <>
                        <dt className="text-neutral-500">Promoted replica</dt>
                        <dd>
                            #{spec.promotedReplica} · {status?.promotionPhase ?? 'pending'}
                        </dd>
                    </>
                )}
            </dl>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Live stats</h2>
                {stats ? (
                    <dl className="mt-3 grid grid-cols-3 gap-4 text-sm">
                        <dt className="text-neutral-500">Size</dt>
                        <dd>{(stats.size_bytes / 1024 / 1024).toFixed(1)} MB</dd>
                        <dt className="text-neutral-500">Connections</dt>
                        <dd>
                            {stats.connections} ({stats.active_connections} active)
                        </dd>
                        <dt className="text-neutral-500">Tables</dt>
                        <dd>{stats.tables}</dd>
                        <dt className="text-neutral-500">Cache hit</dt>
                        <dd>{stats.cache_hit_percent}%</dd>
                        <dt className="text-neutral-500">Uptime</dt>
                        <dd>{stats.uptime_seconds}s</dd>
                        <dt className="text-neutral-500">Replicas</dt>
                        <dd>
                            {stats.replicas}
                            {stats.replicas > 0
                                ? ` (${stats.replica_lag_bytes} bytes lag)`
                                : ''}
                        </dd>
                    </dl>
                ) : (
                    <p className="mt-2 text-sm text-neutral-500">
                        Unavailable (the database may be asleep).
                    </p>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Slow queries</h2>
                <a
                    className="mt-1 inline-block text-sm underline"
                    href={`/databases/${resource.name}/slow-queries/export?limit=20`}
                >
                    Download slow queries CSV
                </a>
                <p className="mt-1 text-sm text-neutral-500">
                    Top statements by total execution time (`pg_stat_statements`).
                </p>
                <form
                    method="post"
                    action={`/databases/${resource.name}/slow-queries/reset`}
                    className="mt-3"
                    onSubmit={(event) => {
                        if (!window.confirm('Clear all collected statement statistics?')) {
                            event.preventDefault();
                        }
                    }}
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <input type="hidden" name="confirm" value="true" />
                    <button type="submit" className="text-xs underline">
                        Reset slow-query stats
                    </button>
                </form>
                {!slow_queries || slow_queries.queries.length === 0 ? (
                    <p className="mt-2 text-sm text-neutral-500">
                        No statements recorded yet (the database may be asleep).
                    </p>
                ) : (
                    <table className="mt-3 w-full text-left text-sm">
                        <thead className="text-neutral-500">
                            <tr>
                                <th className="border-b py-2">Statement</th>
                                <th className="border-b py-2">Calls</th>
                                <th className="border-b py-2">Total ms</th>
                                <th className="border-b py-2">Mean ms</th>
                            </tr>
                        </thead>
                        <tbody>
                            {slow_queries.queries.map((item, index) => (
                                <tr key={item.queryid ?? index}>
                                    <td className="border-b py-2 font-mono text-xs">
                                        {item.query?.slice(0, 180)}
                                    </td>
                                    <td className="border-b py-2">{item.calls ?? 0}</td>
                                    <td className="border-b py-2">{item.total_ms ?? 0}</td>
                                    <td className="border-b py-2">{item.mean_ms ?? 0}</td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Tables</h2>
                {tables.length === 0 ? (
                    <p className="mt-2 text-sm text-neutral-500">
                        No tables yet (or the database is asleep).
                    </p>
                ) : (
                    <table className="mt-3 w-full text-left text-sm">
                        <thead className="text-neutral-500">
                            <tr>
                                <th className="py-2">Table</th>
                                <th>Rows</th>
                                <th>Size</th>
                            </tr>
                        </thead>
                        <tbody>
                            {tables.map((entry) => (
                                <tr key={`${entry.schema}.${entry.table}`} className="border-b">
                                    <td className="py-2 font-mono text-xs">
                                        {entry.schema}.{entry.table}
                                    </td>
                                    <td>{entry.rows}</td>
                                    <td>{entry.size}</td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Extensions</h2>
                {extensions.length === 0 ? (
                    <p className="mt-2 text-sm text-neutral-500">
                        No extensions reported (or the database is asleep).
                    </p>
                ) : (
                    <table className="mt-3 w-full text-left text-sm">
                        <thead className="text-neutral-500">
                            <tr>
                                <th className="py-2">Extension</th>
                                <th>Version</th>
                            </tr>
                        </thead>
                        <tbody>
                            {extensions.map((extension) => (
                                <tr key={extension.name} className="border-b">
                                    <td className="py-2 font-mono text-xs">{extension.name}</td>
                                    <td>{extension.version}</td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Parameters</h2>
                {parameters.length === 0 ? (
                    <p className="mt-2 text-sm text-neutral-500">
                        No parameters reported (or the database is asleep).
                    </p>
                ) : (
                    <table className="mt-3 w-full text-left text-sm">
                        <thead className="text-neutral-500">
                            <tr>
                                <th className="py-2">Setting</th>
                                <th>Value</th>
                                <th>Source</th>
                                <th>Restart</th>
                                {can_manage_users ? <th></th> : null}
                            </tr>
                        </thead>
                        <tbody>
                            {parameters.map((parameter) => (
                                <tr key={parameter.name} className="border-b align-middle">
                                    <td className="py-2 font-mono text-xs">{parameter.name}</td>
                                    <td className="font-mono text-xs">
                                        {parameter.setting}
                                        {parameter.unit ? ` ${parameter.unit}` : ''}
                                    </td>
                                    <td className="text-xs">{parameter.source ?? '-'}</td>
                                    <td className="text-xs">
                                        {parameter.pending_restart ? (
                                            <span className="text-amber-700">restart pending</span>
                                        ) : parameter.requires_restart ? (
                                            <span className="text-neutral-500">requires restart</span>
                                        ) : (
                                            'reload'
                                        )}
                                    </td>
                                    {can_manage_users ? (
                                        <td className="py-2">
                                            <form
                                                method="post"
                                                action={`/databases/${resource.name}/parameters/${parameter.name}`}
                                                className="flex items-center gap-2"
                                            >
                                                <input type="hidden" name="_token" value={csrf_token} />
                                                <input
                                                    type="text"
                                                    name="value"
                                                    defaultValue={parameter.setting}
                                                    className="w-28 rounded border px-2 py-1 font-mono text-xs"
                                                />
                                                <button type="submit" className="text-xs underline">
                                                    Save
                                                </button>
                                            </form>
                                        </td>
                                    ) : null}
                                </tr>
                            ))}
                        </tbody>
                    </table>
                )}
            </section>

            {parameter_changes.length > 0 ? (
                <section className="mt-10">
                    <h2 className="text-xl font-semibold">Recent parameter changes</h2>
                    <table className="mt-3 w-full text-left text-sm">
                        <thead className="text-neutral-500">
                            <tr>
                                <th className="py-2">When</th>
                                <th>Actor</th>
                                <th>Change</th>
                            </tr>
                        </thead>
                        <tbody>
                            {parameter_changes.map((change, index) => (
                                <tr key={index} className="border-b">
                                    <td className="py-2 text-xs">{change.created_at}</td>
                                    <td className="text-xs">{change.actor}</td>
                                    <td className="font-mono text-xs">
                                        {change.metadata?.parameter ?? '-'} = {change.metadata?.value ?? '-'}
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </section>
            ) : null}

            {can_manage_users ? (
                <section className="mt-10">
                    <h2 className="text-xl font-semibold">Active queries</h2>
                    {activity.length === 0 ? (
                        <p className="mt-2 text-sm text-neutral-500">
                            No active queries (or the database is asleep).
                        </p>
                    ) : (
                        <table className="mt-3 w-full text-left text-sm">
                            <thead className="text-neutral-500">
                                <tr>
                                    <th className="py-2">Client</th>
                                    <th>State</th>
                                    <th>Wait</th>
                                    <th>Seconds</th>
                                    <th>Query</th>
                                    <th />
                                </tr>
                            </thead>
                            <tbody>
                                {activity.map((row, index) => (
                                    <tr key={`${row.client}-${index}`} className="border-b">
                                        <td className="py-2 font-mono text-xs">{row.client}</td>
                                        <td>{row.state}</td>
                                        <td>{row.wait_event || '-'}</td>
                                        <td>{row.seconds}</td>
                                        <td className="max-w-md truncate font-mono text-xs" title={row.query}>
                                            {row.query || '-'}
                                        </td>
                                        <td className="text-right">
                                            {row.pid ? (
                                                <form
                                                    method="post"
                                                    action={`/databases/${resource.name}/activity/${row.pid}/terminate`}
                                                    onSubmit={(event) => {
                                                        if (
                                                            !window.confirm(
                                                                `Terminate backend ${row.pid}? Its transaction will roll back.`,
                                                            )
                                                        ) {
                                                            event.preventDefault();
                                                        }
                                                    }}
                                                >
                                                    <input type="hidden" name="_token" value={csrf_token} />
                                                    <input type="hidden" name="confirm" value="true" />
                                                    <button type="submit" className="text-xs underline text-red-700">
                                                        Terminate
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
            ) : null}

            <form
                method="post"
                action={`/databases/${resource.name}/delete`}
                className="mt-10"
                onSubmit={(event) => {
                    if (!window.confirm(`Delete ${resource.name}?`)) {
                        event.preventDefault();
                    }
                }}
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <button type="submit" className="text-xs underline text-red-700">
                    Delete database
                </button>
            </form>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Edit</h2>
                <form
                    method="post"
                    action={`/databases/${resource.name}/update`}
                    className="mt-3 grid grid-cols-2 items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Storage (GB)</span>
                        <input
                            type="number"
                            name="storage_gb"
                            min={1}
                            defaultValue={spec.storageGb}
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Backup retention</span>
                        <input
                            type="number"
                            name="retention"
                            min={1}
                            max={100}
                            defaultValue={spec.retention ?? ''}
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="col-span-2 text-sm">
                        <span className="block text-neutral-500">Backup schedule (cron)</span>
                        <input
                            type="text"
                            name="backup_schedule"
                            defaultValue={spec.backupSchedule ?? ''}
                            placeholder="0 2 * * *"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="col-span-2 text-sm">
                        <span className="block text-neutral-500">
                            Sleep after idle (seconds, 0 to disable)
                        </span>
                        <input
                            type="number"
                            name="sleep_after_seconds"
                            min={0}
                            defaultValue={spec.sleepAfterSeconds ?? 0}
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="col-span-2 text-sm">
                        <span className="block text-neutral-500">
                            Read replicas (0–5, streaming copies behind{' '}
                            <code className="font-mono text-xs">{resource.name}-replica</code>)
                        </span>
                        <input
                            type="number"
                            name="read_replicas"
                            min={0}
                            max={5}
                            defaultValue={spec.readReplicas ?? 0}
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <button
                        type="submit"
                        className="col-span-2 w-fit rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Save
                    </button>
                </form>

                {(spec.readReplicas ?? 0) > 0 &&
                    (spec.promotedReplica === undefined || spec.promotedReplica === null) && (
                        <form
                            method="post"
                            action={`/databases/${resource.name}/promote-replica`}
                            className="mt-6 flex items-end gap-3"
                            onSubmit={(event) => {
                                if (
                                    !window.confirm(
                                        'Promote this replica and stop the current primary? This cannot be undone from the dashboard.',
                                    )
                                ) {
                                    event.preventDefault();
                                }
                            }}
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <label className="text-sm">
                                <span className="block text-neutral-500">Promote replica</span>
                                <input
                                    type="number"
                                    name="replica"
                                    min={0}
                                    max={Math.max(0, (spec.readReplicas ?? 1) - 1)}
                                    defaultValue={0}
                                    className="mt-1 rounded border px-3 py-2"
                                />
                            </label>
                            <label className="flex items-center gap-2 text-sm">
                                <input type="checkbox" name="confirm" value="true" required />
                                Confirm
                            </label>
                            <button
                                type="submit"
                                className="rounded-lg border px-3 py-2 text-sm font-medium text-red-700"
                            >
                                Promote replica
                            </button>
                        </form>
                    )}

                <form
                    method="post"
                    action={`/databases/${resource.name}/maintenance`}
                    className="mt-6 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Operation</span>
                        <select name="operation" className="mt-1 rounded border px-3 py-2">
                            <option value="vacuum">VACUUM (ANALYZE)</option>
                            <option value="analyze">ANALYZE</option>
                        </select>
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Table (optional)</span>
                        <input
                            type="text"
                            name="table"
                            placeholder="public.users"
                            className="mt-1 rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        Run maintenance
                    </button>
                </form>

                <form
                    method="post"
                    action={`/databases/${resource.name}/extensions`}
                    className="mt-6 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">
                            Extensions (comma-separated)
                        </span>
                        <input
                            type="text"
                            name="extensions"
                            defaultValue={(spec.extensions ?? []).join(', ')}
                            placeholder="vector, pgcrypto"
                            className="mt-1 rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <button
                        type="submit"
                        className="rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Save extensions
                    </button>
                </form>
            </section>
            <AuditTimeline entries={audit} csvHref={`/databases/${resource.name}/activity.csv`} auditHref={`/audit?subject_id=${encodeURIComponent(resource.name)}`} />
            <ResourceGrants
                kind="database"
                name={resource.name}
                grants={grants}
                canManage={can_manage_grants}
                csrfToken={csrf_token}
            />

            {can_manage_users ? (
                <section className="mt-10">
                    <h2 className="text-xl font-semibold">Database users</h2>
                    <p className="mt-1 text-sm text-neutral-500">
                        Extra logins with their own credentials. The URL contains the password, so
                        treat it as a secret.
                    </p>
                    <form
                        method="post"
                        action={`/databases/${resource.name}/users`}
                        className="mt-3 flex items-end gap-3"
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <label className="text-sm">
                            <span className="block text-neutral-500">Name</span>
                            <input
                                type="text"
                                name="name"
                                required
                                placeholder="reader"
                                className="mt-1 rounded border px-3 py-2 font-mono"
                            />
                        </label>
                        <label className="text-sm">
                            <span className="block text-neutral-500">Privileges</span>
                            <select name="privileges" defaultValue="read-only" className="mt-1 rounded border px-3 py-2">
                                <option value="read-only">read-only</option>
                                <option value="read-write">read-write</option>
                            </select>
                        </label>
                        <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                            Create user
                        </button>
                    </form>

                    {users.length === 0 ? (
                        <p className="mt-3 text-sm text-neutral-500">No extra users.</p>
                    ) : (
                        <table className="mt-4 w-full text-left text-sm">
                            <thead>
                                <tr>
                                    <th className="border-b py-2">Name</th>
                                    <th className="border-b py-2">Privileges</th>
                                    <th className="border-b py-2">URL</th>
                                    <th className="border-b py-2"></th>
                                </tr>
                            </thead>
                            <tbody>
                                {users.map((user) => (
                                    <tr key={user.name}>
                                        <td className="border-b py-2 font-mono text-xs">{user.name}</td>
                                        <td className="border-b py-2">{user.privileges}</td>
                                        <td className="border-b py-2 font-mono text-xs break-all">
                                            {user.url}
                                        </td>
                                        <td className="border-b py-2 text-right">
                                            <span className="inline-flex gap-3">
                                            <form
                                                method="post"
                                                action={`/databases/${resource.name}/users/${user.name}/rotate`}
                                                onSubmit={(event) => {
                                                    if (
                                                        !window.confirm(
                                                            `Rotate the password for ${user.name}? The old URL stops working.`,
                                                        )
                                                    ) {
                                                        event.preventDefault();
                                                    }
                                                }}
                                            >
                                                <input type="hidden" name="_token" value={csrf_token} />
                                                <button type="submit" className="text-xs underline">
                                                    Rotate
                                                </button>
                                            </form>
                                            <form
                                                method="post"
                                                action={`/databases/${resource.name}/users/${user.name}/delete`}
                                                onSubmit={(event) => {
                                                    if (!window.confirm(`Drop user ${user.name}?`)) {
                                                        event.preventDefault();
                                                    }
                                                }}
                                            >
                                                <input type="hidden" name="_token" value={csrf_token} />
                                                <button type="submit" className="text-xs text-red-700 underline">
                                                    Drop
                                                </button>
                                            </form>
                                            </span>
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    )}
                </section>
            ) : null}
        </main>
    );
}
