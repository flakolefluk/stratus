type Deployment = {
    id: number;
    commit_sha: string;
    status: string;
    triggered_by: string;
    failure_reason?: string | null;
};

export default function DeploymentShow({
    deployment,
    csrf_token,
}: {
    deployment: Deployment;
    csrf_token: string;
}) {
    return (
        <main className="mx-auto max-w-3xl p-8">
            <h1 className="text-3xl font-semibold">Deployment #{deployment.id}</h1>
            <a className="mt-2 inline-block text-sm underline" href={`/deployments/${deployment.id}/logs`}>
                Build logs
            </a>
            <p className="mt-1 text-neutral-500">
                {deployment.commit_sha} · {deployment.status} · {deployment.triggered_by}
            </p>
            <form
                method="post"
                action={`/deployments/${deployment.id}/cancel`}
                className="mt-6"
                onSubmit={(event) => {
                    if (!window.confirm(`Cancel deployment #${deployment.id}?`)) {
                        event.preventDefault();
                    }
                }}
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <button type="submit" className="text-xs underline text-red-700">
                    Cancel deployment
                </button>
            </form>

            <form
                method="post"
                action={`/deployments/${deployment.id}/retry`}
                className="mt-6"
                onSubmit={(event) => {
                    if (!window.confirm(`Retry deployment #${deployment.id}?`)) {
                        event.preventDefault();
                    }
                }}
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <button
                    type="submit"
                    className="rounded-lg border px-3 py-2 text-sm font-medium"
                >
                    Retry deployment
                </button>
            </form>

            {deployment.failure_reason ? (
                <pre className="mt-6 overflow-auto rounded-lg bg-red-50 p-4 text-sm text-red-900">
                    {deployment.failure_reason}
                </pre>
            ) : null}
        </main>
    );
}
