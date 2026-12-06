type Environment = {
    name: string;
    slug: string;
};

export default function EnvironmentLogs({
    environment,
    logs,
    container,
    tail,
    grep,
    since_seconds,
}: {
    environment: Environment;
    logs: string;
    container: string;
    tail: number;
    grep: string | null;
    since_seconds: number | null;
}) {
    return (
        <main className="mx-auto max-w-5xl p-8">
            <a className="text-sm underline" href={`/environments/${environment.slug}`}>
                {environment.name}
            </a>
            <h1 className="mt-4 text-3xl font-semibold">{environment.name} logs</h1>

            <form method="get" className="mt-4 flex flex-wrap items-end gap-3">
                <label className="text-sm">
                    <span className="block text-neutral-500">Container</span>
                    <input
                        name="container"
                        defaultValue={container}
                        className="mt-1 w-32 rounded border px-3 py-2"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Lines</span>
                    <input
                        type="number"
                        name="tail"
                        min={1}
                        max={5000}
                        defaultValue={tail}
                        className="mt-1 w-24 rounded border px-3 py-2"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Since (seconds)</span>
                    <input
                        type="number"
                        name="since_seconds"
                        min={1}
                        defaultValue={since_seconds ?? ''}
                        className="mt-1 w-32 rounded border px-3 py-2"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Grep</span>
                    <input
                        name="grep"
                        defaultValue={grep ?? ''}
                        placeholder="case-insensitive"
                        className="mt-1 w-48 rounded border px-3 py-2"
                    />
                </label>
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Load
                </button>
            </form>

            <pre className="mt-6 max-h-[70vh] overflow-auto rounded-lg bg-neutral-950 p-4 text-xs text-neutral-100">
                {logs || 'No matching log lines.'}
            </pre>
        </main>
    );
}
