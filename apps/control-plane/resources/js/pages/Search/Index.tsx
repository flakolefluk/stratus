import Highlight from '../../components/Highlight';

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
        <main className="mx-auto max-w-4xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>
            <h1 className="mt-4 text-3xl font-semibold">Search</h1>

            <form method="get" action="/search" className="mt-4 flex items-end gap-3">
                <label className="text-sm">
                    <span className="block text-neutral-500">Find applications, environments, resources, domains</span>
                    <input
                        type="text"
                        name="q"
                        defaultValue={q ?? ''}
                        autoFocus
                        className="mt-1 w-96 rounded border px-3 py-2"
                    />
                </label>
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Search
                </button>
            </form>

            {results.query ? (
                <p className="mt-4 text-sm text-neutral-500">
                    {results.total} result{results.total === 1 ? '' : 's'} for “{results.query}”.
                </p>
            ) : (
                <p className="mt-6 rounded-lg border border-dashed p-8 text-neutral-500">
                    Type a name, slug, or hostname to search.
                </p>
            )}

            {results.applications.length > 0 && (
                <section className="mt-6">
                    <h2 className="text-lg font-semibold">Applications</h2>
                    <ul className="mt-2 space-y-1 text-sm">
                        {results.applications.map((application) => (
                            <li key={application.slug}>
                                <a className="underline" href={`/applications/${application.slug}`}>
                                    <Highlight text={application.name} query={results.query} />
                                </a>{' '}
                                <span className="text-neutral-500">
                                    <Highlight text={application.slug} query={results.query} /> ·{' '}
                                    {application.region} · {application.runtime}
                                </span>
                            </li>
                        ))}
                    </ul>
                </section>
            )}

            {results.environments.length > 0 && (
                <section className="mt-6">
                    <h2 className="text-lg font-semibold">Environments</h2>
                    <ul className="mt-2 space-y-1 text-sm">
                        {results.environments.map((environment) => (
                            <li key={environment.slug}>
                                <a className="underline" href={`/environments/${environment.slug}`}>
                                    <Highlight text={environment.name} query={results.query} />
                                </a>{' '}
                                <span className="text-neutral-500">
                                    <Highlight text={environment.slug} query={results.query} /> ·{' '}
                                    {environment.status} · {environment.branch}
                                </span>
                            </li>
                        ))}
                    </ul>
                </section>
            )}

            {results.resources.length > 0 && (
                <section className="mt-6">
                    <h2 className="text-lg font-semibold">Managed resources</h2>
                    <ul className="mt-2 space-y-1 text-sm">
                        {results.resources.map((resource) => (
                            <li key={`${resource.kind}-${resource.name}`}>
                                <a
                                    className="underline"
                                    href={`/${resource.kind === 'database' ? 'databases' : `${resource.kind}s`}/${resource.name}`}
                                >
                                    <Highlight text={resource.name} query={results.query} />
                                </a>{' '}
                                <span className="text-neutral-500">
                                    {resource.kind} ·{' '}
                                    <Highlight text={resource.application} query={results.query} />
                                    {resource.environment ? (
                                        <>
                                            {' · '}
                                            <Highlight text={resource.environment} query={results.query} />
                                        </>
                                    ) : (
                                        ''
                                    )}
                                </span>
                            </li>
                        ))}
                    </ul>
                </section>
            )}

            {results.buckets.length > 0 && (
                <section className="mt-6">
                    <h2 className="text-lg font-semibold">Buckets</h2>
                    <ul className="mt-2 space-y-1 text-sm">
                        {results.buckets.map((bucket) => (
                            <li key={bucket.name}>
                                <a className="underline" href={`/buckets/${bucket.name}`}>
                                    <Highlight text={bucket.name} query={results.query} />
                                </a>{' '}
                                <span className="text-neutral-500">
                                    {bucket.application ? (
                                        <Highlight text={bucket.application} query={results.query} />
                                    ) : (
                                        '-'
                                    )}{' '}
                                    · {bucket.endpoint}
                                </span>
                            </li>
                        ))}
                    </ul>
                </section>
            )}

            {results.domains.length > 0 && (
                <section className="mt-6">
                    <h2 className="text-lg font-semibold">Domains</h2>
                    <ul className="mt-2 space-y-1 text-sm">
                        {results.domains.map((domain) => (
                            <li key={domain.hostname}>
                                <a className="underline" href={`/environments/${domain.environment}`}>
                                    <Highlight text={domain.hostname} query={results.query} />
                                </a>{' '}
                                <span className="text-neutral-500">
                                    {domain.kind} · {domain.status} ·{' '}
                                    {domain.environment ? (
                                        <Highlight text={domain.environment} query={results.query} />
                                    ) : (
                                        '-'
                                    )}
                                </span>
                            </li>
                        ))}
                    </ul>
                </section>
            )}
        </main>
    );
}
