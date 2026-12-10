type Run = {
    task: string;
    label: string;
    status: string;
    started_at: string | null;
    finished_at: string | null;
    error: string | null;
};

type Retention = {
    days: number;
    dry_run: boolean;
    audit: { matched: number };
    deployments: { matched: number; would_delete: number; kept_latest: number };
    previews: {
        matched: number;
        rows: {
            id: number;
            application: string;
            pull_request: number;
            host: string;
            created_at: string;
        }[];
    };
    metric_samples: { matched: number; tables: Record<string, number> };
    idempotency_keys: { matched: number };
    organization_retention: { organization: string; days: number }[];
};

type Ops = {
    log_sink: { bucket: string | null; prefix: string; retention_days: number };
    build_cache: { pvc: string | null; limit_mb: number };
};

export default function SchedulesIndex({
    runs,
    retention,
    ops,
    csrf_token,
}: {
    runs: Run[];
    retention: Retention | null;
    ops: Ops;
    csrf_token: string;
}) {
    return (
        <main className="mx-auto max-w-5xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>
            <h1 className="mt-4 text-3xl font-semibold">Scheduled tasks</h1>
            <p className="mt-1 text-sm text-neutral-500">
                Last recorded run for each maintenance task. Runs older than seven days are pruned.
            </p>

            <section className="mt-8 rounded-lg border p-4">
                <h2 className="text-lg font-semibold">Platform maintenance</h2>
                <div className="mt-2 grid gap-4 text-sm md:grid-cols-2">
                    <div>
                        <p className="font-medium">Log sink</p>
                        <p className="text-neutral-500">
                            {ops.log_sink.bucket
                                ? `${ops.log_sink.bucket}, prefix ${ops.log_sink.prefix}, keep ${ops.log_sink.retention_days} days`
                                : 'Not configured (set STRATUS_LOG_SINK_BUCKET).'}
                        </p>
                        <form method="post" action="/maintenance/log-sink" className="mt-2">
                            <input type="hidden" name="_token" value={csrf_token} />
                            <button
                                type="submit"
                                disabled={!ops.log_sink.bucket}
                                className="rounded-lg border px-3 py-2 text-sm font-medium disabled:opacity-40"
                            >
                                Run log sink now
                            </button>
                        </form>
                    </div>
                    <div>
                        <p className="font-medium">Build cache</p>
                        <p className="text-neutral-500">
                            {ops.build_cache.pvc
                                ? `${ops.build_cache.pvc}, limit ${ops.build_cache.limit_mb} MB`
                                : 'Not configured (set STRATUS_BUILD_CACHE_PVC).'}
                        </p>
                        <form method="post" action="/maintenance/build-cache" className="mt-2">
                            <input type="hidden" name="_token" value={csrf_token} />
                            <button
                                type="submit"
                                disabled={!ops.build_cache.pvc}
                                className="rounded-lg border px-3 py-2 text-sm font-medium disabled:opacity-40"
                            >
                                Prune build cache
                            </button>
                        </form>
                    </div>
                </div>
            </section>

            <form method="get" action="/schedules" className="mt-6 flex items-end gap-3">
                <label className="text-sm">
                    <span className="block text-neutral-500">Preview retention for the last (days)</span>
                    <input
                        type="number"
                        name="preview_days"
                        min={1}
                        max={3650}
                        defaultValue={retention?.days ?? 30}
                        className="mt-1 w-28 rounded border px-3 py-2"
                    />
                </label>
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Preview retention
                </button>
            </form>

            {retention ? (
                <section className="mt-4 rounded-lg border border-dashed p-4">
                    <p className="text-sm text-neutral-500">
                        Dry run for the last {retention.days} days. Nothing was deleted.
                    </p>
                    <table className="mt-3 w-full text-left text-sm">
                        <thead className="text-neutral-500">
                            <tr>
                                <th className="py-2">Task</th>
                                <th>Would delete</th>
                                <th>Detail</th>
                            </tr>
                        </thead>
                        <tbody className="divide-y">
                            <tr>
                                <td className="py-2">Audit retention</td>
                                <td>{retention.audit.matched} event(s)</td>
                                <td className="text-xs text-neutral-500">older than {retention.days} days</td>
                            </tr>
                            <tr>
                                <td className="py-2">Deployment history</td>
                                <td>{retention.deployments.would_delete} deployment(s)</td>
                                <td className="text-xs text-neutral-500">
                                    {retention.deployments.kept_latest} latest success(es) kept ·{' '}
                                    {retention.deployments.matched} matched
                                </td>
                            </tr>
                            <tr>
                                <td className="py-2">Preview cleanup</td>
                                <td>{retention.previews.matched} preview(s)</td>
                                <td className="text-xs text-neutral-500">
                                    {retention.previews.rows.length > 0
                                        ? retention.previews.rows
                                              .map((preview) => `${preview.application} #${preview.pull_request}`)
                                              .join(', ')
                                        : 'none in this window'}
                                </td>
                            </tr>
                            <tr>
                                <td className="py-2">Idempotency keys</td>
                                <td>{retention.idempotency_keys.matched} key(s)</td>
                                <td className="text-xs text-neutral-500">older than {retention.days} days</td>
                            </tr>
                            <tr>
                                <td className="py-2">Metric samples</td>
                                <td>{retention.metric_samples.matched} sample(s)</td>
                                <td className="text-xs text-neutral-500">
                                    {Object.entries(retention.metric_samples.tables)
                                        .map(([table, count]) => `${table} ${count}`)
                                        .join(' · ')}
                                </td>
                            </tr>
                        </tbody>
                    </table>
                    {retention.organization_retention.length > 0 ? (
                        <p className="mt-3 text-xs text-neutral-500">
                            Organization overrides:{' '}
                            {retention.organization_retention
                                .map((override) => `${override.organization} ${override.days}d`)
                                .join(' · ')}
                        </p>
                    ) : null}
                </section>
            ) : null}

            <form
                method="post"
                action="/schedules/prune-samples"
                className="mt-6 flex items-end gap-3 rounded-lg border border-dashed p-4"
                onSubmit={(event) => {
                    if (!window.confirm('Delete metric samples older than this?')) {
                        event.preventDefault();
                    }
                }}
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <label className="text-sm">
                    <span className="block text-neutral-500">Prune metric samples older than (days)</span>
                    <input
                        type="number"
                        name="older_than_days"
                        min={1}
                        max={365}
                        defaultValue={7}
                        className="mt-1 w-28 rounded border px-3 py-2"
                    />
                </label>
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Prune samples
                </button>
            </form>

            <table className="mt-6 w-full text-left text-sm">
                <thead className="text-neutral-500">
                    <tr>
                        <th className="border-b py-2">Task</th>
                        <th className="border-b py-2">Status</th>
                        <th className="border-b py-2">Started</th>
                        <th className="border-b py-2">Finished</th>
                        <th className="border-b py-2">Error</th>
                        <th className="border-b py-2"></th>
                    </tr>
                </thead>
                <tbody>
                    {runs.map((run) => (
                        <tr key={run.task}>
                            <td className="border-b py-2">
                                <span className="font-mono text-xs">{run.task}</span>
                                <span className="ml-2 text-neutral-500">{run.label}</span>
                            </td>
                            <td
                                className={`border-b py-2 ${
                                    run.status === 'failed'
                                        ? 'font-medium text-red-700'
                                        : run.status === 'never'
                                          ? 'text-neutral-400'
                                          : 'text-green-700'
                                }`}
                            >
                                {run.status}
                            </td>
                            <td className="border-b py-2 font-mono text-xs">{run.started_at ?? '-'}</td>
                            <td className="border-b py-2 font-mono text-xs">{run.finished_at ?? '-'}</td>
                            <td className="border-b py-2 text-xs text-red-700">{run.error ?? ''}</td>
                            <td className="border-b py-2 text-right">
                                <form
                                    method="post"
                                    action={`/schedules/${run.task}/run`}
                                    onSubmit={(event) => {
                                        if (!window.confirm(`Run ${run.task} now?`)) {
                                            event.preventDefault();
                                        }
                                    }}
                                >
                                    <input type="hidden" name="_token" value={csrf_token} />
                                    <input type="hidden" name="confirm" value="true" />
                                    <button type="submit" className="text-xs underline">
                                        Run now
                                    </button>
                                </form>
                            </td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </main>
    );
}
