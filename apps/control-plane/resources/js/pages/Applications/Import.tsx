type Organization = { id: number; name: string; slug: string };

type Plan = {
    application: { slug: string; name: string; exists: boolean };
    environments: { slug: string; host: string; exists: boolean }[];
    skipped_previews?: string[];
    resources: Record<string, { old: string; name: string; exists: boolean }[]>;
    buckets: { old: string; name: string; exists: boolean; credentials: boolean }[];
    reverbs?: {
        environment: string;
        name: string;
        host: string | null;
        host_conflict: boolean;
        replicas: number;
        exists: boolean;
    }[];
    conflicts: string[];
    creatable: boolean;
};

export default function ApplicationImport({
    organizations,
    organization_id,
    plan,
    manifest,
    slug,
    name,
    prefix,
    csrf_token,
}: {
    organizations: Organization[];
    organization_id: number;
    plan: Plan | null;
    manifest: string;
    slug: string | null;
    name: string | null;
    prefix: string | null;
    csrf_token: string;
}) {
    return (
        <main className="mx-auto max-w-4xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>
            <h1 className="mt-4 text-3xl font-semibold">Import application</h1>
            <p className="mt-1 text-sm text-neutral-500">
                Paste an export manifest, preview the planned names and conflicts, then confirm.
            </p>

            <form method="post" action="/applications/import/preview" className="mt-6 space-y-3">
                <input type="hidden" name="_token" value={csrf_token} />
                <label className="block text-sm">
                    <span className="block text-neutral-500">Organization</span>
                    <select
                        name="organization_id"
                        defaultValue={organization_id}
                        className="mt-1 rounded border px-3 py-2"
                    >
                        {organizations.map((organization) => (
                            <option key={organization.id} value={organization.id}>
                                {organization.name} ({organization.slug})
                            </option>
                        ))}
                    </select>
                </label>
                <div className="grid grid-cols-3 gap-3">
                    <label className="text-sm">
                        <span className="block text-neutral-500">New slug (optional)</span>
                        <input
                            type="text"
                            name="slug"
                            defaultValue={slug ?? ''}
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Name (optional)</span>
                        <input
                            type="text"
                            name="name"
                            defaultValue={name ?? ''}
                            className="mt-1 w-full rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Environment prefix</span>
                        <input
                            type="text"
                            name="prefix"
                            defaultValue={prefix ?? ''}
                            placeholder="copy-"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                </div>
                <label className="block text-sm">
                    <span className="block text-neutral-500">Manifest JSON</span>
                    <textarea
                        name="manifest"
                        required
                        rows={12}
                        defaultValue={manifest}
                        className="mt-1 w-full rounded border px-3 py-2 font-mono text-xs"
                    />
                </label>
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Preview import
                </button>
            </form>

            {plan ? (
                <section className="mt-10">
                    <h2 className="text-xl font-semibold">Preview</h2>
                    <p className={`mt-1 text-sm ${plan.creatable ? 'text-green-700' : 'text-red-700'}`}>
                        {plan.creatable
                            ? `Creatable: ${plan.application.slug} · ${plan.environments.length} environment(s) · ${plan.reverbs?.length ?? 0} reverb(s)`
                            : `Conflicts: ${plan.conflicts.join('; ')}`}
                    </p>

                    {plan.skipped_previews && plan.skipped_previews.length > 0 ? (
                        <p className="mt-1 text-sm text-neutral-500">
                            Skipping ephemeral preview environments: {plan.skipped_previews.join(', ')}
                        </p>
                    ) : null}

                    {plan.environments.length > 0 ? (
                        <table className="mt-4 w-full text-left text-sm">
                            <thead className="text-neutral-500">
                                <tr>
                                    <th className="border-b py-2">Environment</th>
                                    <th className="border-b py-2">Host</th>
                                    <th className="border-b py-2">Exists</th>
                                </tr>
                            </thead>
                            <tbody>
                                {plan.environments.map((environment) => (
                                    <tr key={environment.slug}>
                                        <td className="border-b py-2 font-mono text-xs">{environment.slug}</td>
                                        <td className="border-b py-2 font-mono text-xs">{environment.host}</td>
                                        <td className="border-b py-2">{environment.exists ? 'yes' : 'no'}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    ) : null}

                    {plan.reverbs && plan.reverbs.length > 0 ? (
                        <table className="mt-6 w-full text-left text-sm">
                            <thead className="text-neutral-500">
                                <tr>
                                    <th className="border-b py-2">Reverb</th>
                                    <th className="border-b py-2">Host</th>
                                    <th className="border-b py-2">Replicas</th>
                                    <th className="border-b py-2">Exists</th>
                                </tr>
                            </thead>
                            <tbody>
                                {plan.reverbs.map((reverb) => (
                                    <tr key={reverb.name}>
                                        <td className="border-b py-2 font-mono text-xs">{reverb.name}</td>
                                        <td className="border-b py-2 font-mono text-xs">
                                            {reverb.host ?? 'auto'}
                                            {reverb.host_conflict ? (
                                                <span className="ml-2 text-amber-700">host in use → fallback</span>
                                            ) : null}
                                        </td>
                                        <td className="border-b py-2">{reverb.replicas}</td>
                                        <td className="border-b py-2">{reverb.exists ? 'yes' : 'no'}</td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    ) : null}

                    <div className="mt-6 flex flex-wrap gap-3">
                    <form method="post" action="/applications/import/preview/download">
                        <input type="hidden" name="_token" value={csrf_token} />
                        <input type="hidden" name="manifest" value={manifest} />
                        <input type="hidden" name="organization_id" value={organization_id} />
                        <input type="hidden" name="slug" value={slug ?? ''} />
                        <input type="hidden" name="name" value={name ?? ''} />
                        <input type="hidden" name="prefix" value={prefix ?? ''} />
                        <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                            Download plan (JSON)
                        </button>
                    </form>
                    <form method="post" action="/applications/import/execute">
                        <input type="hidden" name="_token" value={csrf_token} />
                        <input type="hidden" name="manifest" value={manifest} />
                        <input type="hidden" name="organization_id" value={organization_id} />
                        <input type="hidden" name="slug" value={slug ?? ''} />
                        <input type="hidden" name="name" value={name ?? ''} />
                        <input type="hidden" name="prefix" value={prefix ?? ''} />
                        <input type="hidden" name="confirm" value="true" />
                        <button
                            type="submit"
                            disabled={!plan.creatable}
                            className="rounded-lg border px-3 py-2 text-sm font-medium disabled:text-neutral-400"
                        >
                            Confirm import
                        </button>
                    </form>
                    </div>
                </section>
            ) : null}
        </main>
    );
}
