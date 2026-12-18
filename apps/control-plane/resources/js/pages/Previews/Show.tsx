import { Link } from '@inertiajs/react';

import { Icon } from '../../components/icons';
import {
    Page,
    PageHeader,
    Panel,
    PanelHeader,
    StatusBadge,
} from '../../components/ui';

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
        <Page narrow>
            <div className="ui-crumbs">
                <Link className="ui-link" href="/">
                    Applications
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">PR #{preview.pull_request}</span>
            </div>

            <PageHeader
                eyebrow="Preview"
                title={`PR #${preview.pull_request}`}
                subtitle={
                    <span className="flex flex-wrap items-center gap-2">
                        <span className="ui-mono">{preview.branch}</span>
                        <span>·</span>
                        <StatusBadge status={preview.status} label={preview.status} />
                    </span>
                }
                actions={
                    <>
                        <a
                            className="ui-btn ui-btn-secondary"
                            href={`http://${preview.host}:18084/`}
                        >
                            <Icon name="arrow-up-right" />
                            Open preview
                        </a>
                        {database?.branched && (
                            <form
                                method="post"
                                action={`/previews/${preview.id}/database/refresh`}
                                className="flex items-center"
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="ui-btn ui-btn-secondary">
                                    Refresh database branch
                                </button>
                            </form>
                        )}
                        <form
                            method="post"
                            action={`/previews/${preview.id}/delete`}
                            className="flex items-center"
                            onSubmit={(event) => {
                                if (
                                    !window.confirm(
                                        `Delete the preview for PR #${preview.pull_request}?`,
                                    )
                                ) {
                                    event.preventDefault();
                                }
                            }}
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <button type="submit" className="ui-btn ui-btn-danger">
                                Delete preview
                            </button>
                        </form>
                    </>
                }
            />

            <Panel>
                <PanelHeader title="Preview details" />
                <div className="ui-panel-body">
                    <dl className="ui-kv">
                        <dt>Host</dt>
                        <dd className="ui-mono">{preview.host}</dd>
                        <dt>URL</dt>
                        <dd>
                            <a className="ui-link" href={`http://${preview.host}:18084/`}>
                                Open preview
                            </a>
                        </dd>
                        <dt>Database</dt>
                        <dd className="ui-mono">
                            {database
                                ? `${database.name} (${database.branched ? 'branched' : 'shared'})`
                                : '—'}
                        </dd>
                    </dl>
                </div>
            </Panel>
        </Page>
    );
}
