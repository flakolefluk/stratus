import { Link } from '@inertiajs/react';

import AuditTimeline, { type AuditEntry } from '../../components/AuditTimeline';
import ResourceGrants from '../../components/ResourceGrants';
import { Icon } from '../../components/icons';
import { Alert, Field, Input, Page, Panel, PanelHeader } from '../../components/ui';

type Resource = {
    name: string;
    spec: Record<string, any>;
    status: Record<string, any> | null;
};

type Sample = { keys: number; memory_bytes: number; connected_clients: number; sampled_at: string };

function CacheSparkline({ samples }: { samples: Sample[] }) {
    if (samples.length === 0) {
        return (
            <p className="ui-help">No samples yet; sampling runs every five minutes.</p>
        );
    }

    const max = Math.max(...samples.map((sample) => sample.keys), 1);
    const width = 600;
    const height = 80;
    const points = samples
        .map((sample, index) => {
            const x = samples.length === 1 ? 0 : (index / (samples.length - 1)) * width;
            const y = height - (sample.keys / max) * height;
            return `${x},${y}`;
        })
        .join(' ');

    return (
        <div className="mt-2">
            <svg
                viewBox={`0 0 ${width} ${height}`}
                className="h-24 w-full text-[var(--accent)]"
            >
                <polyline fill="none" stroke="currentColor" strokeWidth="2" points={points} />
            </svg>
            <p className="text-xs text-[var(--ink-muted)]">
                peak {max} key(s) · {samples.length} sample(s) in the last 24h
            </p>
        </div>
    );
}

export default function CacheShow({
    resource,
    grants,
    can_manage_grants,
    stats,
    keys,
    pattern,
    value,
    history,
    audit,
    csrf_token,
}: {
    resource: Resource;
    keys: { key: string; type: string; ttl_seconds: number }[];
    pattern: string;
    value: {
        key: string;
        type: string;
        ttl_seconds: number;
        exists: boolean;
        truncated: boolean;
        value: string;
    } | null;
    history: { samples: Sample[] };
    audit: AuditEntry[];
    stats: {
        memory_human: string | null;
        keys: number;
        connected_clients: number;
        commands_processed: number;
        keyspace_hits: number;
        keyspace_misses: number;
        uptime_seconds: number;
    } | null;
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

    if (spec.external) {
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
                        <p className="ui-eyebrow">External cache</p>
                        <h1 className="ui-title">{resource.name}</h1>
                        <p className="ui-subtitle">
                            external redis
                            {spec.externalProvider ? ` (${spec.externalProvider})` : ''} ·{' '}
                            {spec.externalHost ?? '?'}:{spec.externalPort ?? '?'} ·{' '}
                            {status?.ready ? 'ready' : 'attached'}
                        </p>
                    </div>
                </div>

                <div className="flex flex-col gap-5">
                    <Panel>
                        <PanelHeader
                            title="Connection"
                            description="External Redis details referenced by applications."
                        />
                        <div className="ui-panel-body">
                            <dl className="ui-kv">
                                <dt>Provider</dt>
                                <dd className="ui-mono">{spec.externalProvider ?? 'generic'}</dd>
                                <dt>Host</dt>
                                <dd className="ui-mono">{spec.externalHost ?? '?'}</dd>
                                <dt>Port</dt>
                                <dd className="ui-mono">{spec.externalPort ?? '?'}</dd>
                                <dt>Connection URL</dt>
                                <dd>
                                    stored in the{' '}
                                    <span className="ui-mono">{resource.name}-env</span> Secret
                                </dd>
                            </dl>
                        </div>
                    </Panel>

                    <Alert>
                        Stratus does not run or inspect this cache. Pause, restart, stats, and key
                        management are available only for managed caches.
                    </Alert>

                    <Panel style={{ borderColor: 'rgba(255,107,107,.22)' }}>
                        <PanelHeader
                            title="Danger zone"
                            description="Detaching removes this cache from the control plane without touching the external Redis instance."
                        />
                        <form
                            method="post"
                            action={`/caches/${resource.name}/delete`}
                            onSubmit={(event) => {
                                if (!window.confirm(`Detach ${resource.name}?`)) {
                                    event.preventDefault();
                                }
                            }}
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <div className="ui-panel-footer">
                                <span className="ui-help">This cannot be undone.</span>
                                <button type="submit" className="ui-btn ui-btn-danger">
                                    Detach cache
                                </button>
                            </div>
                        </form>
                    </Panel>
                </div>

                <AuditTimeline
                    entries={audit}
                    csvHref={`/caches/${resource.name}/activity.csv`}
                    auditHref={`/audit?subject_id=${encodeURIComponent(resource.name)}`}
                />
                <ResourceGrants
                    kind="cache"
                    name={resource.name}
                    grants={grants}
                    canManage={can_manage_grants}
                    csrfToken={csrf_token}
                />
            </Page>
        );
    }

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
                    <p className="ui-eyebrow">Cache</p>
                    <h1 className="ui-title">{resource.name}</h1>
                    <p className="ui-subtitle">
                        {status?.sleeping ? 'asleep' : status?.ready ? 'ready' : 'provisioning'}
                        {status?.host ? ` · ${status.host}:${status.port}` : ''}
                        {spec.paused ? ' · paused' : ''}
                    </p>
                </div>
                <div className="ui-actions">
                    <form
                        method="post"
                        action={`/caches/${resource.name}/${spec.paused ? 'resume' : 'pause'}`}
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <button type="submit" className="ui-btn ui-btn-secondary">
                            {spec.paused ? 'Resume' : 'Pause'}
                        </button>
                    </form>
                    <form
                        method="post"
                        action={`/caches/${resource.name}/restart`}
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
                        description="Provisioned cache size and eviction behavior."
                    />
                    <div className="ui-panel-body">
                        <dl className="ui-kv">
                            <dt>Size</dt>
                            <dd>{spec.sizeMb} MB</dd>
                            <dt>Eviction policy</dt>
                            <dd className="ui-mono">{spec.evictionPolicy}</dd>
                        </dl>
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Edit"
                        description="Resize the cache, change eviction policy, or configure sleep after idle."
                    />
                    <form method="post" action={`/caches/${resource.name}/update`}>
                        <input type="hidden" name="_token" value={csrf_token} />
                        <div className="ui-panel-body">
                            <div className="ui-form-grid">
                                <Field label="Size (MB)">
                                    <Input
                                        type="number"
                                        name="size_mb"
                                        min={250}
                                        defaultValue={spec.sizeMb}
                                    />
                                </Field>
                                <Field label="Eviction policy">
                                    <Input
                                        type="text"
                                        name="eviction_policy"
                                        defaultValue={spec.evictionPolicy}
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
                            </div>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">
                                Changes apply to the cache resource on save.
                            </span>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Save
                            </button>
                        </div>
                    </form>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Live stats"
                        description="Auto-upsize: after three samples at or above 90% of the size limit, the five-minute check raises the cache by 50% (maximum 8 GB)."
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        {stats ? (
                            <dl className="ui-kv">
                                <dt>Memory</dt>
                                <dd>{stats.memory_human ?? '-'}</dd>
                                <dt>Keys</dt>
                                <dd>{stats.keys}</dd>
                                <dt>Clients</dt>
                                <dd>{stats.connected_clients}</dd>
                                <dt>Commands</dt>
                                <dd>{stats.commands_processed}</dd>
                                <dt>Hits / misses</dt>
                                <dd>
                                    {stats.keyspace_hits} / {stats.keyspace_misses}
                                </dd>
                                <dt>Uptime</dt>
                                <dd>{stats.uptime_seconds}s</dd>
                            </dl>
                        ) : (
                            <p className="ui-help">Unavailable (the cache may be asleep).</p>
                        )}
                        <form
                            method="post"
                            action={`/caches/${resource.name}/flush`}
                            className="border-t border-white/8 pt-4"
                            onSubmit={(event) => {
                                if (
                                    !window.confirm(`Flush all keys in ${resource.name}?`)
                                ) {
                                    event.preventDefault();
                                }
                            }}
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <button type="submit" className="ui-btn ui-btn-danger">
                                Flush cache
                            </button>
                        </form>
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader title="Keys (24h)" />
                    <div className="ui-panel-body">
                        <CacheSparkline samples={history.samples} />
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Keys"
                        actions={
                            <a
                                className="ui-btn ui-btn-secondary ui-btn-sm"
                                href={`/caches/${resource.name}/keys/export?pattern=${encodeURIComponent(pattern)}&limit=500`}
                            >
                                <Icon name="download" />
                                Download keys CSV
                            </a>
                        }
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        {value ? (
                            <div className="ui-panel-subtle p-4">
                                <div className="flex flex-wrap items-center justify-between gap-3">
                                    <p className="ui-mono text-[var(--ink-soft)]">
                                        {value.key} · {value.type} ·{' '}
                                        {value.ttl_seconds < 0
                                            ? 'no ttl'
                                            : `${value.ttl_seconds}s`}
                                        {value.truncated ? ' · truncated' : ''}
                                    </p>
                                    <Link
                                        className="ui-btn ui-btn-ghost ui-btn-sm"
                                        href={`/caches/${resource.name}?pattern=${encodeURIComponent(pattern)}`}
                                    >
                                        Close
                                    </Link>
                                </div>
                                <pre className="mt-2 max-h-64 overflow-auto text-xs">
                                    {value.exists
                                        ? value.value || '(empty)'
                                        : '(key no longer exists)'}
                                </pre>
                            </div>
                        ) : null}

                        <form
                            method="get"
                            action={`/caches/${resource.name}`}
                            className="flex flex-wrap items-end gap-3"
                        >
                            <Field label="Pattern" className="min-w-[220px] flex-1">
                                <Input
                                    type="text"
                                    name="pattern"
                                    defaultValue={pattern}
                                    className="ui-input-mono"
                                />
                            </Field>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Search
                            </button>
                        </form>

                        {keys.length === 0 ? (
                            <p className="ui-help">No keys matched.</p>
                        ) : (
                            <div className="ui-table-wrap">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>Key</th>
                                            <th>Type</th>
                                            <th>TTL</th>
                                            <th className="text-right">Actions</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {keys.map((entry) => (
                                            <tr key={entry.key}>
                                                <td className="ui-mono">{entry.key}</td>
                                                <td>{entry.type}</td>
                                                <td className="whitespace-nowrap">
                                                    {entry.ttl_seconds < 0
                                                        ? 'none'
                                                        : `${entry.ttl_seconds}s`}
                                                </td>
                                                <td className="text-right">
                                                    <div className="flex items-center justify-end gap-2 whitespace-nowrap">
                                                        <Link
                                                            className="ui-btn ui-btn-secondary ui-btn-sm"
                                                            href={`/caches/${resource.name}?pattern=${encodeURIComponent(pattern)}&key=${encodeURIComponent(entry.key)}`}
                                                        >
                                                            View
                                                        </Link>
                                                        <form
                                                            method="post"
                                                            action={`/caches/${resource.name}/keys/delete`}
                                                            onSubmit={(event) => {
                                                                if (
                                                                    !window.confirm(
                                                                        `Delete ${entry.key}?`,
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
                                                                name="key"
                                                                value={entry.key}
                                                            />
                                                            <button
                                                                type="submit"
                                                                className="ui-btn ui-btn-danger ui-btn-sm"
                                                            >
                                                                Delete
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

                <Panel>
                    <PanelHeader
                        title="Delete by pattern"
                        description={
                            <>
                                Delete up to 1,000 keys matching a glob pattern. A bare{' '}
                                <code className="ui-mono">*</code> is rejected; use Flush for
                                everything.
                            </>
                        }
                    />
                    <form
                        method="post"
                        action={`/caches/${resource.name}/keys/delete-pattern`}
                        onSubmit={(event) => {
                            if (!window.confirm('Delete every key matching this pattern?')) {
                                event.preventDefault();
                            }
                        }}
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <div className="ui-panel-body">
                            <div className="ui-form-grid">
                                <Field label="Pattern">
                                    <Input
                                        type="text"
                                        name="pattern"
                                        required
                                        placeholder="session:*"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="Limit">
                                    <Input
                                        type="number"
                                        name="limit"
                                        min={1}
                                        max={1000}
                                        defaultValue={500}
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
                                A bare * is rejected; use Flush to clear the whole cache.
                            </span>
                            <button type="submit" className="ui-btn ui-btn-danger">
                                Delete matching keys
                            </button>
                        </div>
                    </form>
                </Panel>

                <Panel style={{ borderColor: 'rgba(255,107,107,.22)' }}>
                    <PanelHeader
                        title="Danger zone"
                        description="Deleting this cache removes its keys and configuration."
                    />
                    <form
                        method="post"
                        action={`/caches/${resource.name}/delete`}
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
                                Delete cache
                            </button>
                        </div>
                    </form>
                </Panel>
            </div>

            <AuditTimeline
                entries={audit}
                csvHref={`/caches/${resource.name}/activity.csv`}
                auditHref={`/audit?subject_id=${encodeURIComponent(resource.name)}`}
            />
            <ResourceGrants
                kind="cache"
                name={resource.name}
                grants={grants}
                canManage={can_manage_grants}
                csrfToken={csrf_token}
            />
        </Page>
    );
}
