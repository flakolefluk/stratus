import { Link } from '@inertiajs/react';

import Highlight from '../../components/Highlight';
import { Icon } from '../../components/icons';
import { EmptyState, Field, Input, Page, PageHeader, Panel } from '../../components/ui';

type Results = {
    query: string;
    applications: { name: string; slug: string; region: string; runtime: string }[];
    environments: { name: string; slug: string; status: string; branch: string }[];
    resources: { kind: string; name: string; application: string; environment?: string | null }[];
    buckets: { name: string; application?: string | null; endpoint: string }[];
    domains: { hostname: string; kind: string; status: string; environment?: string | null }[];
    total: number;
};

export default function SearchIndex({ results, q }: { results: Results; q?: string | null }) {
    return (
        <Page narrow>
            <div className="ui-crumbs">
                <Link className="ui-link" href="/">
                    Applications
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Search</span>
            </div>

            <PageHeader eyebrow="Workspace" title="Search" />

            <Panel className="mt-4">
                <form method="get" action="/search">
                    <div className="ui-panel-body">
                        <div className="flex flex-wrap items-end gap-3">
                            <Field
                                label="Find applications, environments, resources, domains"
                                className="min-w-[260px] flex-1"
                            >
                                <Input type="text" name="q" defaultValue={q ?? ''} autoFocus />
                            </Field>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                <Icon name="search" />
                                Search
                            </button>
                        </div>
                    </div>
                </form>
            </Panel>

            {results.query ? (
                <p className="mt-4 text-sm text-[var(--ink-muted)]">
                    {results.total} result{results.total === 1 ? '' : 's'} for “{results.query}”.
                </p>
            ) : (
                <div className="mt-6">
                    <EmptyState title="Type a name, slug, or hostname to search." />
                </div>
            )}

            {results.applications.length > 0 && (
                <section className="mt-6">
                    <div className="mb-2">
                        <h2 className="ui-section-title">Applications</h2>
                    </div>
                    <div className="ui-list">
                        {results.applications.map((application) => (
                            <div key={application.slug} className="ui-list-row">
                                <div className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-1">
                                    <Link
                                        className="ui-link"
                                        href={`/applications/${application.slug}`}
                                    >
                                        <Highlight text={application.name} query={results.query} />
                                    </Link>
                                    <span className="text-xs text-[var(--ink-muted)]">
                                        <Highlight text={application.slug} query={results.query} /> ·{' '}
                                        {application.region} · {application.runtime}
                                    </span>
                                </div>
                            </div>
                        ))}
                    </div>
                </section>
            )}

            {results.environments.length > 0 && (
                <section className="mt-6">
                    <div className="mb-2">
                        <h2 className="ui-section-title">Environments</h2>
                    </div>
                    <div className="ui-list">
                        {results.environments.map((environment) => (
                            <div key={environment.slug} className="ui-list-row">
                                <div className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-1">
                                    <Link
                                        className="ui-link"
                                        href={`/environments/${environment.slug}`}
                                    >
                                        <Highlight text={environment.name} query={results.query} />
                                    </Link>
                                    <span className="text-xs text-[var(--ink-muted)]">
                                        <Highlight text={environment.slug} query={results.query} /> ·{' '}
                                        {environment.status} · {environment.branch}
                                    </span>
                                </div>
                            </div>
                        ))}
                    </div>
                </section>
            )}

            {results.resources.length > 0 && (
                <section className="mt-6">
                    <div className="mb-2">
                        <h2 className="ui-section-title">Managed resources</h2>
                    </div>
                    <div className="ui-list">
                        {results.resources.map((resource) => (
                            <div key={`${resource.kind}-${resource.name}`} className="ui-list-row">
                                <div className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-1">
                                    <Link
                                        className="ui-link"
                                        href={`/${resource.kind === 'database' ? 'databases' : `${resource.kind}s`}/${resource.name}`}
                                    >
                                        <Highlight text={resource.name} query={results.query} />
                                    </Link>
                                    <span className="text-xs text-[var(--ink-muted)]">
                                        {resource.kind} ·{' '}
                                        <Highlight text={resource.application} query={results.query} />
                                        {resource.environment ? (
                                            <>
                                                {' · '}
                                                <Highlight
                                                    text={resource.environment}
                                                    query={results.query}
                                                />
                                            </>
                                        ) : (
                                            ''
                                        )}
                                    </span>
                                </div>
                            </div>
                        ))}
                    </div>
                </section>
            )}

            {results.buckets.length > 0 && (
                <section className="mt-6">
                    <div className="mb-2">
                        <h2 className="ui-section-title">Buckets</h2>
                    </div>
                    <div className="ui-list">
                        {results.buckets.map((bucket) => (
                            <div key={bucket.name} className="ui-list-row">
                                <div className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-1">
                                    <Link className="ui-link" href={`/buckets/${bucket.name}`}>
                                        <Highlight text={bucket.name} query={results.query} />
                                    </Link>
                                    <span className="text-xs text-[var(--ink-muted)]">
                                        {bucket.application ? (
                                            <Highlight
                                                text={bucket.application}
                                                query={results.query}
                                            />
                                        ) : (
                                            '-'
                                        )}{' '}
                                        · {bucket.endpoint}
                                    </span>
                                </div>
                            </div>
                        ))}
                    </div>
                </section>
            )}

            {results.domains.length > 0 && (
                <section className="mt-6">
                    <div className="mb-2">
                        <h2 className="ui-section-title">Domains</h2>
                    </div>
                    <div className="ui-list">
                        {results.domains.map((domain) => (
                            <div key={domain.hostname} className="ui-list-row">
                                <div className="flex min-w-0 flex-wrap items-baseline gap-x-2 gap-y-1">
                                    <Link
                                        className="ui-link"
                                        href={`/environments/${domain.environment}`}
                                    >
                                        <Highlight text={domain.hostname} query={results.query} />
                                    </Link>
                                    <span className="text-xs text-[var(--ink-muted)]">
                                        {domain.kind} · {domain.status} ·{' '}
                                        {domain.environment ? (
                                            <Highlight
                                                text={domain.environment}
                                                query={results.query}
                                            />
                                        ) : (
                                            '-'
                                        )}
                                    </span>
                                </div>
                            </div>
                        ))}
                    </div>
                </section>
            )}
        </Page>
    );
}
