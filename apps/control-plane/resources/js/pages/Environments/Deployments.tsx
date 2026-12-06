type Deployment = {
    id: number;
    status: string;
    image?: string | null;
    commit_sha: string;
    created_at: string;
    approved_at?: string | null;
};
type Environment = { name: string; slug: string };

export default function EnvironmentDeployments({
    environment,
    deployments,
    csrf_token,
}: {
    environment: Environment;
    deployments: Deployment[];
    csrf_token: string;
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
                                    <div className="flex items-center justify-end gap-3">
                                        {deployment.status === 'queued' && !deployment.approved_at ? (
                                            <>
                                                <form
                                                    method="post"
                                                    action={`/deployments/${deployment.id}/approve`}
                                                >
                                                    <input type="hidden" name="_token" value={csrf_token} />
                                                    <button type="submit" className="text-xs underline">
                                                        Approve
                                                    </button>
                                                </form>
                                                <form
                                                    method="post"
                                                    action={`/deployments/${deployment.id}/reject`}
                                                >
                                                    <input type="hidden" name="_token" value={csrf_token} />
                                                    <button type="submit" className="text-xs text-red-700 underline">
                                                        Reject
                                                    </button>
                                                </form>
                                            </>
                                        ) : null}
                                        <a
                                            className="text-xs underline"
                                            href={`/deployments/${deployment.id}`}
                                        >
                                            Open
                                        </a>
                                    </div>
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            )}
        </main>
    );
}
