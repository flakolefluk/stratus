import { Link } from '@inertiajs/react';

import {
    Badge,
    EmptyState,
    Page,
    PageHeader,
    StatCard,
    StatusBadge,
} from '../../components/ui';

type Environment = { id: number; name: string; slug: string };
type Status = {
    found: boolean;
    desired?: number;
    ready_replicas?: number;
    available_replicas?: number;
    updated_replicas?: number;
    ready?: boolean;
};
type Pod = {
    name: string;
    phase: string;
    ready: boolean;
    restarts: number;
    node?: string | null;
};

export default function EnvironmentMetrics({
    environment,
    status,
    pods,
}: {
    environment: Environment;
    status: Status;
    pods: Pod[];
}) {
    return (
        <Page narrow>
            <div className="ui-crumbs">
                <Link className="ui-link" href={`/environments/${environment.slug}`}>
                    {environment.name}
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Metrics</span>
            </div>

            <PageHeader
                eyebrow="Environment"
                title={`${environment.name} metrics`}
                subtitle="Replica counts and pod health for this environment."
            />

            <section className="ui-stat-grid mb-8" aria-label="Replica metrics">
                <StatCard label="Desired" value={status.desired ?? '—'} />
                <StatCard label="Ready" value={status.ready_replicas ?? 0} />
                <StatCard label="Available" value={status.available_replicas ?? 0} />
                <StatCard label="Pods" value={pods.length} />
            </section>

            <section aria-labelledby="pods-heading">
                <div className="mb-3">
                    <h2 id="pods-heading" className="ui-section-title">
                        Pods
                    </h2>
                </div>

                {pods.length === 0 ? (
                    <EmptyState
                        title="No pods"
                        description="The environment may be scaled to zero."
                    />
                ) : (
                    <div className="ui-table-wrap">
                        <table className="ui-table">
                            <thead>
                                <tr>
                                    <th>Pod</th>
                                    <th>Phase</th>
                                    <th>Ready</th>
                                    <th>Restarts</th>
                                </tr>
                            </thead>
                            <tbody>
                                {pods.map((pod) => (
                                    <tr key={pod.name}>
                                        <td className="ui-mono">{pod.name}</td>
                                        <td>
                                            <StatusBadge status={pod.phase} label={pod.phase} />
                                        </td>
                                        <td>
                                            <Badge tone={pod.ready ? 'success' : 'neutral'}>
                                                {pod.ready ? 'yes' : 'no'}
                                            </Badge>
                                        </td>
                                        <td>{pod.restarts}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
            </section>
        </Page>
    );
}
