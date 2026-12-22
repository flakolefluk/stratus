import { Link } from '@inertiajs/react';

import { Icon } from '../components/icons';
import {
    Avatar,
    Badge,
    EmptyState,
    Page,
    PageHeader,
    StatCard,
    statusTone,
} from '../components/ui';

type Application = {
    id: number;
    name: string;
    slug: string;
    region: string;
    runtime: string;
    branch: string;
    repository?: string | null;
};

type Fleet = {
    requests_24h: number;
    agent_requests: number;
    human_requests: number;
    tokens_used: number;
    top_client: string | null;
    spikes: number;
};

function runtimeLabel(runtime: string): string {
    if (runtime === 'laravel-rust') {
        return 'Laravel Rust';
    }
    if (runtime === 'php-laravel') {
        return 'PHP Laravel';
    }
    if (runtime === 'laravel-go') {
        return 'Laravel Go';
    }
    return runtime.replace(/-/g, ' ');
}

export default function Dashboard({
    applications,
    pending_approvals,
    fleet,
}: {
    applications: Application[];
    pending_approvals: number;
    fleet: Fleet;
}) {
    const agentShare =
        fleet.requests_24h > 0 ? Math.round((fleet.agent_requests / fleet.requests_24h) * 100) : 0;

    return (
        <Page>
            <PageHeader
                eyebrow="Workspace overview"
                title="Applications"
                subtitle="Ship and operate Laravel environments on your own Kubernetes cluster. Every deploy, resource, and approval in one control plane."
                actions={
                    <>
                        <Link href="/applications/export" className="ui-btn ui-btn-secondary">
                            <Icon name="download" />
                            Export CSV
                        </Link>
                        <Link href="/applications/import" className="ui-btn ui-btn-primary">
                            <Icon name="plus" />
                            Import application
                        </Link>
                    </>
                }
            />

            {pending_approvals > 0 && (
                <div className="mb-5">
                    <Link
                        href="/approvals"
                        className="ui-alert ui-alert-warning block transition-colors hover:border-amber-500/50"
                    >
                        <span className="flex w-full items-center justify-between gap-4">
                            <span>
                                <span className="ui-alert-title">
                                    {pending_approvals} approval{pending_approvals === 1 ? '' : 's'} waiting for review
                                </span>
                                <span className="block text-xs opacity-80">
                                    Decisions are bound to the release digest. Review before the request expires.
                                </span>
                            </span>
                            <span className="ui-btn ui-btn-sm ui-btn-secondary">
                                Review
                                <Icon name="arrow-right" />
                            </span>
                        </span>
                    </Link>
                </div>
            )}

            <section className="ui-stat-grid mb-8" aria-label="Workspace signals">
                <StatCard
                    label="API requests · 24h"
                    value={fleet.requests_24h.toLocaleString()}
                    meta={
                        <>
                            <strong>{fleet.agent_requests.toLocaleString()}</strong> from agents ·{' '}
                            {fleet.human_requests.toLocaleString()} from humans
                            {fleet.requests_24h > 0 ? ` · ${agentShare}% agent traffic` : ''}
                        </>
                    }
                />
                <StatCard
                    label="Active tokens · 24h"
                    value={fleet.tokens_used}
                    meta={
                        <>
                            top client: <strong>{fleet.top_client ?? 'none yet'}</strong>
                        </>
                    }
                />
                <StatCard
                    label="Usage spikes"
                    value={fleet.spikes}
                    meta={
                        <Link href="/usage" className="ui-link">
                            Review usage
                        </Link>
                    }
                    accent={fleet.spikes > 0}
                />
                <StatCard
                    label="Pending approvals"
                    value={pending_approvals}
                    meta={
                        pending_approvals > 0 ? (
                            <Link href="/approvals" className="ui-link">
                                Open approvals inbox
                            </Link>
                        ) : (
                            'Nothing waiting for review'
                        )
                    }
                />
            </section>

            <section aria-labelledby="applications-heading">
                <div className="mb-3 flex items-end justify-between gap-4">
                    <div>
                        <h2 id="applications-heading" className="ui-section-title">
                            Your applications
                        </h2>
                        <p className="ui-section-desc">
                            {applications.length === 0
                                ? 'Connect a repository to create your first application.'
                                : `${applications.length} application${applications.length === 1 ? '' : 's'} on this control plane.`}
                        </p>
                    </div>
                    {applications.length > 0 && (
                        <span className="ui-mono text-[var(--ink-faint)]">
                            {applications.length.toString().padStart(2, '0')} total
                        </span>
                    )}
                </div>

                {applications.length === 0 ? (
                    <EmptyState
                        title="No applications yet"
                        description="Import an application from Git, or create one through the API, CLI, or MCP. Stratus builds it in an isolated job and deploys it to your cluster."
                        action={
                            <Link href="/applications/import" className="ui-btn ui-btn-primary ui-btn-sm">
                                <Icon name="plus" />
                                Import application
                            </Link>
                        }
                    />
                ) : (
                    <div className="ui-table-wrap">
                        <table className="ui-table">
                            <thead>
                                <tr>
                                    <th>Application</th>
                                    <th>Runtime</th>
                                    <th>Branch</th>
                                    <th>Region</th>
                                    <th className="text-right">Open</th>
                                </tr>
                            </thead>
                            <tbody>
                                {applications.map((application) => (
                                    <tr key={application.id}>
                                        <td>
                                            <div className="flex items-center gap-3">
                                                <Avatar label={application.name} />
                                                <div className="min-w-0">
                                                    <Link
                                                        href={`/applications/${application.slug}`}
                                                        className="ui-link block truncate text-[13px] font-[570]"
                                                    >
                                                        {application.name}
                                                    </Link>
                                                    <div className="mt-0.5 flex flex-wrap items-center gap-2">
                                                        <span className="ui-mono text-[var(--ink-faint)]">
                                                            {application.slug}
                                                        </span>
                                                        {application.repository && (
                                                            <span className="ui-mono truncate text-[var(--ink-muted)]">
                                                                {application.repository}
                                                            </span>
                                                        )}
                                                    </div>
                                                </div>
                                            </div>
                                        </td>
                                        <td>
                                            <Badge tone={statusTone(application.runtime === 'laravel-rust' ? 'ok' : 'active')}>
                                                {runtimeLabel(application.runtime)}
                                            </Badge>
                                        </td>
                                        <td>
                                            <span className="inline-flex items-center gap-1.5 font-mono text-[11.5px] text-[var(--ink-soft)]">
                                                <Icon name="branch" className="h-3.5 w-3.5 text-[var(--ink-faint)]" />
                                                {application.branch}
                                            </span>
                                        </td>
                                        <td>
                                            <span className="text-[var(--ink-muted)]">{application.region}</span>
                                        </td>
                                        <td className="text-right">
                                            <Link
                                                href={`/applications/${application.slug}`}
                                                className="ui-btn ui-btn-ghost ui-btn-sm"
                                                aria-label={`Open ${application.name}`}
                                            >
                                                Open
                                                <Icon name="arrow-right" />
                                            </Link>
                                        </td>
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
