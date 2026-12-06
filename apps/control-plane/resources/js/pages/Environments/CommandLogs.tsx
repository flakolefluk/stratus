export default function CommandLogs({
    environment,
    name,
    logs,
}: {
    environment: { slug: string; name: string };
    name: string;
    logs: string;
}) {
    return (
        <main className="mx-auto max-w-4xl p-8">
            <a className="text-sm underline" href={`/environments/${environment.slug}`}>
                {environment.name}
            </a>
            <h1 className="mt-4 text-2xl font-semibold">Command logs</h1>
            <p className="mt-1 font-mono text-xs text-neutral-500">{name}</p>
            <pre className="mt-6 overflow-x-auto rounded-lg border bg-neutral-950 p-4 text-xs text-neutral-100">
                {logs || 'No output yet.'}
            </pre>
        </main>
    );
}
