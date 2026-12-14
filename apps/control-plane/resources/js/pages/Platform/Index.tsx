type Checkpoint = {
    id: number;
    up_to_id: number;
    row_count: number;
    created_at: string;
    age_seconds: number;
};

type CacheSample = {
    cache: string;
    memory_bytes: number;
    keys: number;
    connected_clients: number;
};

type QueueSample = {
    queue: string;
    depth: number;
};

export default function PlatformIndex({
    applications,
    environments,
    previews,
    deployments,
    last_success,
    checkpoint,
    caches,
    queues,
    rate_limit,
}: {
    applications: number;
    environments: number;
    previews: number;
    deployments: Record<string, number>;
    last_success: number | null;
    checkpoint: Checkpoint | null;
    caches: CacheSample[];
    queues: QueueSample[];
    rate_limit: number;
}) {
    return (
        <main className="mx-auto max-w-5xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>

            <h1 className="mt-4 text-3xl font-semibold">Platform metrics</h1>
            <p className="mt-1 text-sm text-neutral-500">
                The same gauges Prometheus scrapes from <code className="font-mono">/metrics</code>.{' '}
                <a className="underline" href="/notifications">
                    Notification deliveries
                </a>
            </p>

            <section className="mt-6 grid grid-cols-2 gap-3 text-sm md:grid-cols-4">
                {[
                    ['Applications', applications],
                    ['Environments', environments],
                    ['Previews', previews],
                    ['API rate limit/min', rate_limit],
                ].map(([label, value]) => (
                    <div key={String(label)} className="rounded-lg border p-4">
                        <p className="text-neutral-500">{label}</p>
                        <p className="mt-1 text-2xl font-semibold">{value}</p>
                    </div>
                ))}
            </section>

            <section className="mt-6 rounded-lg border p-4 text-sm">
                <h2 className="font-medium">Audit integrity</h2>
                {checkpoint ? (
                    <p className="mt-1 text-neutral-500">
                        Checkpoint #{checkpoint.id} covers rows up to {checkpoint.up_to_id} ({checkpoint.row_count}{' '}
                        rows), created {checkpoint.created_at} ({checkpoint.age_seconds}s ago).{' '}
                        <a className="underline" href="/audit?verify=1">
                            Verify
                        </a>
                    </p>
                ) : (
                    <p className="mt-1 text-neutral-500">No checkpoint has been created yet.</p>
                )}
            </section>

            <section className="mt-6 grid gap-4 md:grid-cols-2">
                <div className="rounded-lg border p-4 text-sm">
                    <h2 className="font-medium">Deployments by status</h2>
                    <ul className="mt-2 divide-y">
                        {Object.entries(deployments).map(([status, count]) => (
                            <li key={status} className="flex justify-between py-1">
                                <span className="font-mono text-xs">{status}</span>
                                <span>{count}</span>
                            </li>
                        ))}
                    </ul>
                    <p className="mt-2 text-neutral-500">
                        Last success: {last_success ? new Date(last_success * 1000).toISOString() : 'never'}
                    </p>
                </div>

                <div className="rounded-lg border p-4 text-sm">
                    <h2 className="font-medium">Queues</h2>
                    {queues.length === 0 ? (
                        <p className="mt-2 text-neutral-500">No queue samples yet.</p>
                    ) : (
                        <ul className="mt-2 divide-y">
                            {queues.map((queue) => (
                                <li key={queue.queue} className="flex justify-between py-1">
                                    <span className="font-mono text-xs">{queue.queue}</span>
                                    <span>{queue.depth}</span>
                                </li>
                            ))}
                        </ul>
                    )}
                </div>
            </section>

            <section className="mt-6 rounded-lg border p-4 text-sm">
                <h2 className="font-medium">Caches</h2>
                {caches.length === 0 ? (
                    <p className="mt-2 text-neutral-500">No cache samples yet.</p>
                ) : (
                    <table className="mt-2 w-full text-left">
                        <thead>
                            <tr>
                                <th className="border-b py-2">Cache</th>
                                <th className="border-b py-2">Memory</th>
                                <th className="border-b py-2">Keys</th>
                                <th className="border-b py-2">Clients</th>
                            </tr>
                        </thead>
                        <tbody>
                            {caches.map((cache) => (
                                <tr key={cache.cache}>
                                    <td className="border-b py-2 font-mono text-xs">{cache.cache}</td>
                                    <td className="border-b py-2">{Math.round(cache.memory_bytes / 1024 / 1024)} MiB</td>
                                    <td className="border-b py-2">{cache.keys}</td>
                                    <td className="border-b py-2">{cache.connected_clients}</td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                )}
            </section>
        </main>
    );
}
