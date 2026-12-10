import { useRef, useState } from 'react';

type Environment = {
    name: string;
    slug: string;
};

type Archive = {
    id: number;
    source: string;
    container: string;
    captured_at: string;
    bytes: number;
};

type ArchiveHit = Archive & {
    matches: number;
    snippet: string;
};

export default function EnvironmentLogs({
    environment,
    logs,
    container,
    tail,
    grep,
    since_seconds,
    archives,
    retention_days,
    archive_q,
    archive_hits,
    csrf_token,
}: {
    environment: Environment;
    logs: string;
    container: string;
    tail: number;
    grep: string | null;
    since_seconds: number | null;
    archives: Archive[];
    retention_days: number;
    archive_q: string | null;
    archive_hits: ArchiveHit[];
    csrf_token: string;
}) {
    const [text, setText] = useState(logs);
    const [live, setLive] = useState(false);
    const controller = useRef<AbortController | null>(null);

    async function toggleStream() {
        if (controller.current) {
            controller.current.abort();
            controller.current = null;
            setLive(false);
            return;
        }

        const abort = new AbortController();
        controller.current = abort;
        setLive(true);

        try {
            const response = await fetch(
                `/environments/${environment.slug}/logs/stream?container=${encodeURIComponent(container)}&tail=200`,
                { signal: abort.signal },
            );
            if (!response.ok || !response.body) {
                throw new Error(await response.text());
            }

            const reader = response.body.getReader();
            const decoder = new TextDecoder();
            while (true) {
                const { value, done } = await reader.read();
                if (done) break;
                setText((previous) =>
                    (previous + decoder.decode(value, { stream: true })).slice(-200_000),
                );
            }
        } catch (error) {
            if (!abort.signal.aborted) {
                setText((previous) => `${previous}\n[stream error: ${String(error)}]`);
            }
        } finally {
            if (controller.current === abort) {
                controller.current = null;
                setLive(false);
            }
        }
    }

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
                <button
                    type="button"
                    onClick={toggleStream}
                    className="rounded-lg border px-3 py-2 text-sm font-medium"
                >
                    {live ? 'Stop live' : 'Stream live'}
                </button>
            </form>

            <pre className="mt-6 max-h-[70vh] overflow-auto rounded-lg bg-neutral-950 p-4 text-xs text-neutral-100">
                {text || 'No matching log lines.'}
            </pre>

            <section className="mt-8">
                <div className="flex flex-wrap items-baseline gap-3">
                    <h2 className="text-xl font-semibold">Retained archive</h2>
                    <a
                        className="text-sm underline"
                        href={`/environments/${environment.slug}/logs/archive/export`}
                    >
                        download NDJSON
                    </a>
                </div>
                <p className="mt-1 text-sm text-neutral-500">
                    {retention_days === 0
                        ? 'Archiving is disabled (retention 0).'
                        : `Captured hourly and kept for ${retention_days} days.`}
                </p>

                <form
                    method="get"
                    action={`/environments/${environment.slug}/logs`}
                    className="mt-4 flex flex-wrap items-end gap-3"
                >
                    <input type="hidden" name="container" value={container} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Search the archive</span>
                        <input
                            name="archive_q"
                            defaultValue={archive_q ?? ''}
                            placeholder="case-insensitive"
                            className="mt-1 w-64 rounded border px-3 py-2"
                        />
                    </label>
                    <button
                        type="submit"
                        className="rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Search
                    </button>
                </form>

                {archive_q ? (
                    archive_hits.length === 0 ? (
                        <p className="mt-3 text-sm text-neutral-500">
                            No archived lines match “{archive_q}”.
                        </p>
                    ) : (
                        <div className="mt-3 space-y-2">
                            {archive_hits.map((hit) => (
                                <div key={hit.id} className="rounded border p-3 text-sm">
                                    <div className="flex flex-wrap gap-3 text-xs text-neutral-500">
                                        <span>{hit.captured_at}</span>
                                        <span>{hit.container}</span>
                                        <span className="font-mono">{hit.source}</span>
                                        <span>{hit.matches} matching lines</span>
                                        <a
                                            className="underline"
                                            href={`/environments/${environment.slug}/logs/archive/${hit.id}`}
                                        >
                                            open chunk
                                        </a>
                                    </div>
                                    <pre className="mt-2 overflow-x-auto text-xs">{hit.snippet}</pre>
                                </div>
                            ))}
                        </div>
                    )
                ) : null}

                <form
                    method="post"
                    action={`/environments/${environment.slug}/logs/archive`}
                    className="mt-4"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <button
                        type="submit"
                        className="rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Capture now
                    </button>
                </form>

                {archives.length === 0 ? (
                    <p className="mt-3 text-sm text-neutral-500">No archived chunks yet.</p>
                ) : (
                    <div className="mt-3 overflow-x-auto">
                        <table className="w-full text-sm">
                            <thead>
                                <tr className="text-left text-neutral-500">
                                    <th className="py-1">Captured</th>
                                    <th>Container</th>
                                    <th>Source</th>
                                    <th>Bytes</th>
                                    <th />
                                </tr>
                            </thead>
                            <tbody>
                                {archives.map((archive) => (
                                    <tr key={archive.id} className="border-t">
                                        <td className="py-1">{archive.captured_at}</td>
                                        <td>{archive.container}</td>
                                        <td className="font-mono text-xs">{archive.source}</td>
                                        <td>{archive.bytes}</td>
                                        <td>
                                            <a
                                                className="underline"
                                                href={`/environments/${environment.slug}/logs/archive/${archive.id}`}
                                            >
                                                view
                                            </a>
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
            </section>
        </main>
    );
}
