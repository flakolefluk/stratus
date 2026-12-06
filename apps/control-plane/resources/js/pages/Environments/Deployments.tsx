type Deployment = {
    id: number;
    status: string;
    image?: string | null;
    commit_sha: string;
    created_at: string;
};
type Environment = { name: string; slug: string };

export default function EnvironmentDeployments({
    environment,
    deployments,
}: {
    environment: Environment;
    deployments: Deployment[];
}) {
    return (
        <main className="mx-auto max-w-4xl p-8">
            <a className="text-sm underline" href={`/environments/${environment.slug}`}>
                {environment.name}
            </a>

            <h1 className="mt-4 text-3xl font-semibold">Deployments</h1>

            {deployments.length === 0 ? (
                <p className="mt-6 rounded-lg border border-dashed p-8 text-neutral-500">
                    No deployments yet.
                </p>
            ) : (
                <table className="mt-6 w-full text-left text-sm">
                    <thead>
                        <tr>
                            <th className="border-b py-2">Release</th>
                            <th className="border-b py-2">Status</th>
                            <th className="border-b py-2">Image</th>
                            <th className="border-b py-2">Created</th>
                            <th className="border-b py-2"></th>
                        </tr>
                    </thead>
                    <tbody>
                        {deployments.map((deployment) => (
                            <tr key={deployment.id}>
                                <td className="border-b py-2 font-mono text-xs">#{deployment.id}</td>
                                <td className="border-b py-2">{deployment.status}</td>
                                <td className="border-b py-2 font-mono text-xs">
                                    {deployment.image ?? '—'}
                                </td>
                                <td className="border-b py-2 text-xs text-neutral-500">
                                    {deployment.created_at}
                                </td>
                                <td className="border-b py-2 text-right">
                                    <a
                                        className="text-xs underline"
                                        href={`/deployments/${deployment.id}`}
                                    >
                                        Open
                                    </a>
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            )}
        </main>
    );
}
