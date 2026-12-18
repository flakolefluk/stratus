import { Link } from '@inertiajs/react';

import { Icon } from '../../components/icons';
import {
    EmptyState,
    Page,
    PageHeader,
    Panel,
    PanelHeader,
    StatusBadge,
} from '../../components/ui';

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
        <Page>
            <div className="ui-crumbs">
                <Link className="ui-link" href="/">
                    Applications
                </Link>
                <span>/</span>
                <Link className="ui-link" href={`/databases/${database}`}>
                    {database}
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Backups</span>
            </div>

            <PageHeader
                eyebrow="Database backups"
                title={`${database} backups`}
                subtitle="On-demand and scheduled dumps stored on the backups volume."
                actions={
                    <a
                        className="ui-btn ui-btn-secondary"
                        href={`/databases/${database}/backups/export`}
                    >
                        <Icon name="download" />
                        Download backups CSV
                    </a>
                }
            />

            <div className="flex flex-col gap-5">
                <Panel>
                    <PanelHeader title="Backup schedule" />
                    <div className="ui-panel-body">
                        <dl className="ui-kv">
                            <dt>Schedule</dt>
                            <dd className="ui-mono">{schedule ?? 'not scheduled'}</dd>
                        </dl>
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Backups"
                        description="Restore, verify, clone, archive to a bucket, or delete existing dumps."
                    />
                    <div className="ui-panel-body">
                        {backups.length === 0 ? (
                            <EmptyState
                                title="No backups yet"
                                description="Run one through the API or the CLI."
                            />
                        ) : (
                            <div className="ui-table-wrap">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>Backup</th>
                                            <th>Status</th>
                                            <th>Started</th>
                                            <th className="text-right">Actions</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {backups.map((backup) => (
                                            <tr key={backup.name}>
                                                <td className="ui-mono">{backup.name}</td>
                                                <td>
                                                    <StatusBadge status={backup.status} />
                                                </td>
                                                <td className="whitespace-nowrap">
                                                    {backup.started_at ?? '—'}
                                                </td>
                                                <td className="text-right">
                                                    {backup.status === 'succeeded' ? (
                                                        <div className="flex flex-wrap items-center justify-end gap-2 whitespace-nowrap">
                                                            <form
                                                                method="post"
                                                                action={`/databases/${database}/backups/${backup.name}/upload`}
                                                                className="flex items-center gap-2"
                                                            >
                                                                <input
                                                                    type="hidden"
                                                                    name="_token"
                                                                    value={csrf_token}
                                                                />
                                                                <input
                                                                    type="text"
                                                                    name="bucket"
                                                                    required
                                                                    placeholder="bucket"
                                                                    className="ui-input"
                                                                    style={{
                                                                        width: 96,
                                                                        height: 28,
                                                                        minHeight: 28,
                                                                        padding: '0 8px',
                                                                        fontSize: 11.5,
                                                                    }}
                                                                />
                                                                <button
                                                                    type="submit"
                                                                    className="ui-btn ui-btn-secondary ui-btn-sm"
                                                                >
                                                                    Upload
                                                                </button>
                                                            </form>
                                                            <a
                                                                className="ui-btn ui-btn-secondary ui-btn-sm"
                                                                href={`/databases/${database}/backups/${backup.name}/download`}
                                                            >
                                                                Download
                                                            </a>
                                                            <form
                                                                method="post"
                                                                action={`/databases/${database}/backups/${backup.name}/verify`}
                                                            >
                                                                <input
                                                                    type="hidden"
                                                                    name="_token"
                                                                    value={csrf_token}
                                                                />
                                                                <button
                                                                    type="submit"
                                                                    className="ui-btn ui-btn-secondary ui-btn-sm"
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
                                                                <input
                                                                    type="hidden"
                                                                    name="_token"
                                                                    value={csrf_token}
                                                                />
                                                                <button
                                                                    type="submit"
                                                                    className="ui-btn ui-btn-danger ui-btn-sm"
                                                                >
                                                                    Restore
                                                                </button>
                                                            </form>
                                                            <form
                                                                method="post"
                                                                action={`/databases/${database}/backups/${backup.name}/clone`}
                                                                className="flex items-center gap-2"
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
                                                                <input
                                                                    type="hidden"
                                                                    name="_token"
                                                                    value={csrf_token}
                                                                />
                                                                <input
                                                                    type="text"
                                                                    name="name"
                                                                    required
                                                                    placeholder="new-db"
                                                                    className="ui-input ui-input-mono"
                                                                    style={{
                                                                        width: 110,
                                                                        height: 28,
                                                                        minHeight: 28,
                                                                        padding: '0 8px',
                                                                        fontSize: 11.5,
                                                                    }}
                                                                />
                                                                <input
                                                                    type="hidden"
                                                                    name="confirm"
                                                                    value="true"
                                                                />
                                                                <button
                                                                    type="submit"
                                                                    className="ui-btn ui-btn-secondary ui-btn-sm"
                                                                >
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
                                                                <input
                                                                    type="hidden"
                                                                    name="_token"
                                                                    value={csrf_token}
                                                                />
                                                                <button
                                                                    type="submit"
                                                                    className="ui-btn ui-btn-danger ui-btn-sm"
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
                            </div>
                        )}
                    </div>
                </Panel>
            </div>
        </Page>
    );
}
