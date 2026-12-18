import { Link } from '@inertiajs/react';

import { Icon } from '../../components/icons';
import {
    Badge,
    EmptyState,
    Field,
    Page,
    PageHeader,
    Panel,
    PanelHeader,
    Select,
    StatusBadge,
} from '../../components/ui';

type Deployment = {
    id: number;
    status: string;
    image?: string | null;
    commit_sha: string;
    created_at: string;
    approved_at?: string | null;
    duration_seconds?: number | null;
};

function duration(seconds?: number | null) {
    if (seconds == null) return '—';
    if (seconds < 60) return `${seconds}s`;

    return `${Math.floor(seconds / 60)}m ${seconds % 60}s`;
}
type Environment = { name: string; slug: string };

export default function EnvironmentDeployments({
    environment,
    deployments,
    duration_summary,
    csrf_token,
}: {
    environment: Environment;
    deployments: Deployment[];
    duration_summary: {
        count: number;
        average_seconds: number | null;
        p50_seconds: number | null;
        p95_seconds: number | null;
        max_seconds: number | null;
        buckets: {
            under_5s: number;
            under_30s: number;
            under_2m: number;
            under_10m: number;
            over_10m: number;
        };
    };
    csrf_token: string;
}) {
    return (
        <Page narrow>
            <div className="ui-crumbs">
                <Link className="ui-link" href={`/environments/${environment.slug}`}>
                    {environment.name}
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Deployments</span>
            </div>

            <PageHeader
                eyebrow="Environment"
                title="Deployments"
                subtitle="Release history, approval decisions, and deployment durations."
                actions={
                    <>
                        <a
                            className="ui-btn ui-btn-secondary"
                            href={`/environments/${environment.slug}/deployments/export`}
                        >
                            <Icon name="download" />
                            Download deployments CSV
                        </a>
                        {duration_summary.count > 0 ? (
                            <a
                                className="ui-btn ui-btn-secondary"
                                href={`/environments/${environment.slug}/deployments/durations/export?days=7`}
                            >
                                <Icon name="download" />
                                Export durations CSV
                            </a>
                        ) : null}
                    </>
                }
            />

            {duration_summary.count > 0 ? (
                <div className="mb-5 flex flex-col gap-1">
                    <p className="ui-help">
                        {duration_summary.count} deployment
                        {duration_summary.count === 1 ? '' : 's'} with durations · avg{' '}
                        {duration(duration_summary.average_seconds)} · p50{' '}
                        {duration(duration_summary.p50_seconds)} · p95{' '}
                        {duration(duration_summary.p95_seconds)} · max{' '}
                        {duration(duration_summary.max_seconds)}
                    </p>
                    <p className="ui-help">
                        &lt;5s {duration_summary.buckets.under_5s} · &lt;30s{' '}
                        {duration_summary.buckets.under_30s} · &lt;2m{' '}
                        {duration_summary.buckets.under_2m} · &lt;10m{' '}
                        {duration_summary.buckets.under_10m} · 10m+{' '}
                        {duration_summary.buckets.over_10m}
                    </p>
                </div>
            ) : null}

            {deployments.length >= 2 ? (
                <Panel className="mb-5">
                    <PanelHeader
                        title="Compare deployments"
                        description="Diff image, digest, commit, and configuration between two releases."
                    />
                    <form
                        method="get"
                        action={`/environments/${environment.slug}/deployments/compare`}
                    >
                        <div className="ui-panel-body">
                            <div className="flex flex-wrap items-end gap-3">
                                <Field label="From" className="min-w-[200px] flex-1">
                                    <Select name="from" defaultValue={deployments[1].id}>
                                        {deployments.map((deployment) => (
                                            <option key={deployment.id} value={deployment.id}>
                                                #{deployment.id}{' '}
                                                {deployment.commit_sha?.slice(0, 10)}
                                            </option>
                                        ))}
                                    </Select>
                                </Field>
                                <Field label="To" className="min-w-[200px] flex-1">
                                    <Select name="to" defaultValue={deployments[0].id}>
                                        {deployments.map((deployment) => (
                                            <option key={deployment.id} value={deployment.id}>
                                                #{deployment.id}{' '}
                                                {deployment.commit_sha?.slice(0, 10)}
                                            </option>
                                        ))}
                                    </Select>
                                </Field>
                                <button type="submit" className="ui-btn ui-btn-secondary">
                                    Compare
                                </button>
                            </div>
                        </div>
                    </form>
                </Panel>
            ) : null}

            {deployments.length === 0 ? (
                <EmptyState title="No deployments yet." />
            ) : (
                <div className="ui-table-wrap">
                    <table className="ui-table">
                        <thead>
                            <tr>
                                <th>Release</th>
                                <th>Status</th>
                                <th>Image</th>
                                <th>Created</th>
                                <th>Duration</th>
                                <th className="text-right">Actions</th>
                            </tr>
                        </thead>
                        <tbody>
                            {deployments.map((deployment) => (
                                <tr key={deployment.id}>
                                    <td className="ui-mono">#{deployment.id}</td>
                                    <td>
                                        <div className="flex flex-wrap items-center gap-2">
                                            <StatusBadge
                                                status={deployment.status}
                                                label={deployment.status}
                                            />
                                            {deployment.status === 'queued' &&
                                            !deployment.approved_at ? (
                                                <Badge tone="warning">
                                                    waiting{' '}
                                                    {Math.max(
                                                        0,
                                                        Math.floor(
                                                            (Date.now() -
                                                                Date.parse(deployment.created_at)) /
                                                                3_600_000,
                                                        ),
                                                    )}
                                                    h
                                                </Badge>
                                            ) : null}
                                        </div>
                                    </td>
                                    <td className="ui-mono">{deployment.image ?? '—'}</td>
                                    <td className="ui-mono text-[var(--ink-muted)]">
                                        {deployment.created_at}
                                    </td>
                                    <td>{duration(deployment.duration_seconds)}</td>
                                    <td className="text-right">
                                        <div className="flex flex-wrap items-center justify-end gap-2 whitespace-nowrap">
                                            {deployment.status === 'queued' &&
                                            !deployment.approved_at ? (
                                                <>
                                                    <form
                                                        method="post"
                                                        action={`/deployments/${deployment.id}/approve`}
                                                    >
                                                        <input
                                                            type="hidden"
                                                            name="_token"
                                                            value={csrf_token}
                                                        />
                                                        <button
                                                            type="submit"
                                                            className="ui-btn ui-btn-success ui-btn-sm"
                                                        >
                                                            Approve
                                                        </button>
                                                    </form>
                                                    <form
                                                        method="post"
                                                        action={`/deployments/${deployment.id}/reject`}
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
                                                            Reject
                                                        </button>
                                                    </form>
                                                </>
                                            ) : null}
                                            <Link
                                                className="ui-btn ui-btn-secondary ui-btn-sm"
                                                href={`/deployments/${deployment.id}`}
                                            >
                                                Open
                                            </Link>
                                        </div>
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            )}
        </Page>
    );
}
