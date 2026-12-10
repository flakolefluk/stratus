import AuditTimeline, { type AuditEntry } from "../../components/AuditTimeline";
import ResourceGrants from "../../components/ResourceGrants";

type Resource = {
    name: string;
    spec: Record<string, any>;
    status: Record<string, any> | null;
};

type Sample = { keys: number; memory_bytes: number; connected_clients: number; sampled_at: string };

function CacheSparkline({ samples }: { samples: Sample[] }) {
    if (samples.length === 0) {
        return <p className="mt-2 text-sm text-neutral-500">No samples yet; sampling runs every five minutes.</p>;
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
            <svg viewBox={`0 0 ${width} ${height}`} className="h-24 w-full">
                <polyline fill="none" stroke="currentColor" strokeWidth="2" points={points} />
            </svg>
            <p className="text-xs text-neutral-500">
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
            <main className="mx-auto max-w-3xl p-8">
                <a className="text-sm underline" href="/">
                    Applications
                </a>

                <h1 className="mt-4 text-3xl font-semibold">{resource.name}</h1>
                <p className="mt-1 text-sm text-neutral-500">
                    external redis · {spec.externalHost ?? '?'}:{spec.externalPort ?? '?'} ·{' '}
                    {status?.ready ? 'ready' : 'attached'}
                </p>

                <dl className="mt-8 grid grid-cols-2 gap-4 text-sm">
                    <dt className="text-neutral-500">Host</dt>
                    <dd className="font-mono text-xs">{spec.externalHost ?? '?'}</dd>
                    <dt className="text-neutral-500">Port</dt>
                    <dd className="font-mono text-xs">{spec.externalPort ?? '?'}</dd>
                    <dt className="text-neutral-500">Connection URL</dt>
                    <dd>stored in the <span className="font-mono text-xs">{resource.name}-env</span> Secret</dd>
                </dl>

                <p className="mt-6 text-sm text-neutral-500">
                    Stratus does not run or inspect this cache. Pause, restart, stats, and key
                    management are available only for managed caches.
                </p>

                <form
                    method="post"
                    action={`/caches/${resource.name}/delete`}
                    className="mt-10"
                    onSubmit={(event) => {
                        if (!window.confirm(`Detach ${resource.name}?`)) {
                            event.preventDefault();
                        }
                    }}
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <button type="submit" className="text-xs underline text-red-700">
                        Detach cache
                    </button>
                </form>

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
            </main>
        );
    }

    return (
        <main className="mx-auto max-w-3xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>

            <h1 className="mt-4 text-3xl font-semibold">{resource.name}</h1>
            <p className="mt-1 text-sm text-neutral-500">
                {status?.sleeping ? 'asleep' : status?.ready ? 'ready' : 'provisioning'}
                {status?.host ? ` · ${status.host}:${status.port}` : ''}
                {spec.paused ? ' · paused' : ''}
            </p>

            <div className="mt-4 flex gap-4 text-sm">
                <form method="post" action={`/caches/${resource.name}/${spec.paused ? 'resume' : 'pause'}`}>
                    <input type="hidden" name="_token" value={csrf_token} />
                    <button type="submit" className="underline">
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
                    <button type="submit" className="underline">
                        Restart
                    </button>
                </form>
            </div>

            <dl className="mt-8 grid grid-cols-2 gap-4 text-sm">
                <dt className="text-neutral-500">Size</dt>
                <dd>{spec.sizeMb} MB</dd>
                <dt className="text-neutral-500">Eviction policy</dt>
                <dd className="font-mono text-xs">{spec.evictionPolicy}</dd>
            </dl>

            <form
                method="post"
                action={`/caches/${resource.name}/delete`}
                className="mt-10"
                onSubmit={(event) => {
                    if (!window.confirm(`Delete ${resource.name}?`)) {
                        event.preventDefault();
                    }
                }}
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <button type="submit" className="text-xs underline text-red-700">
                    Delete cache
                </button>
            </form>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Edit</h2>
                <form
                    method="post"
                    action={`/caches/${resource.name}/update`}
                    className="mt-3 grid grid-cols-2 items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Size (MB)</span>
                        <input
                            type="number"
                            name="size_mb"
                            min={250}
                            defaultValue={spec.sizeMb}
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Eviction policy</span>
                        <input
                            type="text"
                            name="eviction_policy"
                            defaultValue={spec.evictionPolicy}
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
                    <button
                        type="submit"
                        className="col-span-2 w-fit rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Save
                    </button>
                </form>
            </section>
            <section className="mt-10">
                <h2 className="text-xl font-semibold">Live stats</h2>
                <p className="mt-2 text-xs text-neutral-500">
                    Auto-upsize: after three samples at or above 90% of the size limit, the
                    five-minute check raises the cache by 50% (maximum 8 GB).
                </p>

                {stats ? (
                    <dl className="mt-3 grid grid-cols-3 gap-4 text-sm">
                        <dt className="text-neutral-500">Memory</dt>
                        <dd>{stats.memory_human ?? '-'}</dd>
                        <dt className="text-neutral-500">Keys</dt>
                        <dd>{stats.keys}</dd>
                        <dt className="text-neutral-500">Clients</dt>
                        <dd>{stats.connected_clients}</dd>
                        <dt className="text-neutral-500">Commands</dt>
                        <dd>{stats.commands_processed}</dd>
                        <dt className="text-neutral-500">Hits / misses</dt>
                        <dd>
                            {stats.keyspace_hits} / {stats.keyspace_misses}
                        </dd>
                        <dt className="text-neutral-500">Uptime</dt>
                        <dd>{stats.uptime_seconds}s</dd>
                    </dl>
                ) : (
                    <p className="mt-2 text-sm text-neutral-500">
                        Unavailable (the cache may be asleep).
                    </p>
                )}
                <form
                    method="post"
                    action={`/caches/${resource.name}/flush`}
                    className="mt-4"
                    onSubmit={(event) => {
                        if (!window.confirm(`Flush all keys in ${resource.name}?`)) {
                            event.preventDefault();
                        }
                    }}
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium text-red-700">
                        Flush cache
                    </button>
                </form>
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Keys (24h)</h2>
                <CacheSparkline samples={history.samples} />
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Keys</h2>
                <a
                    className="mt-1 inline-block text-sm underline"
                    href={`/caches/${resource.name}/keys/export?pattern=${encodeURIComponent(pattern)}&limit=500`}
                >
                    Download keys CSV
                </a>
                {value ? (
                    <div className="mt-4 rounded border p-3">
                        <div className="flex items-center justify-between">
                            <p className="font-mono text-xs">
                                {value.key} · {value.type} ·{' '}
                                {value.ttl_seconds < 0 ? 'no ttl' : `${value.ttl_seconds}s`}
                                {value.truncated ? ' · truncated' : ''}
                            </p>
                            <a className="text-xs underline" href={`/caches/${resource.name}?pattern=${encodeURIComponent(pattern)}`}>
                                Close
                            </a>
                        </div>
                        <pre className="mt-2 max-h-64 overflow-auto text-xs">
                            {value.exists ? value.value || '(empty)' : '(key no longer exists)'}
                        </pre>
                    </div>
                ) : null}
                <form
                    method="get"
                    action={`/caches/${resource.name}`}
                    className="mt-3 flex items-end gap-3"
                >
                    <label className="text-sm">
                        <span className="block text-neutral-500">Pattern</span>
                        <input
                            type="text"
                            name="pattern"
                            defaultValue={pattern}
                            className="mt-1 rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        Search
                    </button>
                </form>

                {keys.length === 0 ? (
                    <p className="mt-4 text-sm text-neutral-500">No keys matched.</p>
                ) : (
                    <table className="mt-4 w-full text-left text-sm">
                        <thead>
                            <tr className="border-b">
                                <th className="py-2">Key</th>
                                <th>Type</th>
                                <th>TTL</th>
                                <th />
                                <th />
                            </tr>
                        </thead>
                        <tbody>
                            {keys.map((entry) => (
                                <tr key={entry.key} className="border-b">
                                    <td className="py-2 font-mono text-xs">{entry.key}</td>
                                    <td>{entry.type}</td>
                                    <td>{entry.ttl_seconds < 0 ? 'none' : `${entry.ttl_seconds}s`}</td>
                                    <td>
                                        <a
                                            className="text-xs underline"
                                            href={`/caches/${resource.name}?pattern=${encodeURIComponent(pattern)}&key=${encodeURIComponent(entry.key)}`}
                                        >
                                            View
                                        </a>
                                    </td>
                                    <td>
                                        <form
                                            method="post"
                                            action={`/caches/${resource.name}/keys/delete`}
                                            onSubmit={(event) => {
                                                if (!window.confirm(`Delete ${entry.key}?`)) {
                                                    event.preventDefault();
                                                }
                                            }}
                                        >
                                            <input type="hidden" name="_token" value={csrf_token} />
                                            <input type="hidden" name="key" value={entry.key} />
                                            <button type="submit" className="text-xs underline text-red-700">
                                                Delete
                                            </button>
                                        </form>
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Delete by pattern</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    Delete up to 1,000 keys matching a glob pattern. A bare{' '}
                    <code className="font-mono">*</code> is rejected; use Flush for everything.
                </p>
                <form
                    method="post"
                    action={`/caches/${resource.name}/keys/delete-pattern`}
                    className="mt-3 flex items-end gap-3"
                    onSubmit={(event) => {
                        if (!window.confirm('Delete every key matching this pattern?')) {
                            event.preventDefault();
                        }
                    }}
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Pattern</span>
                        <input
                            type="text"
                            name="pattern"
                            required
                            placeholder="session:*"
                            className="mt-1 rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Limit</span>
                        <input
                            type="number"
                            name="limit"
                            min={1}
                            max={1000}
                            defaultValue={500}
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="flex items-center gap-2 text-sm">
                        <input type="checkbox" name="confirm" value="true" required />
                        Confirm
                    </label>
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium text-red-700">
                        Delete matching keys
                    </button>
                </form>
            </section>

            <AuditTimeline entries={audit} csvHref={`/caches/${resource.name}/activity.csv`} auditHref={`/audit?subject_id=${encodeURIComponent(resource.name)}`} />
            <ResourceGrants
                kind="cache"
                name={resource.name}
                grants={grants}
                canManage={can_manage_grants}
                csrfToken={csrf_token}
            />
        </main>
    );
}
