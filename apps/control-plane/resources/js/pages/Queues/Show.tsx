import { Link } from '@inertiajs/react';

import AuditTimeline, { type AuditEntry } from '../../components/AuditTimeline';
import ResourceGrants from '../../components/ResourceGrants';
import { Icon } from '../../components/icons';
import { Field, Input, Page, Panel, PanelHeader } from '../../components/ui';

type Resource = {
    name: string;
    spec: Record<string, any>;
    status: Record<string, any> | null;
};

type Sample = { depth: number; sampled_at: string };

type Hint = {
    depth: number;
    average_depth_24h?: number | null;
    peak_depth_24h?: number | null;
    jobs_per_worker: number;
    min_workers: number;
    max_workers: number;
    current_workers: number;
    suggested_workers: number;
    drain_per_minute?: number | null;
    eta_minutes?: number | null;
    action: string;
};

function Sparkline({ samples }: { samples: Sample[] }) {
    if (samples.length === 0) {
        return (
            <p className="ui-help">No samples yet; the sampler runs every five minutes.</p>
        );
    }

    const max = Math.max(...samples.map((sample) => sample.depth), 1);
    const width = 600;
    const height = 80;
    const points = samples
        .map((sample, index) => {
            const x = samples.length === 1 ? 0 : (index / (samples.length - 1)) * width;
            const y = height - (sample.depth / max) * height;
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
                peak {max} · {samples.length} sample(s) in the last 24h
            </p>
        </div>
    );
}

export default function QueueShow({
    resource,
    history,
    hint,
    alert_state,
    grants,
    can_manage_grants,
    audit,
    csrf_token,
}: {
    resource: Resource;
    history: Sample[];
    hint?: Hint | null;
    alert_state: { alerted_at: string | null } | null;
    grants: {
        id: number;
        user_id: number;
        role: string;
        user: { name: string; email: string } | null;
    }[];
    can_manage_grants: boolean;
    audit: AuditEntry[];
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
                    <p className="ui-eyebrow">Queue</p>
                    <h1 className="ui-title">{resource.name}</h1>
                    <p className="ui-subtitle">
                        queue {spec.name} · {status?.readyReplicas ?? 0} ready worker(s)
                        {spec.paused ? ' · paused' : ''}
                    </p>
                </div>
                <div className="ui-actions">
                    <form
                        method="post"
                        action={`/queues/${resource.name}/${spec.paused ? 'resume' : 'pause'}`}
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <button type="submit" className="ui-btn ui-btn-secondary">
                            {spec.paused ? 'Resume' : 'Pause'}
                        </button>
                    </form>
                </div>
            </div>

            <div className="flex flex-col gap-5">
                <Panel>
                    <PanelHeader
                        title="Configuration"
                        description="Queue workers, alerts, ordering, and command."
                    />
                    <div className="ui-panel-body">
                        <dl className="ui-kv">
                            <dt>Environment</dt>
                            <dd>{spec.environment}</dd>
                            <dt>Workers</dt>
                            <dd>
                                {spec.desiredWorkers ?? spec.maxWorkers} (min{' '}
                                {spec.minWorkers ?? 1}, max {spec.maxWorkers})
                            </dd>
                            <dt>Alert depth</dt>
                            <dd>{spec.alertDepth ?? 'off'}</dd>
                            <dt>Last backlog alert</dt>
                            <dd>
                                <div className="flex flex-wrap items-center gap-2">
                                    <span>{alert_state?.alerted_at ?? 'never'}</span>
                                    <a
                                        href="/queues/alerts/states/export"
                                        className="ui-btn ui-btn-secondary ui-btn-sm"
                                    >
                                        <Icon name="download" />
                                        Download alert states CSV
                                    </a>
                                    {alert_state ? (
                                        <form
                                            method="post"
                                            action={`/queues/${resource.name}/alert-state/clear`}
                                            onSubmit={(event) => {
                                                if (
                                                    !window.confirm(
                                                        'Clear this queue alert dedupe window?',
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
                                                className="ui-btn ui-btn-secondary ui-btn-sm"
                                            >
                                                Clear
                                            </button>
                                        </form>
                                    ) : null}
                                </div>
                            </dd>
                            <dt>FIFO</dt>
                            <dd>{spec.fifo ? 'yes' : 'no'}</dd>
                            <dt>Command</dt>
                            <dd className="ui-mono">
                                {(spec.command ?? []).join(' ') || 'image default'}
                            </dd>
                        </dl>
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Backlog (24h)"
                        actions={
                            <a
                                href={`/queues/${resource.name}/history/export?hours=24`}
                                className="ui-btn ui-btn-secondary ui-btn-sm"
                            >
                                <Icon name="download" />
                                Export backlog CSV
                            </a>
                        }
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        <Sparkline samples={history} />
                        {hint ? (
                            <p className="text-xs leading-relaxed text-[var(--ink-muted)]">
                                Scale hint: {hint.depth} queued → {hint.suggested_workers} worker
                                {hint.suggested_workers === 1 ? '' : 's'} (currently{' '}
                                {hint.current_workers}; min {hint.min_workers}, max{' '}
                                {hint.max_workers}) · {hint.action.replace('_', ' ')}
                                {hint.average_depth_24h != null
                                    ? ` · 24h avg ${hint.average_depth_24h}`
                                    : ''}
                                {hint.peak_depth_24h != null
                                    ? `, peak ${hint.peak_depth_24h}`
                                    : ''}
                                {hint.drain_per_minute != null
                                    ? ` · draining ~${hint.drain_per_minute}/min`
                                    : ''}
                                {hint.eta_minutes != null ? `, ETA ${hint.eta_minutes}m` : ''}
                            </p>
                        ) : null}
                        <form
                            method="post"
                            action={`/queues/${resource.name}/purge`}
                            className="border-t border-white/8 pt-4"
                            onSubmit={(event) => {
                                if (
                                    !window.confirm(
                                        `Delete every pending job in ${resource.name}?`,
                                    )
                                ) {
                                    event.preventDefault();
                                }
                            }}
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <button type="submit" className="ui-btn ui-btn-danger">
                                Purge backlog
                            </button>
                        </form>
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Edit"
                        description="Worker bounds, alert threshold, and queue name."
                    />
                    <form method="post" action={`/queues/${resource.name}/update`}>
                        <input type="hidden" name="_token" value={csrf_token} />
                        <div className="ui-panel-body">
                            <div className="ui-form-grid">
                                <Field label="Min workers">
                                    <Input
                                        type="number"
                                        name="min_workers"
                                        min={1}
                                        defaultValue={spec.minWorkers ?? 1}
                                    />
                                </Field>
                                <Field label="Max workers">
                                    <Input
                                        type="number"
                                        name="max_workers"
                                        min={1}
                                        defaultValue={spec.maxWorkers}
                                    />
                                </Field>
                                <Field label="Alert depth (0 = off)">
                                    <Input
                                        type="number"
                                        name="alert_depth"
                                        min={0}
                                        defaultValue={spec.alertDepth ?? 0}
                                    />
                                </Field>
                                <Field label="Queue name">
                                    <Input
                                        type="text"
                                        name="queue_name"
                                        defaultValue={spec.name}
                                        className="ui-input-mono"
                                    />
                                </Field>
                            </div>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">
                                Worker bounds apply when the queue reconciles.
                            </span>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Save
                            </button>
                        </div>
                    </form>
                </Panel>

                <Panel style={{ borderColor: 'rgba(255,107,107,.22)' }}>
                    <PanelHeader
                        title="Danger zone"
                        description="Deleting this queue removes its workers and backlog alerts."
                    />
                    <form
                        method="post"
                        action={`/queues/${resource.name}/delete`}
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
                                Delete queue
                            </button>
                        </div>
                    </form>
                </Panel>
            </div>

            <AuditTimeline
                entries={audit}
                csvHref={`/queues/${resource.name}/activity.csv`}
                auditHref={`/audit?subject_id=${encodeURIComponent(resource.name)}`}
            />
            <ResourceGrants
                kind="queue"
                name={resource.name}
                grants={grants}
                canManage={can_manage_grants}
                csrfToken={csrf_token}
            />
        </Page>
    );
}
