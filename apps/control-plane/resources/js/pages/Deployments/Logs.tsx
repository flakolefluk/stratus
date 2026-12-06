type Deployment = {
    id: number;
    commit_sha: string;
    status: string;
    logs?: string | null;
};

export default function DeploymentLogs({
    deployment,
    logs,
}: {
    deployment: Deployment;
    logs: string | null;
}) {
    return (
        <main className="mx-auto max-w-4xl p-8">
            <a className="text-sm underline" href={`/deployments/${deployment.id}`}>
                Deployment #{deployment.id}
            </a>

            <h1 className="mt-4 text-2xl font-semibold">Build logs</h1>
            {logs ? (
                <a
                    className="mt-1 inline-block text-sm underline"
                    href={`/deployments/${deployment.id}/logs/download`}
                >
                    Download .log
                </a>
            ) : null}
            <p className="mt-1 text-sm text-neutral-500">
                {deployment.commit_sha} · {deployment.status}
            </p>

            {logs ? (
                <pre className="mt-6 overflow-x-auto rounded-lg bg-neutral-950 p-4 text-xs leading-5 text-neutral-100">
                    {logs}
                </pre>
            ) : (
                <p className="mt-6 rounded-lg border border-dashed p-6 text-neutral-500">
                    No logs were recorded for this deployment.
                </p>
            )}
        </main>
    );
}
