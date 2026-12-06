type Resource = {
    name: string;
    spec: Record<string, any>;
    status: Record<string, any> | null;
};

function details(resource: Resource): string {
    const { spec } = resource;

    if (spec.engine) {
        return `${spec.engine} ${spec.version ?? ''} · ${spec.storageGb ?? '?'} GB${
            spec.paused ? ' · paused' : ''
        }`;
    }

    if (spec.sizeMb !== undefined) {
        return `${spec.sizeMb} MB · ${spec.evictionPolicy ?? 'allkeys-lru'}${
            spec.paused ? ' · paused' : ''
        }`;
    }

    if (spec.maxWorkers !== undefined) {
        return `queue ${spec.name ?? 'default'} · ${
            spec.desiredWorkers ?? spec.maxWorkers
        } of ${spec.maxWorkers} worker(s)`;
    }

    return '—';
}

function ResourceTable({
    title,
    rows,
    backups = false,
    resource,
    csrf_token,
}: {
    title: string;
    rows: Resource[];
    backups?: boolean;
    resource?: 'database' | 'cache';
    csrf_token: string;
}) {
    return (
        <section className="mt-8">
            <h2 className="text-xl font-semibold">{title}</h2>

            {rows.length === 0 ? (
                <p className="mt-2 text-sm text-neutral-500">None yet.</p>
            ) : (
                <table className="mt-2 w-full text-left text-sm">
                    <thead>
                        <tr>
                            <th className="border-b py-2">Name</th>
                            <th className="border-b py-2">Details</th>
                            <th className="border-b py-2">Status</th>
                        </tr>
                    </thead>
                    <tbody>
                        {rows.map((row) => (
                            <tr key={row.name}>
                                <td className="border-b py-2 font-mono">
                                    {resource === 'database' ? (
                                        <a className="underline" href={`/databases/${row.name}`}>
                                            {row.name}
                                        </a>
                                    ) : resource === 'cache' ? (
                                        <a className="underline" href={`/caches/${row.name}`}>
                                            {row.name}
                                        </a>
                                    ) : (
                                        <a className="underline" href={`/queues/${row.name}`}>
                                            {row.name}
                                        </a>
                                    )}
                                    {backups ? (
                                        <a
                                            className="ml-2 text-xs underline"
                                            href={`/databases/${row.name}/backups`}
                                        >
                                            Backups
                                        </a>
                                    ) : null}
                                    {resource ? (
                                        <form
                                            method="post"
                                            action={`/${resource}s/${row.name}/${row.spec.paused ? 'resume' : 'pause'}`}
                                            className="ml-2 inline"
                                        >
                                            <input type="hidden" name="_token" value={csrf_token} />
                                            <button type="submit" className="text-xs underline">
                                                {row.spec.paused ? 'Resume' : 'Pause'}
                                            </button>
                                        </form>
                                    ) : null}
                                </td>
                                <td className="border-b py-2">{details(row)}</td>
                                <td className="border-b py-2">
                                    {row.status?.ready ? 'Ready' : 'Provisioning'}
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            )}
        </section>
    );
}

type Application = {
    id: number;
    name: string;
    slug: string;
};

export default function ApplicationResources({
    application,
    databases,
    caches,
    queues,
    csrf_token,
}: {
    application: Application;
    databases: Resource[];
    caches: Resource[];
    queues: Resource[];
    csrf_token: string;
}) {
    return (
        <main className="mx-auto max-w-3xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>

            <h1 className="mt-4 text-3xl font-semibold">
                {application.name} resources
            </h1>
            <p className="mt-1 text-sm text-neutral-500">
                Managed databases, caches, and queue workers.
            </p>

            <form
                method="post"
                action={`/applications/${application.slug}/databases`}
                className="mt-8 flex items-end gap-3"
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <label className="text-sm">
                    <span className="block text-neutral-500">New database</span>
                    <input
                        type="text"
                        name="name"
                        placeholder="my-app-db"
                        required
                        className="mt-1 rounded border px-3 py-2"
                    />
                </label>
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Create
                </button>
            </form>

            <ResourceTable
                title="Databases"
                rows={databases}
                backups
                resource="database"
                csrf_token={csrf_token}
            />
            <form
                method="post"
                action={`/applications/${application.slug}/caches`}
                className="mt-8 flex items-end gap-3"
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <label className="text-sm">
                    <span className="block text-neutral-500">New cache</span>
                    <input
                        type="text"
                        name="name"
                        placeholder="my-app-cache"
                        required
                        className="mt-1 rounded border px-3 py-2"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Size (MB)</span>
                    <input
                        type="number"
                        name="size_mb"
                        min={250}
                        defaultValue={256}
                        className="mt-1 w-28 rounded border px-3 py-2"
                    />
                </label>
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Create
                </button>
            </form>

            <ResourceTable title="Caches" rows={caches} resource="cache" csrf_token={csrf_token} />
            <form
                method="post"
                action={`/applications/${application.slug}/queues`}
                className="mt-8 flex items-end gap-3"
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <label className="text-sm">
                    <span className="block text-neutral-500">New worker</span>
                    <input
                        type="text"
                        name="name"
                        placeholder="my-app-worker"
                        required
                        className="mt-1 rounded border px-3 py-2"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Environment</span>
                    <input
                        type="text"
                        name="environment"
                        defaultValue="production"
                        required
                        className="mt-1 rounded border px-3 py-2"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Queue</span>
                    <input
                        type="text"
                        name="queue_name"
                        defaultValue="default"
                        className="mt-1 w-28 rounded border px-3 py-2"
                    />
                </label>
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Create
                </button>
            </form>

            <form
                method="post"
                action="/queues/autoscale"
                className="mt-6"
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <button
                    type="submit"
                    className="rounded-lg border px-3 py-2 text-sm font-medium"
                >
                    Scale queues from backlog
                </button>
            </form>

            <ResourceTable title="Queues" rows={queues} csrf_token={csrf_token} />
        </main>
    );
}
