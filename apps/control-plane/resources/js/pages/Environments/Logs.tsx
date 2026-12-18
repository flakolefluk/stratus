import { Link } from '@inertiajs/react';
import { useRef, useState } from 'react';

import { Icon } from '../../components/icons';
import {
    EmptyState,
    Field,
    Input,
    Page,
    PageHeader,
    Panel,
    PanelHeader,
} from '../../components/ui';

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
        <Page>
            <div className="ui-crumbs">
                <Link className="ui-link" href={`/environments/${environment.slug}`}>
                    {environment.name}
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Logs</span>
            </div>

            <PageHeader
                eyebrow="Environment"
                title={`${environment.name} logs`}
                subtitle="Inspect container output, stream live lines, or search retained archive chunks."
            />

            <Panel>
                <PanelHeader
                    title="Log output"
                    description={`Showing lines from ${container}.`}
                />
                <div className="ui-panel-body flex flex-col gap-4">
                    <form method="get" className="flex flex-wrap items-end gap-3">
                        <Field label="Container" className="w-32">
                            <Input name="container" defaultValue={container} />
                        </Field>
                        <Field label="Lines" className="w-24">
                            <Input
                                type="number"
                                name="tail"
                                min={1}
                                max={5000}
                                defaultValue={tail}
                            />
                        </Field>
                        <Field label="Since (seconds)" className="w-32">
                            <Input
                                type="number"
                                name="since_seconds"
                                min={1}
                                defaultValue={since_seconds ?? ''}
                            />
                        </Field>
                        <Field label="Grep" className="w-48">
                            <Input
                                name="grep"
                                defaultValue={grep ?? ''}
                                placeholder="case-insensitive"
                            />
                        </Field>
                        <button type="submit" className="ui-btn ui-btn-primary">
                            Load
                        </button>
                        <button
                            type="button"
                            onClick={toggleStream}
                            className="ui-btn ui-btn-secondary"
                        >
                            {live ? 'Stop live' : 'Stream live'}
                        </button>
                    </form>

                    <pre className="max-h-[70vh]">
                        {text || 'No matching log lines.'}
                    </pre>
                </div>
            </Panel>

            <section className="mt-8">
                <Panel>
                    <PanelHeader
                        title="Retained archive"
                        description={
                            retention_days === 0
                                ? 'Archiving is disabled (retention 0).'
                                : `Captured hourly and kept for ${retention_days} days.`
                        }
                        actions={
                            <a
                                className="ui-btn ui-btn-secondary ui-btn-sm"
                                href={`/environments/${environment.slug}/logs/archive/export`}
                            >
                                <Icon name="download" />
                                Download NDJSON
                            </a>
                        }
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        <form
                            method="get"
                            action={`/environments/${environment.slug}/logs`}
                            className="flex flex-wrap items-end gap-3"
                        >
                            <input type="hidden" name="container" value={container} />
                            <Field label="Search the archive" className="min-w-[260px] flex-1">
                                <Input
                                    name="archive_q"
                                    defaultValue={archive_q ?? ''}
                                    placeholder="case-insensitive"
                                />
                            </Field>
                            <button type="submit" className="ui-btn ui-btn-secondary">
                                Search
                            </button>
                        </form>

                        {archive_q ? (
                            archive_hits.length === 0 ? (
                                <p className="ui-help">
                                    No archived lines match “{archive_q}”.
                                </p>
                            ) : (
                                <div className="ui-list">
                                    {archive_hits.map((hit) => (
                                        <div
                                            key={hit.id}
                                            className="ui-list-row ui-list-row-start"
                                        >
                                            <div className="min-w-0 flex-1">
                                                <div className="flex flex-wrap items-center gap-3 text-[11.5px] text-[var(--ink-muted)]">
                                                    <span>{hit.captured_at}</span>
                                                    <span>{hit.container}</span>
                                                    <span className="ui-mono">{hit.source}</span>
                                                    <span>{hit.matches} matching lines</span>
                                                </div>
                                                <pre className="mt-2">{hit.snippet}</pre>
                                            </div>
                                            <a
                                                className="ui-btn ui-btn-secondary ui-btn-sm"
                                                href={`/environments/${environment.slug}/logs/archive/${hit.id}`}
                                            >
                                                open chunk
                                            </a>
                                        </div>
                                    ))}
                                </div>
                            )
                        ) : null}

                        <form
                            method="post"
                            action={`/environments/${environment.slug}/logs/archive`}
                            className="border-t border-white/8 pt-4"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <button type="submit" className="ui-btn ui-btn-secondary">
                                Capture now
                            </button>
                        </form>

                        {archives.length === 0 ? (
                            <EmptyState title="No archived chunks yet." />
                        ) : (
                            <div className="ui-table-wrap">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>Captured</th>
                                            <th>Container</th>
                                            <th>Source</th>
                                            <th>Bytes</th>
                                            <th className="text-right">Open</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {archives.map((archive) => (
                                            <tr key={archive.id}>
                                                <td>{archive.captured_at}</td>
                                                <td>{archive.container}</td>
                                                <td className="ui-mono">{archive.source}</td>
                                                <td>{archive.bytes}</td>
                                                <td className="text-right">
                                                    <a
                                                        className="ui-btn ui-btn-secondary ui-btn-sm"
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
                    </div>
                </Panel>
            </section>
        </Page>
    );
}
