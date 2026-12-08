type Backup = {
    name: string;
    status: 'succeeded' | 'failed' | 'running';
    started_at: string | null;
};

export default function DatabaseBackups({
    database,
    backups,
    schedule,
    csrf_token,
}: {
    database: string;
    backups: Backup[];
    schedule: string | null;
    csrf_token: string;
}) {
    return (
        <main className="mx-auto max-w-3xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>

            <h1 className="mt-4 text-3xl font-semibold">{database} backups</h1>
            <a
                className="mt-1 inline-block text-sm underline"
                href={`/databases/${database}/backups/export`}
            >
                Download backups CSV
            </a>
            <p className="mt-1 text-sm text-neutral-500">
                On-demand and scheduled dumps stored on the backups volume.
            </p>
            <p className="mt-1 text-sm">
                Schedule:{' '}
                <span className="font-mono text-xs">{schedule ?? 'not scheduled'}</span>
            </p>

            {backups.length === 0 ? (
                <p className="mt-6 rounded-lg border border-dashed p-8 text-neutral-500">
                    No backups yet. Run one through the API or the CLI.
                </p>
            ) : (
                <table className="mt-6 w-full text-left text-sm">
                    <thead>
                        <tr>
                            <th className="border-b py-2">Backup</th>
                            <th className="border-b py-2">Status</th>
                            <th className="border-b py-2">Started</th>
                            <th className="border-b py-2"></th>
                        </tr>
                    </thead>
                    <tbody>
                        {backups.map((backup) => (
                            <tr key={backup.name}>
                                <td className="border-b py-2 font-mono text-xs">{backup.name}</td>
                                <td className="border-b py-2">{backup.status}</td>
                                <td className="border-b py-2">{backup.started_at ?? '—'}</td>
                                <td className="border-b py-2 text-right">
                                    {backup.status === 'succeeded' ? (
                                        <div className="flex items-center justify-end gap-3">
                                            <form
                                                method="post"
                                                action={`/databases/${database}/backups/${backup.name}/upload`}
                                                className="flex items-center gap-1"
                                            >
                                                <input type="hidden" name="_token" value={csrf_token} />
                                                <input
                                                    type="text"
                                                    name="bucket"
                                                    required
                                                    placeholder="bucket"
                                                    className="w-20 rounded border px-1 py-0.5 text-xs"
                                                />
                                                <button type="submit" className="text-xs underline">
                                                    Upload
                                                </button>
                                            </form>
                                            <a
                                                className="text-xs underline"
                                                href={`/databases/${database}/backups/${backup.name}/download`}
                                            >
                                                Download
                                            </a>
                                            <form
                                                method="post"
                                                action={`/databases/${database}/backups/${backup.name}/verify`}
                                            >
                                                <input type="hidden" name="_token" value={csrf_token} />
                                                <button
                                                    type="submit"
                                                    className="text-xs underline"
                                                >
                                                    Verify
                                                </button>
                                            </form>
                                            <form
                                                method="post"
                                                action={`/databases/${database}/backups/${backup.name}/restore`}
                                                onSubmit={(event) => {
                                                    if (
                                                        !window.confirm(
                                                            `Restore ${backup.name} over ${database}?`,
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
                                                    Restore
                                                </button>
                                                </form>
                                                <form
                                                    method="post"
                                                    action={`/databases/${database}/backups/${backup.name}/clone`}
                                                    className="flex items-center gap-1"
                                                    onSubmit={(event) => {
                                                        if (
                                                            !window.confirm(
                                                                `Clone ${backup.name} into a new database?`,
                                                            )
                                                        ) {
                                                            event.preventDefault();
                                                        }
                                                    }}
                                                >
                                                    <input type="hidden" name="_token" value={csrf_token} />
                                                    <input
                                                        type="text"
                                                        name="name"
                                                        required
                                                        placeholder="new-db"
                                                        className="w-24 rounded border px-2 py-1 text-xs"
                                                    />
                                                    <input type="hidden" name="confirm" value="true" />
                                                    <button type="submit" className="text-xs underline">
                                                        Clone
                                                    </button>
                                                </form>
                                                <form
                                                    method="post"
                                                    action={`/databases/${database}/backups/${backup.name}/delete`}
                                                    onSubmit={(event) => {
                                                        if (
                                                            !window.confirm(
                                                                `Delete ${backup.name}?`,
                                                            )
                                                        ) {
                                                            event.preventDefault();
                                                        }
                                                    }}
                                                >
                                                    <input type="hidden" name="_token" value={csrf_token} />
                                                    <button
                                                        type="submit"
                                                        className="text-xs underline text-red-700"
                                                    >
                                                        Delete
                                                    </button>
                                                </form>
                                        </div>
                                    ) : null}
                                </td>
                            </tr>
                        ))}
                    </tbody>
                </table>
            )}
        </main>
    );
}
