import { Link } from '@inertiajs/react';

import { Icon } from '../../components/icons';
import { EmptyState, Page, PageHeader } from '../../components/ui';

type Quotas = {
    applications: number | null;
    environments: number | null;
    databases: number | null;
    caches: number | null;
    queues: number | null;
    previews: number | null;
};

type Organization = {
    id: number;
    name: string;
    slug: string;
    applications: number;
    quotas: Quotas;
};

function quota(value: number | null): string {
    return value === null ? 'unlimited' : String(value);
}

export default function OrganizationsIndex({
    organizations,
}: {
    organizations: Organization[];
}) {
    return (
        <Page>
            <div className="ui-crumbs">
                <Link className="ui-link" href="/">
                    Applications
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Organizations</span>
            </div>

            <PageHeader
                eyebrow="Manage"
                title="Organizations"
                subtitle="Application counts and per-organization quotas."
                actions={
                    <Link href="/organizations/export" className="ui-btn ui-btn-secondary">
                        <Icon name="download" />
                        Download organizations CSV
                    </Link>
                }
            />

            {organizations.length === 0 ? (
                <EmptyState
                    title="No organizations yet"
                    description="Organizations group applications, members, quotas, and audit webhooks on this control plane."
                />
            ) : (
                <div className="ui-table-wrap">
                    <table className="ui-table">
                        <thead>
                            <tr>
                                <th>Organization</th>
                                <th>Apps</th>
                                <th>Applications</th>
                                <th>Environments</th>
                                <th>Databases</th>
                                <th>Caches</th>
                                <th>Queues</th>
                                <th>Previews</th>
                            </tr>
                        </thead>
                        <tbody>
                            {organizations.map((organization) => (
                                <tr key={organization.id}>
                                    <td>
                                        <div className="flex flex-wrap items-center gap-2">
                                            <Link
                                                href={`/organizations/${organization.slug}`}
                                                className="ui-link text-[13px] font-[560]"
                                            >
                                                {organization.name}
                                            </Link>
                                            <span className="ui-mono text-[var(--ink-muted)]">
                                                {organization.slug}
                                            </span>
                                        </div>
                                    </td>
                                    <td>{organization.applications}</td>
                                    <td>{quota(organization.quotas.applications)}</td>
                                    <td>{quota(organization.quotas.environments)}</td>
                                    <td>{quota(organization.quotas.databases)}</td>
                                    <td>{quota(organization.quotas.caches)}</td>
                                    <td>{quota(organization.quotas.queues)}</td>
                                    <td>{quota(organization.quotas.previews)}</td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            )}
        </Page>
    );
}
