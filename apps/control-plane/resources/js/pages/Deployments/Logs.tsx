type Deployment = {
    id: number;
    commit_sha: string;
    status: string;
    logs?: string | null;
};

type LogLine = { line: number; text: string; matched: boolean };
type LogGroup = { start_line: number; end_line: number; lines: LogLine[] };

type LogSearch = {
    query: string;
    total_lines: number;
    match_count: number;
    truncated: boolean;
    matches: { line: number; text: string }[];
    groups?: LogGroup[];
};

export default function DeploymentLogs({
    deployment,
    logs,
    query,
    context,
    search,
}: {
    deployment: Deployment;
    logs: string | null;
    query?: string | null;
    context?: number;
    search?: LogSearch | null;
}) {
    return (
        <main className="mx-auto max-w-4xl p-8">
            <a className="text-sm underline" href={`/deployments/${deployment.id}`}>
                Deployment #{deployment.id}
            </a>

            <h1 className="mt-4 text-2xl font-semibold">Build logs</h1>
            {logs ? (
                <a
                    className="mt-1 inline-block text-sm underline"
                    href={`/deployments/${deployment.id}/logs/download`}
                >
                    Download .log
                </a>
            ) : null}
            <p className="mt-1 text-sm text-neutral-500">
                {deployment.commit_sha} · {deployment.status}
            </p>

            {logs ? (
                <form method="get" action={`/deployments/${deployment.id}/logs`} className="mt-4 flex items-end gap-3">
                    <label className="text-sm">
                        <span className="block text-neutral-500">Search logs</span>
                        <input
                            type="text"
                            name="q"
                            defaultValue={query ?? ''}
                            placeholder="error, package name, …"
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Context lines</span>
                        <input
                            type="number"
                            name="context"
                            min={0}
                            max={10}
                            defaultValue={context ?? 0}
                            className="mt-1 w-24 rounded border px-3 py-2"
                        />
                    </label>
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        Search
                    </button>
                    {query ? (
                        <a className="text-sm underline" href={`/deployments/${deployment.id}/logs`}>
                            Clear
                        </a>
                    ) : null}
                </form>
            ) : null}

            {search ? (
                <>
                    <p className="mt-4 text-sm text-neutral-500">
                        {search.match_count} match{search.match_count === 1 ? '' : 'es'} for “{search.query}” in{' '}
                        {search.total_lines} lines{search.truncated ? ' (showing the first 500)' : ''}
                    </p>
                    {search.matches.length === 0 ? (
                        <p className="mt-3 rounded-lg border border-dashed p-6 text-neutral-500">
                            No matching lines.
                        </p>
                    ) : (
                        <pre className="mt-3 overflow-x-auto rounded-lg bg-neutral-950 p-4 text-xs leading-5 text-neutral-100">
                            {(search.groups && search.groups.length > 0
                                ? search.groups
                                      .map((group) =>
                                          group.lines
                                              .map(
                                                  (line) =>
                                                      `${String(line.line).padStart(5, ' ')}  ${line.text}`,
                                              )
                                              .join('\n'),
                                      )
                                      .join('\n  --\n')
                                : search.matches
                                      .map((match) => `${String(match.line).padStart(5, ' ')}  ${match.text}`)
                                      .join('\n')
                            ).toString()}
                        </pre>
                    )}
                </>
            ) : logs ? (
                <pre className="mt-6 overflow-x-auto rounded-lg bg-neutral-950 p-4 text-xs leading-5 text-neutral-100">
                    {logs}
                </pre>
            ) : (
                <p className="mt-6 rounded-lg border border-dashed p-6 text-neutral-500">
                    No logs were recorded for this deployment.
                </p>
            )}
        </main>
    );
}
