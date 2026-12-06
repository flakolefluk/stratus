type Application = {
    id: number;
    name: string;
    slug: string;
    region: string;
    runtime: string;
    branch: string;
    repository?: string | null;
};

type Environment = {
    id: number;
    name: string;
    slug: string;
    branch: string;
    status: string;
};

type Preview = {
    id: number;
    pull_request: number;
    branch: string;
    host: string;
    status: string;
};

export default function ApplicationShow({
    application,
    environments,
    previews,
    organizations,
    csrf_token,
}: {
    application: Application;
    environments: Environment[];
    previews: Preview[];
    organizations: { id: number; name: string; slug: string }[];
    csrf_token: string;
}) {
    return (
        <main className="mx-auto max-w-3xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>
            <h1 className="mt-4 text-3xl font-semibold">{application.name}</h1>
            <a
                className="mt-2 inline-block text-sm underline"
                href={`/applications/${application.slug}/resources`}
            >
                Managed resources
            </a>

            <dl className="mt-8 grid grid-cols-2 gap-4 text-sm">
                <dt className="text-neutral-500">Slug</dt>
                <dd>{application.slug}</dd>
                <dt className="text-neutral-500">Region</dt>
                <dd>{application.region}</dd>
                <dt className="text-neutral-500">Runtime</dt>
                <dd>{application.runtime}</dd>
                <dt className="text-neutral-500">Branch</dt>
                <dd>{application.branch}</dd>
                <dt className="text-neutral-500">Repository</dt>
                <dd>{application.repository ?? 'Not connected'}</dd>
            </dl>

            <form
                method="post"
                action={`/applications/${application.slug}/move`}
                className="mt-6 flex items-end gap-3"
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <label className="text-sm">
                    <span className="block text-neutral-500">Move to organization</span>
                    <select name="organization" className="mt-1 rounded border px-3 py-2">
                        {organizations.map((organization) => (
                            <option key={organization.id} value={organization.slug}>
                                {organization.name}
                            </option>
                        ))}
                    </select>
                </label>
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Move
                </button>
            </form>

            <form
                method="post"
                action={`/applications/${application.slug}/delete`}
                className="mt-6"
                onSubmit={(event) => {
                    if (
                        !window.confirm(
                            `Delete ${application.name} with its environments, resources, and previews?`,
                        )
                    ) {
                        event.preventDefault();
                    }
                }}
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <button type="submit" className="text-xs underline text-red-700">
                    Delete application
                </button>
            </form>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Environments</h2>
                <form
                    method="post"
                    action={`/applications/${application.slug}/environments`}
                    className="mt-3 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Name</span>
                        <input
                            type="text"
                            name="name"
                            placeholder="Staging"
                            required
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Slug</span>
                        <input
                            type="text"
                            name="slug"
                            placeholder="staging"
                            required
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Branch</span>
                        <input
                            type="text"
                            name="branch"
                            defaultValue={application.branch}
                            required
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <button
                        type="submit"
                        className="rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Create environment
                    </button>
                </form>
                {environments.length === 0 ? (
                    <p className="mt-2 text-sm text-neutral-500">None yet.</p>
                ) : (
                    <ul className="mt-2 divide-y rounded-lg border">
                        {environments.map((environment) => (
                            <li
                                key={environment.id}
                                className="flex items-center justify-between p-3 text-sm"
                            >
                                <div>
                                    <p className="font-medium">{environment.name}</p>
                                    <p className="text-neutral-500">
                                        {environment.slug} · {environment.branch} ·{' '}
                                        {environment.status}
                                    </p>
                                </div>
                                <a
                                    className="underline"
                                    href={`/environments/${environment.slug}`}
                                >
                                    Open
                                </a>
                            </li>
                        ))}
                    </ul>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Previews</h2>
                <form
                    method="post"
                    action={`/applications/${application.slug}/previews`}
                    className="mt-3 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Pull request</span>
                        <input
                            type="number"
                            name="pull_request"
                            min="1"
                            required
                            className="mt-1 w-28 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Branch</span>
                        <input
                            type="text"
                            name="branch"
                            required
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="flex items-center gap-2 text-sm">
                        <input type="checkbox" name="database_branch" value="true" />
                        Database branch
                    </label>
                    <button
                        type="submit"
                        className="rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Create preview
                    </button>
                </form>
                {previews.length === 0 ? (
                    <p className="mt-2 text-sm text-neutral-500">None yet.</p>
                ) : (
                    <ul className="mt-2 divide-y rounded-lg border">
                        {previews.map((preview) => (
                            <li
                                key={preview.id}
                                className="flex items-center justify-between p-3 text-sm"
                            >
                                <div>
                                    <p className="font-medium">
                                        <a className="underline" href={`/previews/${preview.id}`}>
                                            PR #{preview.pull_request}
                                        </a>
                                    </p>
                                    <p className="text-neutral-500">
                                        {preview.branch} · {preview.host} · {preview.status}
                                    </p>
                                </div>
                                <form
                                    method="post"
                                    action={`/previews/${preview.id}/delete`}
                                    onSubmit={(event) => {
                                        if (
                                            !window.confirm(
                                                `Delete preview for PR #${preview.pull_request}?`,
                                            )
                                        ) {
                                            event.preventDefault();
                                        }
                                    }}
                                >
                                    <input type="hidden" name="_token" value={csrf_token} />
                                    <button
                                        type="submit"
                                        className="text-xs underline"
                                    >
                                        Delete
                                    </button>
                                </form>
                            </li>
                        ))}
                    </ul>
                )}
            </section>
        </main>
    );
}
