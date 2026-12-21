import { Link } from '@inertiajs/react';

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
        <Page>
            <div className="ui-crumbs">
                <Link className="ui-link" href={`/deployments/${deployment.id}`}>
                    Deployment #{deployment.id}
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Build logs</span>
            </div>

            <PageHeader
                eyebrow={`Deployment #${deployment.id}`}
                title="Build logs"
                subtitle={
                    <span className="flex flex-wrap items-center gap-2">
                        <span className="ui-mono">{deployment.commit_sha}</span>
                        <span>·</span>
                        <span>{deployment.status}</span>
                    </span>
                }
                actions={
                    logs ? (
                        <a
                            className="ui-btn ui-btn-secondary"
                            href={`/deployments/${deployment.id}/logs/download`}
                        >
                            <Icon name="download" />
                            Download .log
                        </a>
                    ) : undefined
                }
            />

            {logs ? (
                <Panel className="mb-5">
                    <div className="ui-panel-body">
                        <form
                            method="get"
                            action={`/deployments/${deployment.id}/logs`}
                            className="flex flex-wrap items-end gap-3"
                        >
                            <Field label="Search logs" className="min-w-[220px] flex-1">
                                <Input
                                    type="text"
                                    name="q"
                                    defaultValue={query ?? ''}
                                    placeholder="error, package name, …"
                                />
                            </Field>
                            <Field label="Context lines">
                                <Input
                                    type="number"
                                    name="context"
                                    min={0}
                                    max={10}
                                    defaultValue={context ?? 0}
                                    className="w-24"
                                />
                            </Field>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                <Icon name="search" />
                                Search
                            </button>
                            {query ? (
                                <Link
                                    className="ui-btn ui-btn-ghost"
                                    href={`/deployments/${deployment.id}/logs`}
                                >
                                    Clear
                                </Link>
                            ) : null}
                        </form>
                    </div>
                </Panel>
            ) : null}

            {search ? (
                <Panel>
                    <PanelHeader
                        title="Search results"
                        description={
                            <>
                                {search.match_count} match{search.match_count === 1 ? '' : 'es'} for “
                                {search.query}” in {search.total_lines} lines
                                {search.truncated ? ' (showing the first 500)' : ''}
                            </>
                        }
                    />
                    <div className="ui-panel-body">
                        {search.matches.length === 0 ? (
                            <EmptyState title="No matching lines." />
                        ) : (
                            <pre className="overflow-x-auto">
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
                    </div>
                </Panel>
            ) : logs ? (
                <Panel>
                    <PanelHeader title="Log output" />
                    <div className="ui-panel-body">
                        <pre className="overflow-x-auto">{logs}</pre>
                    </div>
                </Panel>
            ) : (
                <EmptyState
                    title={
                        deployment.status === 'building' || deployment.status === 'queued'
                            ? 'Build in progress.'
                            : 'No logs were recorded for this deployment.'
                    }
                    description={
                        deployment.status === 'building' || deployment.status === 'queued'
                            ? 'Build output will appear here as it is produced.'
                            : undefined
                    }
                />
            )}
        </Page>
    );
}
