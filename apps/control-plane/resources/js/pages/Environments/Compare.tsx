import { Link } from '@inertiajs/react';

import {
    Badge,
    Page,
    PageHeader,
    Panel,
    PanelHeader,
} from '../../components/ui';

type Deployment = {
    id: number;
    status: string;
    image?: string | null;
    digest?: string | null;
    commit_sha: string;
    triggered_by?: string;
    created_at?: string;
};

type Environment = { name: string; slug: string };

export default function EnvironmentCompare({
    environment,
    from,
    to,
    comparison,
}: {
    environment: Environment;
    from: Deployment;
    to: Deployment;
    comparison: {
        same_image: boolean;
        same_digest: boolean;
        same_commit: boolean;
        same_environment: boolean;
        config: {
            available: boolean;
            same: boolean;
            changes: { key: string; from: unknown; to: unknown }[];
        };
    };
}) {
    const rows = [
        { label: 'Image', left: from.image ?? '—', right: to.image ?? '—', same: comparison.same_image },
        { label: 'Digest', left: from.digest ?? '—', right: to.digest ?? '—', same: comparison.same_digest },
        { label: 'Commit', left: from.commit_sha, right: to.commit_sha, same: comparison.same_commit },
    ];

    return (
        <Page narrow>
            <div className="ui-crumbs">
                <Link
                    className="ui-link"
                    href={`/environments/${environment.slug}/deployments`}
                >
                    {environment.name} deployments
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Compare</span>
            </div>

            <PageHeader
                eyebrow="Environment"
                title={
                    <>
                        Compare #{from.id} → #{to.id}
                    </>
                }
                subtitle={
                    <>
                        {from.status} → {to.status} ·{' '}
                        {comparison.same_environment
                            ? 'same environment'
                            : 'different environments'}
                    </>
                }
            />

            <div className="ui-table-wrap">
                <table className="ui-table">
                    <thead>
                        <tr>
                            <th>Field</th>
                            <th>#{from.id}</th>
                            <th>#{to.id}</th>
                            <th className="text-right">Status</th>
                        </tr>
                    </thead>
                    <tbody>
                        {rows.map((row) => (
                            <tr key={row.label}>
                                <td className="text-[var(--ink-muted)]">{row.label}</td>
                                <td className="ui-mono">{row.left}</td>
                                <td className="ui-mono">{row.right}</td>
                                <td className="text-right">
                                    <Badge tone={row.same ? 'neutral' : 'warning'}>
                                        {row.same ? 'same' : 'changed'}
                                    </Badge>
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            </div>

            <section className="mt-10">
                <Panel>
                    <PanelHeader title="Configuration" />
                    <div className="ui-panel-body">
                        {!comparison.config.available ? (
                            <p className="ui-help">
                                One of these releases has no configuration snapshot; snapshots were
                                added after these releases were created.
                            </p>
                        ) : comparison.config.same ? (
                            <p className="ui-help">No configuration changes.</p>
                        ) : (
                            <div className="ui-list">
                                {comparison.config.changes.map((change) => (
                                    <div
                                        key={change.key}
                                        className="ui-list-row ui-list-row-start"
                                    >
                                        <span className="ui-mono">{change.key}</span>
                                        <span className="flex flex-wrap items-center gap-2">
                                            <span className="ui-mono text-[var(--ink-muted)]">
                                                {change.from === null
                                                    ? '(unset)'
                                                    : JSON.stringify(change.from)}
                                            </span>
                                            <span className="text-[var(--ink-faint)]">→</span>
                                            <span className="ui-mono">
                                                {change.to === null
                                                    ? '(unset)'
                                                    : JSON.stringify(change.to)}
                                            </span>
                                        </span>
                                    </div>
                                ))}
                            </div>
                        )}
                    </div>
                </Panel>
            </section>
        </Page>
    );
}
