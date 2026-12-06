type Environment = {
    id: number;
    name: string;
    slug: string;
    branch: string;
    status: string;
};

type Release = {
    id: number;
    image?: string | null;
    status: string;
    created_at: string;
};

export default function EnvironmentShow({
    environment,
    releases,
    variables,
    csrf_token,
}: {
    environment: Environment;
    releases: Release[];
    variables: Record<string, string>;
    csrf_token: string;
}) {
    return (
        <main className="mx-auto max-w-3xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>
            <h1 className="mt-4 text-3xl font-semibold">{environment.name}</h1>
            <p className="mt-1 text-neutral-500">
                {environment.slug} · {environment.branch} · {environment.status}
            </p>
            <a
                className="mt-2 inline-block text-sm underline"
                href={`/environments/${environment.slug}/metrics`}
            >
                Metrics and pods
            </a>
            <a
                className="mt-2 ml-4 inline-block text-sm underline"
                href={`/environments/${environment.slug}/deployments`}
            >
                Deployments
            </a>

            <form
                method="post"
                action={`/environments/${environment.slug}/deploy`}
                className="mt-6 flex items-end gap-3"
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <label className="text-sm">
                    <span className="block text-neutral-500">Prebuilt image</span>
                    <input
                        type="text"
                        name="image"
                        placeholder="registry/app:tag"
                        className="mt-1 rounded border px-3 py-2"
                    />
                </label>
                <button
                    type="submit"
                    className="rounded-lg border px-3 py-2 text-sm font-medium"
                >
                    Deploy
                </button>
            </form>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Releases</h2>
                {releases.length === 0 ? (
                    <p className="mt-2 text-sm text-neutral-500">No releases yet.</p>
                ) : (
                    <ul className="mt-2 divide-y rounded-lg border">
                        {releases.map((release) => (
                            <li
                                key={release.id}
                                className="flex items-center justify-between p-3 text-sm"
                            >
                                <div>
                                    <p className="font-medium">#{release.id}</p>
                                    <p className="text-xs text-neutral-500">
                                        {release.image ?? '—'} · {release.created_at}
                                    </p>
                                </div>
                                <form
                                    method="post"
                                    action={`/environments/${environment.slug}/rollback`}
                                    onSubmit={(event) => {
                                        if (
                                            !window.confirm(
                                                `Roll ${environment.name} back to #${release.id}?`,
                                            )
                                        ) {
                                            event.preventDefault();
                                        }
                                    }}
                                >
                                    <input type="hidden" name="_token" value={csrf_token} />
                                    <input type="hidden" name="release" value={release.id} />
                                    <button type="submit" className="text-xs underline">
                                        Roll back
                                    </button>
                                </form>
                            </li>
                        ))}
                    </ul>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Environment variables</h2>
                {Object.keys(variables).length === 0 ? (
                    <p className="mt-2 text-sm text-neutral-500">No variables set.</p>
                ) : (
                    <table className="mt-2 w-full text-left text-sm">
                        <tbody>
                            {Object.entries(variables).map(([key, value]) => (
                                <tr key={key}>
                                    <td className="border-b py-2 font-mono text-xs">{key}</td>
                                    <td className="border-b py-2 font-mono text-xs text-neutral-500">
                                        {value}
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                )}
                <a
                    className="mt-2 inline-block text-sm underline"
                    href={`/environments/${environment.slug}/variables/export`}
                >
                    Download .env
                </a>
                <form
                    method="post"
                    action={`/environments/${environment.slug}/variables/import`}
                    className="mt-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <textarea
                        name="content"
                        rows={5}
                        placeholder={'KEY=value\n# comments are ignored'}
                        className="w-full rounded border px-3 py-2 font-mono text-xs"
                    />
                    <button
                        type="submit"
                        className="mt-2 rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Import .env
                    </button>
                </form>
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Clone</h2>
                <form
                    method="post"
                    action={`/environments/${environment.slug}/clone`}
                    className="mt-3 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Name</span>
                        <input
                            type="text"
                            name="name"
                            required
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Slug</span>
                        <input
                            type="text"
                            name="slug"
                            required
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <button
                        type="submit"
                        className="rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Clone
                    </button>
                </form>
            </section>

            <form
                method="post"
                action={`/environments/${environment.slug}/delete`}
                className="mt-8"
                onSubmit={(event) => {
                    if (!window.confirm(`Delete ${environment.name}?`)) {
                        event.preventDefault();
                    }
                }}
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <button type="submit" className="text-xs underline text-red-700">
                    Delete environment
                </button>
            </form>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Password protection</h2>
                <form
                    method="post"
                    action={`/environments/${environment.slug}/protect`}
                    className="mt-3 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Username</span>
                        <input
                            type="text"
                            name="username"
                            required
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Password</span>
                        <input
                            type="password"
                            name="password"
                            minLength={6}
                            required
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <button
                        type="submit"
                        className="rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Protect
                    </button>
                </form>

                <form
                    method="post"
                    action={`/environments/${environment.slug}/unprotect`}
                    className="mt-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <button type="submit" className="text-xs underline">
                        Remove protection
                    </button>
                </form>
            </section>

            <form
                method="post"
                action={`/environments/${environment.slug}/restart`}
                className="mt-6"
                onSubmit={(event) => {
                    if (!window.confirm(`Restart ${environment.name}?`)) {
                        event.preventDefault();
                    }
                }}
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <button
                    type="submit"
                    className="rounded-lg border px-3 py-2 text-sm font-medium"
                >
                    Restart
                </button>
            </form>
        </main>
    );
}
