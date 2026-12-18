import { Link } from '@inertiajs/react';

import {
    Page,
    PageHeader,
    Panel,
    PanelHeader,
    StatCard,
} from '../../components/ui';

type Checkpoint = {
    id: number;
    up_to_id: number;
    row_count: number;
    created_at: string;
    age_seconds: number;
};

type CacheSample = {
    cache: string;
    memory_bytes: number;
    keys: number;
    connected_clients: number;
};

type QueueSample = {
    queue: string;
    depth: number;
};

export default function PlatformIndex({
    applications,
    environments,
    previews,
    deployments,
    last_success,
    checkpoint,
    caches,
    queues,
    rate_limit,
}: {
    applications: number;
    environments: number;
    previews: number;
    deployments: Record<string, number>;
    last_success: number | null;
    checkpoint: Checkpoint | null;
    caches: CacheSample[];
    queues: QueueSample[];
    rate_limit: number;
}) {
    const deploymentEntries = Object.entries(deployments);

    return (
        <Page>
            <div className="ui-crumbs">
                <Link className="ui-link" href="/">
                    Applications
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Platform</span>
            </div>

            <PageHeader
                eyebrow="Observe"
                title="Platform metrics"
                subtitle={
                    <>
                        The same gauges Prometheus scrapes from <code className="ui-mono">/metrics</code>.
                    </>
                }
                actions={
                    <Link href="/notifications" className="ui-btn ui-btn-secondary ui-btn-sm">
                        Notification deliveries
                    </Link>
                }
            />

            <section className="ui-stat-grid mb-5" aria-label="Platform metrics">
                {[
                    ['Applications', applications],
                    ['Environments', environments],
                    ['Previews', previews],
                    ['API rate limit/min', rate_limit],
                ].map(([label, value]) => (
                    <StatCard key={String(label)} label={label} value={value} />
                ))}
            </section>

            <section className="mb-5">
                <Panel>
                    <PanelHeader title="Audit integrity" />
                    <div className="ui-panel-body">
                        {checkpoint ? (
                            <p className="text-[var(--ink-muted)]">
                                Checkpoint #{checkpoint.id} covers rows up to {checkpoint.up_to_id} (
                                {checkpoint.row_count}
                                {' '}rows), created {checkpoint.created_at} ({checkpoint.age_seconds}s ago).{' '}
                                <Link className="ui-link" href="/audit?verify=1">
                                    Verify
                                </Link>
                            </p>
                        ) : (
                            <p className="text-[var(--ink-muted)]">No checkpoint has been created yet.</p>
                        )}
                    </div>
                </Panel>
            </section>

            <section className="mb-5 grid gap-4 md:grid-cols-2">
                <Panel>
                    <PanelHeader title="Deployments by status" />
                    <div className="ui-panel-body">
                        {deploymentEntries.length > 0 ? (
                            <div className="ui-list mb-3">
                                {deploymentEntries.map(([status, count]) => (
                                    <div key={status} className="ui-list-row">
                                        <span className="ui-mono">{status}</span>
                                        <span>{count}</span>
                                    </div>
                                ))}
                            </div>
                        ) : null}
                        <p className="ui-help">
                            Last success:{' '}
                            {last_success ? new Date(last_success * 1000).toISOString() : 'never'}
                        </p>
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader title="Queues" />
                    <div className="ui-panel-body">
                        {queues.length === 0 ? (
                            <p className="text-[var(--ink-muted)]">No queue samples yet.</p>
                        ) : (
                            <div className="ui-list">
                                {queues.map((queue) => (
                                    <div key={queue.queue} className="ui-list-row">
                                        <span className="ui-mono">{queue.queue}</span>
                                        <span>{queue.depth}</span>
                                    </div>
                                ))}
                            </div>
                        )}
                    </div>
                </Panel>
            </section>

            <Panel>
                <PanelHeader title="Caches" />
                <div className="ui-panel-body">
                    {caches.length === 0 ? (
                        <p className="text-[var(--ink-muted)]">No cache samples yet.</p>
                    ) : (
                        <div className="ui-table-wrap">
                            <table className="ui-table">
                                <thead>
                                    <tr>
                                        <th>Cache</th>
                                        <th>Memory</th>
                                        <th>Keys</th>
                                        <th>Clients</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    {caches.map((cache) => (
                                        <tr key={cache.cache}>
                                            <td className="ui-mono whitespace-nowrap">{cache.cache}</td>
                                            <td>
                                                {Math.round(cache.memory_bytes / 1024 / 1024)} MiB
                                            </td>
                                            <td>{cache.keys}</td>
                                            <td>{cache.connected_clients}</td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </div>
                    )}
                </div>
            </Panel>
        </Page>
    );
}
