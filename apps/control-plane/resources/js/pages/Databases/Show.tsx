import { Link } from '@inertiajs/react';

import AuditTimeline, { type AuditEntry } from '../../components/AuditTimeline';
import ResourceGrants from '../../components/ResourceGrants';
import { Icon } from '../../components/icons';
import {
    Badge,
    Field,
    Input,
    Page,
    Panel,
    PanelHeader,
    Select,
} from '../../components/ui';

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
        <Page>
            <div className="ui-crumbs">
                <Link className="ui-link" href="/">
                    Applications
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">{resource.name}</span>
            </div>

            <div className="ui-page-header">
                <div className="ui-page-header-copy">
                    <p className="ui-eyebrow">Database</p>
                    <h1 className="ui-title">{resource.name}</h1>
                    <p className="ui-subtitle">
                        {spec.engine} {spec.version}
                        {spec.external && spec.externalProvider
                            ? ` · ${spec.externalProvider}`
                            : ''}{' '}
                        ·{' '}
                        {status?.sleeping ? 'asleep' : status?.ready ? 'ready' : 'provisioning'}
                        {status?.host ? ` · ${status.host}:${status.port}` : ''}
                    </p>
                </div>
                <div className="ui-actions">
                    <Link
                        href={`/databases/${resource.name}/backups`}
                        className="ui-btn ui-btn-secondary"
                    >
                        Backups
                    </Link>
                    <form
                        method="post"
                        action={`/databases/${resource.name}/${spec.paused ? 'resume' : 'pause'}`}
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <button type="submit" className="ui-btn ui-btn-secondary">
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
                        <button type="submit" className="ui-btn ui-btn-secondary">
                            Restart
                        </button>
                    </form>
                </div>
            </div>

            <div className="flex flex-col gap-5">
                <Panel>
                    <PanelHeader
                        title="Configuration"
                        description="Provisioned storage, backups, sleep, and replicas."
                    />
                    <div className="ui-panel-body">
                        <dl className="ui-kv">
                            {spec.external ? (
                                <>
                                    <dt>Provider</dt>
                                    <dd className="ui-mono">
                                        {spec.externalProvider ?? 'generic'}
                                    </dd>
                                </>
                            ) : null}
                            <dt>Storage</dt>
                            <dd>{spec.storageGb} GB</dd>
                            <dt>Extensions</dt>
                            <dd className="ui-mono">
                                {(spec.extensions ?? []).join(', ') || 'none'}
                            </dd>
                            <dt>Backup retention</dt>
                            <dd>{spec.retention ?? 'platform default'}</dd>
                            <dt>Backup schedule</dt>
                            <dd className="ui-mono">{spec.backupSchedule ?? 'not scheduled'}</dd>
                            <dt>Paused</dt>
                            <dd>{spec.paused ? 'yes' : 'no'}</dd>
                            <dt>Read replicas</dt>
                            <dd>
                                {status?.readReplicasReady ?? 0}/{spec.readReplicas ?? 0} ready
                            </dd>
                            {spec.promotedReplica !== undefined &&
                                spec.promotedReplica !== null && (
                                    <>
                                        <dt>Promoted replica</dt>
                                        <dd>
                                            #{spec.promotedReplica} ·{' '}
                                            {status?.promotionPhase ?? 'pending'}
                                        </dd>
                                    </>
                                )}
                        </dl>
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader title="Live stats" />
                    <div className="ui-panel-body">
                        {stats ? (
                            <dl className="ui-kv">
                                <dt>Size</dt>
                                <dd>{(stats.size_bytes / 1024 / 1024).toFixed(1)} MB</dd>
                                <dt>Connections</dt>
                                <dd>
                                    {stats.connections} ({stats.active_connections} active)
                                </dd>
                                <dt>Tables</dt>
                                <dd>{stats.tables}</dd>
                                <dt>Cache hit</dt>
                                <dd>{stats.cache_hit_percent}%</dd>
                                <dt>Uptime</dt>
                                <dd>{stats.uptime_seconds}s</dd>
                                <dt>Replicas</dt>
                                <dd>
                                    {stats.replicas}
                                    {stats.replicas > 0
                                        ? ` (${stats.replica_lag_bytes} bytes lag)`
                                        : ''}
                                </dd>
                            </dl>
                        ) : (
                            <p className="ui-help">
                                Unavailable (the database may be asleep).
                            </p>
                        )}
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Slow queries"
                        description="Top statements by total execution time (`pg_stat_statements`)."
                        actions={
                            <>
                                <a
                                    href={`/databases/${resource.name}/slow-queries/export?limit=20`}
                                    className="ui-btn ui-btn-secondary ui-btn-sm"
                                >
                                    <Icon name="download" />
                                    Download slow queries CSV
                                </a>
                                <form
                                    method="post"
                                    action={`/databases/${resource.name}/slow-queries/reset`}
                                    onSubmit={(event) => {
                                        if (
                                            !window.confirm(
                                                'Clear all collected statement statistics?',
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
                                        className="ui-btn ui-btn-danger ui-btn-sm"
                                    >
                                        Reset slow-query stats
                                    </button>
                                </form>
                            </>
                        }
                    />
                    <div className="ui-panel-body">
                        {!slow_queries || slow_queries.queries.length === 0 ? (
                            <p className="ui-help">
                                No statements recorded yet (the database may be asleep).
                            </p>
                        ) : (
                            <div className="ui-table-wrap">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>Statement</th>
                                            <th>Calls</th>
                                            <th>Total ms</th>
                                            <th>Mean ms</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {slow_queries.queries.map((item, index) => (
                                            <tr key={item.queryid ?? index}>
                                                <td className="ui-mono max-w-md">
                                                    {item.query?.slice(0, 180)}
                                                </td>
                                                <td>{item.calls ?? 0}</td>
                                                <td>{item.total_ms ?? 0}</td>
                                                <td>{item.mean_ms ?? 0}</td>
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            </div>
                        )}
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader title="Tables" />
                    <div className="ui-panel-body">
                        {tables.length === 0 ? (
                            <p className="ui-help">
                                No tables yet (or the database is asleep).
                            </p>
                        ) : (
                            <div className="ui-table-wrap">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>Table</th>
                                            <th>Rows</th>
                                            <th>Size</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {tables.map((entry) => (
                                            <tr key={`${entry.schema}.${entry.table}`}>
                                                <td className="ui-mono">
                                                    {entry.schema}.{entry.table}
                                                </td>
                                                <td>{entry.rows}</td>
                                                <td>{entry.size}</td>
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            </div>
                        )}
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader title="Extensions" />
                    <div className="ui-panel-body">
                        {extensions.length === 0 ? (
                            <p className="ui-help">
                                No extensions reported (or the database is asleep).
                            </p>
                        ) : (
                            <div className="ui-table-wrap">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>Extension</th>
                                            <th>Version</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {extensions.map((extension) => (
                                            <tr key={extension.name}>
                                                <td className="ui-mono">{extension.name}</td>
                                                <td>{extension.version}</td>
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            </div>
                        )}
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader title="Parameters" />
                    <div className="ui-panel-body">
                        {parameters.length === 0 ? (
                            <p className="ui-help">
                                No parameters reported (or the database is asleep).
                            </p>
                        ) : (
                            <div className="ui-table-wrap">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>Setting</th>
                                            <th>Value</th>
                                            <th>Source</th>
                                            <th>Restart</th>
                                            {can_manage_users ? <th></th> : null}
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {parameters.map((parameter) => (
                                            <tr key={parameter.name}>
                                                <td className="ui-mono">{parameter.name}</td>
                                                <td className="ui-mono">
                                                    {parameter.setting}
                                                    {parameter.unit ? ` ${parameter.unit}` : ''}
                                                </td>
                                                <td className="text-xs">
                                                    {parameter.source ?? '-'}
                                                </td>
                                                <td className="whitespace-nowrap text-xs">
                                                    {parameter.pending_restart ? (
                                                        <Badge tone="warning">
                                                            restart pending
                                                        </Badge>
                                                    ) : parameter.requires_restart ? (
                                                        <span className="text-[var(--ink-muted)]">
                                                            requires restart
                                                        </span>
                                                    ) : (
                                                        'reload'
                                                    )}
                                                </td>
                                                {can_manage_users ? (
                                                    <td className="text-right">
                                                        <form
                                                            method="post"
                                                            action={`/databases/${resource.name}/parameters/${parameter.name}`}
                                                            className="flex items-center justify-end gap-2 whitespace-nowrap"
                                                        >
                                                            <input
                                                                type="hidden"
                                                                name="_token"
                                                                value={csrf_token}
                                                            />
                                                            <input
                                                                type="text"
                                                                name="value"
                                                                defaultValue={parameter.setting}
                                                                className="ui-input ui-input-mono"
                                                                style={{
                                                                    width: 112,
                                                                    height: 30,
                                                                    minHeight: 30,
                                                                    padding: '0 9px',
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
                                                ) : null}
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            </div>
                        )}
                    </div>
                </Panel>

                {parameter_changes.length > 0 ? (
                    <Panel>
                        <PanelHeader title="Recent parameter changes" />
                        <div className="ui-panel-body">
                            <div className="ui-table-wrap">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>When</th>
                                            <th>Actor</th>
                                            <th>Change</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {parameter_changes.map((change, index) => (
                                            <tr key={index}>
                                                <td className="whitespace-nowrap text-xs">
                                                    {change.created_at}
                                                </td>
                                                <td className="text-xs">{change.actor}</td>
                                                <td className="ui-mono">
                                                    {change.metadata?.parameter ?? '-'} ={' '}
                                                    {change.metadata?.value ?? '-'}
                                                </td>
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            </div>
                        </div>
                    </Panel>
                ) : null}

                {can_manage_users ? (
                    <Panel>
                        <PanelHeader title="Active queries" />
                        <div className="ui-panel-body">
                            {activity.length === 0 ? (
                                <p className="ui-help">
                                    No active queries (or the database is asleep).
                                </p>
                            ) : (
                                <div className="ui-table-wrap">
                                    <table className="ui-table">
                                        <thead>
                                            <tr>
                                                <th>Client</th>
                                                <th>State</th>
                                                <th>Wait</th>
                                                <th>Seconds</th>
                                                <th>Query</th>
                                                <th />
                                            </tr>
                                        </thead>
                                        <tbody>
                                            {activity.map((row, index) => (
                                                <tr key={`${row.client}-${index}`}>
                                                    <td className="ui-mono">{row.client}</td>
                                                    <td>{row.state}</td>
                                                    <td>{row.wait_event || '-'}</td>
                                                    <td>{row.seconds}</td>
                                                    <td
                                                        className="ui-mono max-w-md truncate"
                                                        title={row.query}
                                                    >
                                                        {row.query || '-'}
                                                    </td>
                                                    <td className="text-right">
                                                        {row.pid ? (
                                                            <form
                                                                method="post"
                                                                action={`/databases/${resource.name}/activity/${row.pid}/terminate`}
                                                                className="inline-flex items-center justify-end gap-2 whitespace-nowrap"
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
                                                                    Terminate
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
                ) : null}

                <Panel style={{ borderColor: 'rgba(255,107,107,.22)' }}>
                    <PanelHeader
                        title="Danger zone"
                        description="Deleting this database removes its data, users, and backups."
                    />
                    <form
                        method="post"
                        action={`/databases/${resource.name}/delete`}
                        onSubmit={(event) => {
                            if (!window.confirm(`Delete ${resource.name}?`)) {
                                event.preventDefault();
                            }
                        }}
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <div className="ui-panel-footer">
                            <span className="ui-help">This cannot be undone.</span>
                            <button type="submit" className="ui-btn ui-btn-danger">
                                Delete database
                            </button>
                        </div>
                    </form>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Edit"
                        description="Resize storage, configure backups, sleep after idle, and set read replicas."
                    />
                    <form method="post" action={`/databases/${resource.name}/update`}>
                        <input type="hidden" name="_token" value={csrf_token} />
                        <div className="ui-panel-body">
                            <div className="ui-form-grid">
                                <Field label="Storage (GB)">
                                    <Input
                                        type="number"
                                        name="storage_gb"
                                        min={1}
                                        defaultValue={spec.storageGb}
                                    />
                                </Field>
                                <Field label="Backup retention">
                                    <Input
                                        type="number"
                                        name="retention"
                                        min={1}
                                        max={100}
                                        defaultValue={spec.retention ?? ''}
                                    />
                                </Field>
                                <Field
                                    label="Backup schedule (cron)"
                                    className="ui-field-span"
                                >
                                    <Input
                                        type="text"
                                        name="backup_schedule"
                                        defaultValue={spec.backupSchedule ?? ''}
                                        placeholder="0 2 * * *"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field
                                    label="Sleep after idle (seconds, 0 to disable)"
                                    className="ui-field-span"
                                >
                                    <Input
                                        type="number"
                                        name="sleep_after_seconds"
                                        min={0}
                                        defaultValue={spec.sleepAfterSeconds ?? 0}
                                    />
                                </Field>
                                <Field
                                    label={
                                        <>
                                            Read replicas (0–5, streaming copies behind{' '}
                                            <code className="ui-mono">
                                                {resource.name}-replica
                                            </code>
                                            )
                                        </>
                                    }
                                    className="ui-field-span"
                                >
                                    <Input
                                        type="number"
                                        name="read_replicas"
                                        min={0}
                                        max={5}
                                        defaultValue={spec.readReplicas ?? 0}
                                    />
                                </Field>
                            </div>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">
                                Changes apply to the database resource on save.
                            </span>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Save
                            </button>
                        </div>
                    </form>
                </Panel>

                {(spec.readReplicas ?? 0) > 0 &&
                    (spec.promotedReplica === undefined || spec.promotedReplica === null) && (
                        <Panel>
                            <PanelHeader
                                title="Promote replica"
                                description="Promote a streaming replica and stop the current primary."
                            />
                            <form
                                method="post"
                                action={`/databases/${resource.name}/promote-replica`}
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
                                <div className="ui-panel-body">
                                    <div className="ui-form-grid">
                                        <Field label="Promote replica">
                                            <Input
                                                type="number"
                                                name="replica"
                                                min={0}
                                                max={Math.max(0, (spec.readReplicas ?? 1) - 1)}
                                                defaultValue={0}
                                            />
                                        </Field>
                                        <div className="flex items-end">
                                            <label className="ui-checkbox-row pb-2">
                                                <input
                                                    type="checkbox"
                                                    name="confirm"
                                                    value="true"
                                                    required
                                                />
                                                <span>Confirm</span>
                                            </label>
                                        </div>
                                    </div>
                                </div>
                                <div className="ui-panel-footer">
                                    <span className="ui-help">
                                        This cannot be undone from the dashboard.
                                    </span>
                                    <button type="submit" className="ui-btn ui-btn-danger">
                                        Promote replica
                                    </button>
                                </div>
                            </form>
                        </Panel>
                    )}

                <Panel>
                    <PanelHeader
                        title="Maintenance"
                        description="Run VACUUM or ANALYZE against the database or a single table."
                    />
                    <form method="post" action={`/databases/${resource.name}/maintenance`}>
                        <input type="hidden" name="_token" value={csrf_token} />
                        <div className="ui-panel-body">
                            <div className="ui-form-grid">
                                <Field label="Operation">
                                    <Select name="operation">
                                        <option value="vacuum">VACUUM (ANALYZE)</option>
                                        <option value="analyze">ANALYZE</option>
                                    </Select>
                                </Field>
                                <Field label="Table (optional)">
                                    <Input
                                        type="text"
                                        name="table"
                                        placeholder="public.users"
                                        className="ui-input-mono"
                                    />
                                </Field>
                            </div>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">
                                Leave the table blank to run against the whole database.
                            </span>
                            <button type="submit" className="ui-btn ui-btn-secondary">
                                Run maintenance
                            </button>
                        </div>
                    </form>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Extensions"
                        description="Comma-separated PostgreSQL extensions to enable."
                    />
                    <form method="post" action={`/databases/${resource.name}/extensions`}>
                        <input type="hidden" name="_token" value={csrf_token} />
                        <div className="ui-panel-body">
                            <Field label="Extensions (comma-separated)">
                                <Input
                                    type="text"
                                    name="extensions"
                                    defaultValue={(spec.extensions ?? []).join(', ')}
                                    placeholder="vector, pgcrypto"
                                    className="ui-input-mono"
                                />
                            </Field>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">
                                Extensions are installed when the database reconciles.
                            </span>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Save extensions
                            </button>
                        </div>
                    </form>
                </Panel>
            </div>

            <AuditTimeline
                entries={audit}
                csvHref={`/databases/${resource.name}/activity.csv`}
                auditHref={`/audit?subject_id=${encodeURIComponent(resource.name)}`}
            />
            <ResourceGrants
                kind="database"
                name={resource.name}
                grants={grants}
                canManage={can_manage_grants}
                csrfToken={csrf_token}
            />

            {can_manage_users ? (
                <Panel className="mt-10">
                    <PanelHeader
                        title="Database users"
                        description="Extra logins with their own credentials. The URL contains the password, so treat it as a secret."
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        <form
                            method="post"
                            action={`/databases/${resource.name}/users`}
                            className="flex flex-wrap items-end gap-3"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <Field label="Name" className="min-w-[180px] flex-1">
                                <Input
                                    type="text"
                                    name="name"
                                    required
                                    placeholder="reader"
                                    className="ui-input-mono"
                                />
                            </Field>
                            <Field label="Privileges" className="w-44">
                                <Select name="privileges" defaultValue="read-only">
                                    <option value="read-only">read-only</option>
                                    <option value="read-write">read-write</option>
                                </Select>
                            </Field>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Create user
                            </button>
                        </form>

                        {users.length === 0 ? (
                            <p className="ui-help">No extra users.</p>
                        ) : (
                            <div className="ui-table-wrap">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>Name</th>
                                            <th>Privileges</th>
                                            <th>URL</th>
                                            <th></th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {users.map((user) => (
                                            <tr key={user.name}>
                                                <td className="ui-mono">{user.name}</td>
                                                <td>{user.privileges}</td>
                                                <td className="ui-mono break-all">{user.url}</td>
                                                <td className="text-right">
                                                    <div className="flex items-center justify-end gap-2 whitespace-nowrap">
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
                                                            <input
                                                                type="hidden"
                                                                name="_token"
                                                                value={csrf_token}
                                                            />
                                                            <button
                                                                type="submit"
                                                                className="ui-btn ui-btn-secondary ui-btn-sm"
                                                            >
                                                                Rotate
                                                            </button>
                                                        </form>
                                                        <form
                                                            method="post"
                                                            action={`/databases/${resource.name}/users/${user.name}/delete`}
                                                            onSubmit={(event) => {
                                                                if (
                                                                    !window.confirm(
                                                                        `Drop user ${user.name}?`,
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
                                                                Drop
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
        </Page>
    );
}
