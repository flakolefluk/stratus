type Deployment = {
    id: number;
    commit_sha: string;
    status: string;
    triggered_by: string;
    failure_reason?: string | null;
};

type Config = {
    env?: Record<string, string>;
    resources?: string[];
    healthPath?: string;
    healthPeriodSeconds?: number;
    [key: string]: unknown;
};

export default function DeploymentShow({
    deployment,
    config,
    csrf_token,
}: {
    deployment: Deployment;
    config: Config | null;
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
            {config && (
                <section className="mt-8">
                    <h2 className="text-xl font-semibold">Configuration snapshot</h2>
                    <p className="mt-1 text-sm text-neutral-500">
                        What this release applied. Sensitive values are masked.
                    </p>
                    {config.env && Object.keys(config.env).length > 0 && (
                        <table className="mt-3 w-full text-left text-sm">
                            <tbody>
                                {Object.entries(config.env)
                                    .sort(([left], [right]) => left.localeCompare(right))
                                    .map(([key, value]) => (
                                        <tr key={key}>
                                            <td className="border-b py-1 font-mono text-xs">{key}</td>
                                            <td className="border-b py-1 font-mono text-xs text-neutral-500">
                                                {value}
                                            </td>
                                        </tr>
                                    ))}
                            </tbody>
                        </table>
                    )}
                    <dl className="mt-3 grid grid-cols-2 gap-2 text-sm">
                        {Object.entries(config)
                            .filter(([key]) => key !== 'env')
                            .map(([key, value]) => (
                                <div key={key} className="contents">
                                    <dt className="font-mono text-xs text-neutral-500">{key}</dt>
                                    <dd className="font-mono text-xs">
                                        {JSON.stringify(value)?.replace(/^"|"$/g, '')}
                                    </dd>
                                </div>
                            ))}
                    </dl>
                </section>
            )}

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
