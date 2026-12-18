import { Link } from '@inertiajs/react';

import { Icon } from '../../components/icons';
import {
    Alert,
    Page,
    PageHeader,
    Panel,
    PanelHeader,
    StatusBadge,
} from '../../components/ui';

type Deployment = {
    id: number;
    commit_sha: string;
    status: string;
    triggered_by: string;
    failure_reason?: string | null;
};

type Config = {
    env?: Record<string, string>;
    resources?: string[];
    healthPath?: string;
    healthPeriodSeconds?: number;
    [key: string]: unknown;
};

export default function DeploymentShow({
    deployment,
    config,
    csrf_token,
}: {
    deployment: Deployment;
    config: Config | null;
    csrf_token: string;
}) {
    return (
        <Page narrow>
            <div className="ui-crumbs">
                <Link className="ui-link" href="/">
                    Applications
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Deployment #{deployment.id}</span>
            </div>

            <PageHeader
                eyebrow="Deployment"
                title={`Deployment #${deployment.id}`}
                subtitle={
                    <span className="flex flex-wrap items-center gap-2">
                        <span className="ui-mono">{deployment.commit_sha}</span>
                        <span>·</span>
                        <StatusBadge status={deployment.status} label={deployment.status} />
                        <span>·</span>
                        <span>{deployment.triggered_by}</span>
                    </span>
                }
                actions={
                    <>
                        <Link
                            href={`/deployments/${deployment.id}/logs`}
                            className="ui-btn ui-btn-secondary"
                        >
                            <Icon name="terminal" />
                            Build logs
                        </Link>
                        <form
                            method="post"
                            action={`/deployments/${deployment.id}/retry`}
                            className="flex items-center"
                            onSubmit={(event) => {
                                if (!window.confirm(`Retry deployment #${deployment.id}?`)) {
                                    event.preventDefault();
                                }
                            }}
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <button type="submit" className="ui-btn ui-btn-secondary">
                                Retry deployment
                            </button>
                        </form>
                        <form
                            method="post"
                            action={`/deployments/${deployment.id}/cancel`}
                            className="flex items-center"
                            onSubmit={(event) => {
                                if (!window.confirm(`Cancel deployment #${deployment.id}?`)) {
                                    event.preventDefault();
                                }
                            }}
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <button type="submit" className="ui-btn ui-btn-danger">
                                Cancel deployment
                            </button>
                        </form>
                    </>
                }
            />

            {deployment.failure_reason ? (
                <Alert tone="danger" title="Failure reason" className="mb-5">
                    <pre className="ui-mono mt-2 whitespace-pre-wrap break-words border-0 bg-transparent p-0 text-[11.5px]">
                        {deployment.failure_reason}
                    </pre>
                </Alert>
            ) : null}

            {config && (
                <Panel>
                    <PanelHeader
                        title="Configuration snapshot"
                        description="What this release applied. Sensitive values are masked."
                    />
                    <div className="ui-panel-body">
                        {config.env && Object.keys(config.env).length > 0 && (
                            <div className="ui-table-wrap mb-4">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>Variable</th>
                                            <th>Value</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {Object.entries(config.env)
                                            .sort(([left], [right]) => left.localeCompare(right))
                                            .map(([key, value]) => (
                                                <tr key={key}>
                                                    <td className="ui-mono whitespace-nowrap">{key}</td>
                                                    <td className="ui-mono break-all text-[var(--ink-muted)]">
                                                        {value}
                                                    </td>
                                                </tr>
                                            ))}
                                    </tbody>
                                </table>
                            </div>
                        )}
                        <dl className="ui-kv">
                            {Object.entries(config)
                                .filter(([key]) => key !== 'env')
                                .map(([key, value]) => (
                                    <div key={key} className="contents">
                                        <dt className="ui-mono">{key}</dt>
                                        <dd className="ui-mono">
                                            {JSON.stringify(value)?.replace(/^"|"$/g, '')}
                                        </dd>
                                    </div>
                                ))}
                        </dl>
                    </div>
                </Panel>
            )}
        </Page>
    );
}
