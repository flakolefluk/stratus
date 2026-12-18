import { Link } from '@inertiajs/react';

import {
    Field,
    Input,
    Page,
    PageHeader,
    Panel,
    PanelHeader,
    StatusBadge,
} from '../../components/ui';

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
        <Page>
            <div className="ui-crumbs">
                <Link className="ui-link" href="/">
                    Applications
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Schedules</span>
            </div>

            <PageHeader
                eyebrow="Maintenance"
                title="Scheduled tasks"
                subtitle="Last recorded run for each maintenance task. Runs older than seven days are pruned."
            />

            <Panel>
                <PanelHeader title="Platform maintenance" />
                <div className="ui-panel-body">
                    <div className="grid gap-5 md:grid-cols-2">
                        <div>
                            <h3 className="ui-section-title">Log sink</h3>
                            <p className="ui-section-desc">
                                {ops.log_sink.bucket
                                    ? `${ops.log_sink.bucket}, prefix ${ops.log_sink.prefix}, keep ${ops.log_sink.retention_days} days`
                                    : 'Not configured (set STRATUS_LOG_SINK_BUCKET).'}
                            </p>
                            <form method="post" action="/maintenance/log-sink" className="mt-3">
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button
                                    type="submit"
                                    disabled={!ops.log_sink.bucket}
                                    className="ui-btn ui-btn-primary"
                                >
                                    Run log sink now
                                </button>
                            </form>
                        </div>
                        <div>
                            <h3 className="ui-section-title">Build cache</h3>
                            <p className="ui-section-desc">
                                {ops.build_cache.pvc
                                    ? `${ops.build_cache.pvc}, limit ${ops.build_cache.limit_mb} MB`
                                    : 'Not configured (set STRATUS_BUILD_CACHE_PVC).'}
                            </p>
                            <form method="post" action="/maintenance/build-cache" className="mt-3">
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button
                                    type="submit"
                                    disabled={!ops.build_cache.pvc}
                                    className="ui-btn ui-btn-secondary"
                                >
                                    Prune build cache
                                </button>
                            </form>
                        </div>
                    </div>
                </div>
            </Panel>

            <Panel className="mt-5">
                <form method="get" action="/schedules">
                    <div className="ui-panel-body">
                        <div className="flex flex-wrap items-end gap-3">
                            <Field label="Preview retention for the last (days)" className="w-64">
                                <Input
                                    type="number"
                                    name="preview_days"
                                    min={1}
                                    max={3650}
                                    defaultValue={retention?.days ?? 30}
                                />
                            </Field>
                            <button type="submit" className="ui-btn ui-btn-secondary">
                                Preview retention
                            </button>
                        </div>
                    </div>
                </form>
            </Panel>

            {retention ? (
                <Panel className="mt-4">
                    <PanelHeader
                        title="Dry run"
                        description={`Dry run for the last ${retention.days} days. Nothing was deleted.`}
                    />
                    <div className="ui-panel-body">
                        <div className="ui-table-wrap">
                            <table className="ui-table">
                                <thead>
                                    <tr>
                                        <th>Task</th>
                                        <th>Would delete</th>
                                        <th>Detail</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    <tr>
                                        <td className="text-[var(--ink)]">Audit retention</td>
                                        <td>{retention.audit.matched} event(s)</td>
                                        <td className="text-xs text-[var(--ink-muted)]">
                                            older than {retention.days} days
                                        </td>
                                    </tr>
                                    <tr>
                                        <td className="text-[var(--ink)]">Deployment history</td>
                                        <td>{retention.deployments.would_delete} deployment(s)</td>
                                        <td className="text-xs text-[var(--ink-muted)]">
                                            {retention.deployments.kept_latest} latest success(es) kept ·{' '}
                                            {retention.deployments.matched} matched
                                        </td>
                                    </tr>
                                    <tr>
                                        <td className="text-[var(--ink)]">Preview cleanup</td>
                                        <td>{retention.previews.matched} preview(s)</td>
                                        <td className="text-xs text-[var(--ink-muted)]">
                                            {retention.previews.rows.length > 0
                                                ? retention.previews.rows
                                                      .map((preview) => `${preview.application} #${preview.pull_request}`)
                                                      .join(', ')
                                                : 'none in this window'}
                                        </td>
                                    </tr>
                                    <tr>
                                        <td className="text-[var(--ink)]">Idempotency keys</td>
                                        <td>{retention.idempotency_keys.matched} key(s)</td>
                                        <td className="text-xs text-[var(--ink-muted)]">
                                            older than {retention.days} days
                                        </td>
                                    </tr>
                                    <tr>
                                        <td className="text-[var(--ink)]">Metric samples</td>
                                        <td>{retention.metric_samples.matched} sample(s)</td>
                                        <td className="text-xs text-[var(--ink-muted)]">
                                            {Object.entries(retention.metric_samples.tables)
                                                .map(([table, count]) => `${table} ${count}`)
                                                .join(' · ')}
                                        </td>
                                    </tr>
                                </tbody>
                            </table>
                        </div>
                        {retention.organization_retention.length > 0 ? (
                            <p className="ui-help mt-3">
                                Organization overrides:{' '}
                                {retention.organization_retention
                                    .map((override) => `${override.organization} ${override.days}d`)
                                    .join(' · ')}
                            </p>
                        ) : null}
                    </div>
                </Panel>
            ) : null}

            <Panel className="mt-5">
                <form
                    method="post"
                    action="/schedules/prune-samples"
                    onSubmit={(event) => {
                        if (!window.confirm('Delete metric samples older than this?')) {
                            event.preventDefault();
                        }
                    }}
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <div className="ui-panel-body">
                        <div className="flex flex-wrap items-end gap-3">
                            <Field label="Prune metric samples older than (days)" className="w-72">
                                <Input
                                    type="number"
                                    name="older_than_days"
                                    min={1}
                                    max={365}
                                    defaultValue={7}
                                />
                            </Field>
                            <button type="submit" className="ui-btn ui-btn-danger">
                                Prune samples
                            </button>
                        </div>
                    </div>
                </form>
            </Panel>

            <div className="ui-table-wrap mt-6">
                <table className="ui-table">
                    <thead>
                        <tr>
                            <th>Task</th>
                            <th>Status</th>
                            <th>Started</th>
                            <th>Finished</th>
                            <th>Error</th>
                            <th />
                        </tr>
                    </thead>
                    <tbody>
                        {runs.map((run) => (
                            <tr key={run.task}>
                                <td>
                                    <span className="ui-mono text-[var(--ink)]">{run.task}</span>
                                    <span className="ml-2 text-[var(--ink-muted)]">{run.label}</span>
                                </td>
                                <td>
                                    <StatusBadge status={run.status} label={run.status} />
                                </td>
                                <td className="ui-mono text-xs text-[var(--ink-muted)]">
                                    {run.started_at ?? '-'}
                                </td>
                                <td className="ui-mono text-xs text-[var(--ink-muted)]">
                                    {run.finished_at ?? '-'}
                                </td>
                                <td className="text-xs text-[#ffb1b1]">{run.error ?? ''}</td>
                                <td className="text-right">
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
                                        <button
                                            type="submit"
                                            className="ui-btn ui-btn-primary ui-btn-sm"
                                        >
                                            Run now
                                        </button>
                                    </form>
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            </div>
        </Page>
    );
}
