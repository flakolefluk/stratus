type Preview = {
    id: number;
    pull_request: number;
    branch: string;
    host: string;
    status: string;
};

type Database = {
    name: string;
    branched: boolean;
};

export default function PreviewShow({
    preview,
    database,
    csrf_token,
}: {
    preview: Preview;
    database: Database | null;
    csrf_token: string;
}) {
    return (
        <main className="mx-auto max-w-3xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>

            <h1 className="mt-4 text-3xl font-semibold">PR #{preview.pull_request}</h1>
            <p className="mt-1 text-sm text-neutral-500">
                {preview.branch} · {preview.status}
            </p>

            <dl className="mt-8 grid grid-cols-2 gap-4 text-sm">
                <dt className="text-neutral-500">Host</dt>
                <dd className="font-mono text-xs">{preview.host}</dd>
                <dt className="text-neutral-500">URL</dt>
                <dd>
                    <a className="underline" href={`http://${preview.host}:18084/`}>
                        Open preview
                    </a>
                </dd>
                <dt className="text-neutral-500">Database</dt>
                <dd className="font-mono text-xs">
                    {database
                        ? `${database.name} (${database.branched ? 'branched' : 'shared'})`
                        : '—'}
                </dd>
            </dl>

            <div className="mt-8 flex items-center gap-6">
                {database?.branched && (
                    <form method="post" action={`/previews/${preview.id}/database/refresh`}>
                        <input type="hidden" name="_token" value={csrf_token} />
                        <button type="submit" className="text-sm underline">
                            Refresh database branch
                        </button>
                    </form>
                )}

                <form
                    method="post"
                    action={`/previews/${preview.id}/delete`}
                    onSubmit={(event) => {
                        if (!window.confirm(`Delete the preview for PR #${preview.pull_request}?`)) {
                            event.preventDefault();
                        }
                    }}
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <button type="submit" className="text-sm underline text-red-700">
                        Delete preview
                    </button>
                </form>
            </div>
        </main>
    );
}
