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
        <main className="mx-auto max-w-4xl p-8">
            <a className="text-sm underline" href={`/environments/${environment.slug}`}>
                {environment.name}
            </a>

            <h1 className="mt-4 text-3xl font-semibold">Deployments</h1>
            <a
                className="mt-1 inline-block text-sm underline"
                href={`/environments/${environment.slug}/deployments/export`}
            >
                Download deployments CSV
            </a>
            {duration_summary.count > 0 ? (
                <p className="mt-1 text-sm text-neutral-500">
                    {duration_summary.count} deployment{duration_summary.count === 1 ? '' : 's'} with durations · avg{' '}
                    {duration(duration_summary.average_seconds)} · p50 {duration(duration_summary.p50_seconds)} · p95{' '}
                    {duration(duration_summary.p95_seconds)} · max{' '}
                    {duration(duration_summary.max_seconds)}
                </p>
            ) : null}
            {duration_summary.count > 0 ? (
                <p className="mt-1 text-xs text-neutral-500">
                    &lt;5s {duration_summary.buckets.under_5s} · &lt;30s {duration_summary.buckets.under_30s} · &lt;2m{' '}
                    {duration_summary.buckets.under_2m} · &lt;10m {duration_summary.buckets.under_10m} · 10m+{' '}
                    {duration_summary.buckets.over_10m}
                </p>
            ) : null}
            {duration_summary.count > 0 ? (
                <a
                    className="mt-1 inline-block text-sm underline"
                    href={`/environments/${environment.slug}/deployments/durations/export?days=7`}
                >
                    Export durations CSV
                </a>
            ) : null}

            {deployments.length >= 2 ? (
                <form
                    method="get"
                    action={`/environments/${environment.slug}/deployments/compare`}
                    className="mt-4 flex items-end gap-3"
                >
                    <label className="text-sm">
                        <span className="block text-neutral-500">From</span>
                        <select
                            name="from"
                            defaultValue={deployments[1].id}
                            className="mt-1 rounded border px-3 py-2"
                        >
                            {deployments.map((deployment) => (
                                <option key={deployment.id} value={deployment.id}>
                                    #{deployment.id} {deployment.commit_sha?.slice(0, 10)}
                                </option>
                            ))}
                        </select>
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">To</span>
                        <select
                            name="to"
                            defaultValue={deployments[0].id}
                            className="mt-1 rounded border px-3 py-2"
                        >
                            {deployments.map((deployment) => (
                                <option key={deployment.id} value={deployment.id}>
                                    #{deployment.id} {deployment.commit_sha?.slice(0, 10)}
                                </option>
                            ))}
                        </select>
                    </label>
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        Compare
                    </button>
                </form>
            ) : null}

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
                            <th className="border-b py-2">Duration</th>
                            <th className="border-b py-2"></th>
                        </tr>
                    </thead>
                    <tbody>
                        {deployments.map((deployment) => (
                            <tr key={deployment.id}>
                                <td className="border-b py-2 font-mono text-xs">#{deployment.id}</td>
                                <td className="border-b py-2">
                                    {deployment.status}
                                    {deployment.status === 'queued' && !deployment.approved_at ? (
                                        <span className="ml-2 rounded bg-amber-100 px-1 text-[10px] font-medium uppercase text-amber-800">
                                            waiting {Math.max(0, Math.floor((Date.now() - Date.parse(deployment.created_at)) / 3_600_000))}h
                                        </span>
                                    ) : null}
                                </td>
                                <td className="border-b py-2 font-mono text-xs">
                                    {deployment.image ?? '—'}
                                </td>
                                <td className="border-b py-2 text-xs text-neutral-500">
                                    {deployment.created_at}
                                </td>
                                <td className="border-b py-2 text-xs">{duration(deployment.duration_seconds)}</td>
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
