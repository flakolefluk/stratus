type Resource = {
    name: string;
    spec: Record<string, any>;
    status: Record<string, any> | null;
};

function details(resource: Resource): string {
    const { spec } = resource;

    if (spec.engine) {
        if (spec.external) {
            return `external ${spec.engine} · ${spec.externalHost ?? '?'}:${spec.externalPort ?? '?'}${
                spec.paused ? ' · paused' : ''
            }`;
        }
        return `${spec.engine} ${spec.version ?? ''} · ${spec.storageGb ?? '?'} GB${
            spec.paused ? ' · paused' : ''
        }`;
    }

    if (spec.external) {
        return `external redis · ${spec.externalHost ?? '?'}:${spec.externalPort ?? '?'}${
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
    application,
    csrf_token,
}: {
    title: string;
    rows: Resource[];
    backups?: boolean;
    resource?: 'database' | 'cache' | 'queue';
    application: string;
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
                            <th className="border-b py-2">Preview</th>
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
                                    {resource ? (
                                        <form
                                            method="post"
                                            action={`/applications/${application}/resources/${
                                                resource === 'database'
                                                    ? 'databases'
                                                    : resource === 'cache'
                                                      ? 'caches'
                                                      : 'queues'
                                            }/${row.name}/preview`}
                                        >
                                            <input type="hidden" name="_token" value={csrf_token} />
                                            <input
                                                type="hidden"
                                                name="preview"
                                                value={row.spec.preview === false ? 'true' : 'false'}
                                            />
                                            <button type="submit" className="text-xs underline">
                                                {row.spec.preview === false ? 'attach' : 'skip'}
                                            </button>
                                        </form>
                                    ) : (
                                        '—'
                                    )}
                                </td>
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

type Bucket = {
    credentials_ready?: boolean;
    id: number;
    name: string;
    endpoint: string;
    region: string;
    bucket_name: string;
    path_style: boolean;
};

export default function ApplicationResources({
    application,
    databases,
    caches,
    queues,
    buckets,
    csrf_token,
}: {
    application: Application;
    databases: Resource[];
    caches: Resource[];
    queues: Resource[];
    buckets: Bucket[];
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

            <form
                method="post"
                action={`/applications/${application.slug}/databases`}
                className="mt-3 flex items-end gap-3"
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <input type="hidden" name="external" value="true" />
                <label className="text-sm">
                    <span className="block text-neutral-500">Attach existing database</span>
                    <input
                        type="text"
                        name="name"
                        placeholder="shared-db"
                        required
                        className="mt-1 rounded border px-3 py-2"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Connection URL</span>
                    <input
                        type="text"
                        name="url"
                        placeholder="postgres://user:pass@host:5432/db"
                        required
                        className="mt-1 w-96 rounded border px-3 py-2 font-mono"
                    />
                </label>
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Attach
                </button>
            </form>

            <ResourceTable
                title="Databases"
                rows={databases}
                backups
                resource="database"
                application={application.slug}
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

            <form
                method="post"
                action={`/applications/${application.slug}/caches`}
                className="mt-3 flex items-end gap-3"
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <input type="hidden" name="external" value="true" />
                <label className="text-sm">
                    <span className="block text-neutral-500">Attach existing cache</span>
                    <input
                        type="text"
                        name="name"
                        placeholder="shared-cache"
                        required
                        className="mt-1 rounded border px-3 py-2"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Connection URL</span>
                    <input
                        type="text"
                        name="url"
                        placeholder="rediss://user:pass@host:6379/0"
                        required
                        className="mt-1 w-96 rounded border px-3 py-2 font-mono"
                    />
                </label>
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Attach
                </button>
            </form>

            <ResourceTable
                title="Caches"
                rows={caches}
                resource="cache"
                application={application.slug}
                csrf_token={csrf_token}
            />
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

            <ResourceTable
                title="Queues"
                rows={queues}
                resource="queue"
                application={application.slug}
                csrf_token={csrf_token}
            />

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Object storage buckets</h2>
                <a
                    className="mt-1 inline-block text-sm underline"
                    href={`/applications/${application.slug}/buckets/export`}
                >
                    Download buckets CSV
                </a>
                <p className="mt-1 text-sm text-neutral-500">
                    External S3-compatible buckets. Create one, then link it to an
                    environment with <span className="font-mono">env-update --resource &lt;name&gt;</span>.
                </p>
                <ul className="mt-3 divide-y rounded border text-sm">
                    {buckets.map((bucket) => (
                        <li key={bucket.id} className="flex items-center justify-between gap-3 px-3 py-2">
                            <span>
                                <a className="font-mono underline" href={`/buckets/${bucket.name}`}>
                                    {bucket.name}
                                </a>
                                <span className="ml-2 text-neutral-500">
                                    {bucket.endpoint} · {bucket.bucket_name} · {bucket.region}
                                </span>
                                {bucket.credentials_ready === false ? (
                                    <a
                                        href={`/buckets/${bucket.name}`}
                                        className="ml-2 text-xs font-medium text-red-700 underline"
                                    >
                                        credentials missing
                                    </a>
                                ) : null}
                            </span>
                            <form method="post" action={`/buckets/${bucket.name}/delete`}>
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="text-red-700 underline">
                                    Remove
                                </button>
                            </form>
                        </li>
                    ))}
                </ul>
                {buckets.length === 0 && (
                    <p className="mt-2 text-sm text-neutral-500">No buckets attached.</p>
                )}
                <form
                    method="post"
                    action={`/applications/${application.slug}/buckets`}
                    className="mt-4 grid grid-cols-2 items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Name</span>
                        <input name="name" placeholder="siren-uploads" required className="mt-1 w-full rounded border px-3 py-2" />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">S3 bucket</span>
                        <input name="bucket_name" placeholder="siren-uploads" required className="mt-1 w-full rounded border px-3 py-2" />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Endpoint</span>
                        <input
                            name="endpoint"
                            placeholder="https://s3.example.com (or leave blank for bundled)"
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Region</span>
                        <input name="region" defaultValue="us-east-1" className="mt-1 w-full rounded border px-3 py-2" />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Access key ID</span>
                        <input name="access_key_id" required className="mt-1 w-full rounded border px-3 py-2" />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Secret access key</span>
                        <input type="password" name="secret_access_key" required className="mt-1 w-full rounded border px-3 py-2" />
                    </label>
                    <label className="flex items-center gap-2 text-sm">
                        <input type="checkbox" name="path_style" value="true" />
                        Path-style endpoint
                    </label>
                    <button type="submit" className="w-fit rounded-lg border px-3 py-2 text-sm font-medium">
                        Attach bucket
                    </button>
                </form>
            </section>
        </main>
    );
}
