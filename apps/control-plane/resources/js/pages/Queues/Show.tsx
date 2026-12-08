import AuditTimeline, { type AuditEntry } from "../../components/AuditTimeline";
import ResourceGrants from "../../components/ResourceGrants";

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
            <p className="mt-2 text-sm text-neutral-500">
                No samples yet; the sampler runs every five minutes.
            </p>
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
            <svg viewBox={`0 0 ${width} ${height}`} className="h-24 w-full">
                <polyline fill="none" stroke="currentColor" strokeWidth="2" points={points} />
            </svg>
            <p className="text-xs text-neutral-500">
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
        <main className="mx-auto max-w-3xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>

            <h1 className="mt-4 text-3xl font-semibold">{resource.name}</h1>
            <p className="mt-1 text-sm text-neutral-500">
                queue {spec.name} · {status?.readyReplicas ?? 0} ready worker(s)
                {spec.paused ? ' · paused' : ''}
            </p>

            <div className="mt-4 flex gap-4 text-sm">
                <form method="post" action={`/queues/${resource.name}/${spec.paused ? 'resume' : 'pause'}`}>
                    <input type="hidden" name="_token" value={csrf_token} />
                    <button type="submit" className="underline">
                        {spec.paused ? 'Resume' : 'Pause'}
                    </button>
                </form>
            </div>

            <dl className="mt-8 grid grid-cols-2 gap-4 text-sm">
                <dt className="text-neutral-500">Environment</dt>
                <dd>{spec.environment}</dd>
                <dt className="text-neutral-500">Workers</dt>
                <dd>
                    {spec.desiredWorkers ?? spec.maxWorkers} (min {spec.minWorkers ?? 1}, max{' '}
                    {spec.maxWorkers})
                </dd>
                <dt className="text-neutral-500">Alert depth</dt>
                <dd>{spec.alertDepth ?? 'off'}</dd>
                <dt className="text-neutral-500">Last backlog alert</dt>
                <dd>
                    {alert_state?.alerted_at ?? 'never'}
                    <a className="ml-3 underline" href="/queues/alerts/states/export">
                        Download alert states CSV
                    </a>
                    {alert_state ? (
                        <form
                            method="post"
                            action={`/queues/${resource.name}/alert-state/clear`}
                            className="ml-3 inline"
                            onSubmit={(event) => {
                                if (!window.confirm('Clear this queue alert dedupe window?')) {
                                    event.preventDefault();
                                }
                            }}
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <input type="hidden" name="confirm" value="true" />
                            <button type="submit" className="text-xs underline">
                                Clear
                            </button>
                        </form>
                    ) : null}
                </dd>
                <dt className="text-neutral-500">FIFO</dt>
                <dd>{spec.fifo ? 'yes' : 'no'}</dd>
                <dt className="text-neutral-500">Command</dt>
                <dd className="font-mono text-xs">
                    {(spec.command ?? []).join(' ') || 'image default'}
                </dd>
            </dl>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Backlog (24h)</h2>
                <Sparkline samples={history} />
                <a
                    className="mt-2 inline-block text-sm underline"
                    href={`/queues/${resource.name}/history/export?hours=24`}
                >
                    Export backlog CSV
                </a>
                {hint ? (
                    <p className="mt-2 text-sm text-neutral-500">
                        Scale hint: {hint.depth} queued → {hint.suggested_workers} worker
                        {hint.suggested_workers === 1 ? '' : 's'} (currently {hint.current_workers}; min{' '}
                        {hint.min_workers}, max {hint.max_workers}) · {hint.action.replace('_', ' ')}
                        {hint.average_depth_24h != null ? ` · 24h avg ${hint.average_depth_24h}` : ''}
                        {hint.peak_depth_24h != null ? `, peak ${hint.peak_depth_24h}` : ''}
                        {hint.drain_per_minute != null ? ` · draining ~${hint.drain_per_minute}/min` : ''}
                        {hint.eta_minutes != null ? `, ETA ${hint.eta_minutes}m` : ''}
                    </p>
                ) : null}
                <form
                    method="post"
                    action={`/queues/${resource.name}/purge`}
                    className="mt-4"
                    onSubmit={(event) => {
                        if (!window.confirm(`Delete every pending job in ${resource.name}?`)) {
                            event.preventDefault();
                        }
                    }}
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <button type="submit" className="text-sm underline text-red-700">
                        Purge backlog
                    </button>
                </form>
            </section>

            <form
                method="post"
                action={`/queues/${resource.name}/delete`}
                className="mt-10"
                onSubmit={(event) => {
                    if (!window.confirm(`Delete ${resource.name}?`)) {
                        event.preventDefault();
                    }
                }}
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <button type="submit" className="text-xs underline text-red-700">
                    Delete queue
                </button>
            </form>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Edit</h2>
                <form
                    method="post"
                    action={`/queues/${resource.name}/update`}
                    className="mt-3 grid grid-cols-2 items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Min workers</span>
                        <input
                            type="number"
                            name="min_workers"
                            min={1}
                            defaultValue={spec.minWorkers ?? 1}
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Max workers</span>
                        <input
                            type="number"
                            name="max_workers"
                            min={1}
                            defaultValue={spec.maxWorkers}
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Alert depth (0 = off)</span>
                        <input
                            type="number"
                            name="alert_depth"
                            min={0}
                            defaultValue={spec.alertDepth ?? 0}
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Queue name</span>
                        <input
                            type="text"
                            name="queue_name"
                            defaultValue={spec.name}
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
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
            <AuditTimeline entries={audit} csvHref={`/queues/${resource.name}/activity.csv`} auditHref={`/audit?subject_id=${encodeURIComponent(resource.name)}`} />
            <ResourceGrants
                kind="queue"
                name={resource.name}
                grants={grants}
                canManage={can_manage_grants}
                csrfToken={csrf_token}
            />
        </main>
    );
}
