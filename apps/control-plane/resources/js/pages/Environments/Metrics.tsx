type Environment = { id: number; name: string; slug: string };
type Status = {
    found: boolean;
    desired?: number;
    ready_replicas?: number;
    available_replicas?: number;
    updated_replicas?: number;
    ready?: boolean;
};
type Pod = {
    name: string;
    phase: string;
    ready: boolean;
    restarts: number;
    node?: string | null;
};

function Stat({ label, value }: { label: string; value: number | string }) {
    return (
        <div className="rounded-lg border p-4">
            <p className="text-xs uppercase tracking-wide text-neutral-500">{label}</p>
            <p className="mt-1 text-2xl font-semibold">{value}</p>
        </div>
    );
}

export default function EnvironmentMetrics({
    environment,
    status,
    pods,
}: {
    environment: Environment;
    status: Status;
    pods: Pod[];
}) {
    return (
        <main className="mx-auto max-w-4xl p-8">
            <a className="text-sm underline" href={`/environments/${environment.slug}`}>
                {environment.name}
            </a>

            <h1 className="mt-4 text-3xl font-semibold">{environment.name} metrics</h1>

            <div className="mt-6 grid grid-cols-2 gap-4 md:grid-cols-4">
                <Stat label="Desired" value={status.desired ?? '—'} />
                <Stat label="Ready" value={status.ready_replicas ?? 0} />
                <Stat label="Available" value={status.available_replicas ?? 0} />
                <Stat label="Pods" value={pods.length} />
            </div>

            <h2 className="mt-10 text-xl font-semibold">Pods</h2>
            {pods.length === 0 ? (
                <p className="mt-2 text-sm text-neutral-500">
                    No pods (the environment may be scaled to zero).
                </p>
            ) : (
                <table className="mt-2 w-full text-left text-sm">
                    <thead>
                        <tr>
                            <th className="border-b py-2">Pod</th>
                            <th className="border-b py-2">Phase</th>
                            <th className="border-b py-2">Ready</th>
                            <th className="border-b py-2">Restarts</th>
                        </tr>
                    </thead>
                    <tbody>
                        {pods.map((pod) => (
                            <tr key={pod.name}>
                                <td className="border-b py-2 font-mono text-xs">{pod.name}</td>
                                <td className="border-b py-2">{pod.phase}</td>
                                <td className="border-b py-2">{pod.ready ? 'yes' : 'no'}</td>
                                <td className="border-b py-2">{pod.restarts}</td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            )}
        </main>
    );
}
