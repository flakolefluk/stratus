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
        <main className="mx-auto max-w-4xl p-8">
            <a className="text-sm underline" href={`/environments/${environment.slug}/deployments`}>
                {environment.name} deployments
            </a>
            <h1 className="mt-4 text-3xl font-semibold">
                Compare #{from.id} → #{to.id}
            </h1>
            <p className="mt-1 text-sm text-neutral-500">
                {from.status} → {to.status} ·{' '}
                {comparison.same_environment ? 'same environment' : 'different environments'}
            </p>

            <table className="mt-6 w-full text-left text-sm">
                <thead>
                    <tr>
                        <th className="border-b py-2">Field</th>
                        <th className="border-b py-2">#{from.id}</th>
                        <th className="border-b py-2">#{to.id}</th>
                        <th className="border-b py-2"></th>
                    </tr>
                </thead>
                <tbody>
                    {rows.map((row) => (
                        <tr key={row.label}>
                            <td className="border-b py-2 text-neutral-500">{row.label}</td>
                            <td className="border-b py-2 font-mono text-xs">{row.left}</td>
                            <td className="border-b py-2 font-mono text-xs">{row.right}</td>
                            <td className="border-b py-2 text-right">
                                {row.same ? (
                                    <span className="text-neutral-500">same</span>
                                ) : (
                                    <span className="font-medium text-amber-700">changed</span>
                                )}
                            </td>
                        </tr>
                    ))}
                </tbody>
            </table>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Configuration</h2>
                {!comparison.config.available ? (
                    <p className="mt-2 text-sm text-neutral-500">
                        One of these releases has no configuration snapshot; snapshots were
                        added after these releases were created.
                    </p>
                ) : comparison.config.same ? (
                    <p className="mt-2 text-sm text-neutral-500">No configuration changes.</p>
                ) : (
                    <ul className="mt-2 space-y-1 text-sm">
                        {comparison.config.changes.map((change) => (
                            <li key={change.key} className="flex flex-wrap gap-2">
                                <span className="font-mono text-xs">{change.key}</span>
                                <span className="font-mono text-xs text-neutral-500">
                                    {change.from === null ? '(unset)' : JSON.stringify(change.from)}
                                </span>
                                <span className="text-neutral-400">→</span>
                                <span className="font-mono text-xs">
                                    {change.to === null ? '(unset)' : JSON.stringify(change.to)}
                                </span>
                            </li>
                        ))}
                    </ul>
                )}
            </section>
        </main>
    );
}
