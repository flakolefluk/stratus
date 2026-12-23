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
    Select,
    StatusBadge,
} from '../../components/ui';

type Resource = {
    name: string;
    spec: Record<string, any>;
    status: Record<string, any> | null;
};

function details(resource: Resource): string {
    const { spec } = resource;

    if (spec.engine) {
        if (spec.external) {
            const provider = spec.externalProvider ? ` (${spec.externalProvider})` : '';
            return `external ${spec.engine}${provider} · ${spec.externalHost ?? '?'}:${spec.externalPort ?? '?'}${
                spec.paused ? ' · paused' : ''
            }`;
        }
        return `${spec.engine} ${spec.version ?? ''} · ${spec.storageGb ?? '?'} GB${
            spec.paused ? ' · paused' : ''
        }`;
    }

    if (spec.external) {
        const provider = spec.externalProvider ? ` (${spec.externalProvider})` : '';
        return `external redis${provider} · ${spec.externalHost ?? '?'}:${spec.externalPort ?? '?'}${
            spec.paused ? ' · paused' : ''
        }`;
    }

    if (spec.sizeMb !== undefined) {
        return `${spec.sizeMb} MB · ${spec.evictionPolicy ?? 'allkeys-lru'}${
            spec.paused ? ' · paused' : ''
        }`;
    }

    if (spec.maxWorkers !== undefined) {
        return `queue ${spec.name ?? 'default'} · ${
            spec.desiredWorkers ?? spec.maxWorkers
        } of ${spec.maxWorkers} worker(s)`;
    }

    return '—';
}

function ResourceTable({
    title,
    rows,
    backups = false,
    resource,
    application,
    csrf_token,
}: {
    title: string;
    rows: Resource[];
    backups?: boolean;
    resource?: 'database' | 'cache' | 'queue';
    application: string;
    csrf_token: string;
}) {
    return (
        <Panel>
            <PanelHeader title={title} />
            <div className="ui-panel-body">
                {rows.length === 0 ? (
                    <EmptyState title="None yet." />
                ) : (
                    <div className="ui-table-wrap">
                        <table className="ui-table">
                            <thead>
                                <tr>
                                    <th>Name</th>
                                    <th>Details</th>
                                    <th className="text-right">Preview</th>
                                    <th>Status</th>
                                </tr>
                            </thead>
                            <tbody>
                                {rows.map((row) => (
                                    <tr key={row.name}>
                                        <td>
                                            <div className="flex flex-wrap items-center gap-2">
                                                {resource === 'database' ? (
                                                    <Link
                                                        className="ui-link ui-mono"
                                                        href={`/databases/${row.name}`}
                                                    >
                                                        {row.name}
                                                    </Link>
                                                ) : resource === 'cache' ? (
                                                    <Link
                                                        className="ui-link ui-mono"
                                                        href={`/caches/${row.name}`}
                                                    >
                                                        {row.name}
                                                    </Link>
                                                ) : (
                                                    <Link
                                                        className="ui-link ui-mono"
                                                        href={`/queues/${row.name}`}
                                                    >
                                                        {row.name}
                                                    </Link>
                                                )}
                                                {backups ? (
                                                    <Link
                                                        className="ui-btn ui-btn-secondary ui-btn-sm"
                                                        href={`/databases/${row.name}/backups`}
                                                    >
                                                        Backups
                                                    </Link>
                                                ) : null}
                                                {resource ? (
                                                    <form
                                                        method="post"
                                                        action={`/${resource}s/${row.name}/${row.spec.paused ? 'resume' : 'pause'}`}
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
                                                            {row.spec.paused ? 'Resume' : 'Pause'}
                                                        </button>
                                                    </form>
                                                ) : null}
                                            </div>
                                        </td>
                                        <td>{details(row)}</td>
                                        <td className="text-right">
                                            {resource ? (
                                                <form
                                                    method="post"
                                                    action={`/applications/${application}/resources/${
                                                        resource === 'database'
                                                            ? 'databases'
                                                            : resource === 'cache'
                                                              ? 'caches'
                                                              : 'queues'
                                                    }/${row.name}/preview`}
                                                    className="inline-flex justify-end"
                                                >
                                                    <input
                                                        type="hidden"
                                                        name="_token"
                                                        value={csrf_token}
                                                    />
                                                    <input
                                                        type="hidden"
                                                        name="preview"
                                                        value={
                                                            row.spec.preview === false
                                                                ? 'true'
                                                                : 'false'
                                                        }
                                                    />
                                                    <button
                                                        type="submit"
                                                        className="ui-btn ui-btn-secondary ui-btn-sm"
                                                    >
                                                        {row.spec.preview === false
                                                            ? 'attach'
                                                            : 'skip'}
                                                    </button>
                                                </form>
                                            ) : (
                                                '—'
                                            )}
                                        </td>
                                        <td>
                                            <StatusBadge
                                                status={row.status?.ready ? 'ready' : 'provisioning'}
                                                label={row.status?.ready ? 'Ready' : 'Provisioning'}
                                            />
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                )}
            </div>
        </Panel>
    );
}

type Application = {
    id: number;
    name: string;
    slug: string;
};

type Bucket = {
    credentials_ready?: boolean;
    id: number;
    name: string;
    endpoint: string;
    region: string;
    bucket_name: string;
    path_style: boolean;
};

export default function ApplicationResources({
    application,
    databases,
    caches,
    queues,
    buckets,
    csrf_token,
}: {
    application: Application;
    databases: Resource[];
    caches: Resource[];
    queues: Resource[];
    buckets: Bucket[];
    csrf_token: string;
}) {
    return (
        <Page>
            <div className="ui-crumbs">
                <Link className="ui-link" href="/">
                    Applications
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">{application.name}</span>
            </div>

            <PageHeader
                eyebrow="Managed resources"
                title={`${application.name} resources`}
                subtitle="Managed databases, caches, and queue workers."
            />

            <div className="flex flex-col gap-5">
                <Panel>
                    <PanelHeader
                        title="Add database"
                        description="Create a managed database or attach an existing connection URL."
                    />
                    <div className="ui-panel-body flex flex-col gap-5">
                        <form method="post" action={`/applications/${application.slug}/databases`}>
                            <input type="hidden" name="_token" value={csrf_token} />
                            <div className="flex flex-wrap items-end gap-3">
                                <Field label="New database" className="min-w-[220px] flex-1">
                                    <Input
                                        type="text"
                                        name="name"
                                        placeholder="my-app-db"
                                        required
                                    />
                                </Field>
                                <button type="submit" className="ui-btn ui-btn-primary">
                                    Create
                                </button>
                            </div>
                        </form>
                        <form
                            method="post"
                            action={`/applications/${application.slug}/databases`}
                            className="border-t border-white/8 pt-5"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <input type="hidden" name="external" value="true" />
                            <div className="flex flex-wrap items-end gap-3">
                                <Field
                                    label="Attach existing database"
                                    className="min-w-[200px] flex-1"
                                >
                                    <Input
                                        type="text"
                                        name="name"
                                        placeholder="shared-db"
                                        required
                                    />
                                </Field>
                                <Field label="Provider" className="w-44">
                                    <Select name="provider" defaultValue="generic">
                                        <option value="generic">Generic</option>
                                        <option value="aws-rds">AWS RDS</option>
                                        <option value="aws-aurora">AWS Aurora</option>
                                        <option value="neon">Neon</option>
                                        <option value="planetscale">PlanetScale</option>
                                        <option value="azure-flexible-server">
                                            Azure Flexible Server
                                        </option>
                                        <option value="gcp-cloud-sql">GCP Cloud SQL</option>
                                        <option value="digitalocean">DigitalOcean</option>
                                    </Select>
                                </Field>
                                <Field
                                    label="Connection URL"
                                    className="min-w-[260px] flex-[2]"
                                >
                                    <Input
                                        type="text"
                                        name="url"
                                        placeholder="postgres://user:pass@host:5432/db"
                                        required
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <button type="submit" className="ui-btn ui-btn-secondary">
                                    Attach
                                </button>
                            </div>
                        </form>
                    </div>
                </Panel>

                <ResourceTable
                    title="Databases"
                    rows={databases}
                    backups
                    resource="database"
                    application={application.slug}
                    csrf_token={csrf_token}
                />

                <Panel>
                    <PanelHeader
                        title="Add cache"
                        description="Provision a managed cache or attach an existing connection URL."
                    />
                    <div className="ui-panel-body flex flex-col gap-5">
                        <form method="post" action={`/applications/${application.slug}/caches`}>
                            <input type="hidden" name="_token" value={csrf_token} />
                            <div className="flex flex-wrap items-end gap-3">
                                <Field
                                    label="New cache"
                                    className="min-w-[200px] flex-1"
                                >
                                    <Input
                                        type="text"
                                        name="name"
                                        placeholder="my-app-cache"
                                        required
                                    />
                                </Field>
                                <Field label="Size (MB)" className="w-32">
                                    <Input
                                        type="number"
                                        name="size_mb"
                                        min={250}
                                        defaultValue={256}
                                    />
                                </Field>
                                <button type="submit" className="ui-btn ui-btn-primary">
                                    Create
                                </button>
                            </div>
                        </form>
                        <form
                            method="post"
                            action={`/applications/${application.slug}/caches`}
                            className="border-t border-white/8 pt-5"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <input type="hidden" name="external" value="true" />
                            <div className="flex flex-wrap items-end gap-3">
                                <Field
                                    label="Attach existing cache"
                                    className="min-w-[200px] flex-1"
                                >
                                    <Input
                                        type="text"
                                        name="name"
                                        placeholder="shared-cache"
                                        required
                                    />
                                </Field>
                                <Field label="Provider" className="w-44">
                                    <Select name="provider" defaultValue="generic">
                                        <option value="generic">Generic</option>
                                        <option value="aws-elasticache">AWS ElastiCache</option>
                                        <option value="upstash">Upstash</option>
                                        <option value="azure-redis">Azure Cache for Redis</option>
                                        <option value="gcp-memorystore">GCP Memorystore</option>
                                        <option value="digitalocean">DigitalOcean</option>
                                    </Select>
                                </Field>
                                <Field
                                    label="Connection URL"
                                    className="min-w-[260px] flex-[2]"
                                >
                                    <Input
                                        type="text"
                                        name="url"
                                        placeholder="rediss://user:pass@host:6379/0"
                                        required
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <button type="submit" className="ui-btn ui-btn-secondary">
                                    Attach
                                </button>
                            </div>
                        </form>
                    </div>
                </Panel>

                <ResourceTable
                    title="Caches"
                    rows={caches}
                    resource="cache"
                    application={application.slug}
                    csrf_token={csrf_token}
                />

                <Panel>
                    <PanelHeader
                        title="Add queue worker"
                        description="Create a worker or scale queues from their backlog."
                    />
                    <div className="ui-panel-body flex flex-col gap-5">
                        <form method="post" action={`/applications/${application.slug}/queues`}>
                            <input type="hidden" name="_token" value={csrf_token} />
                            <div className="flex flex-wrap items-end gap-3">
                                <Field
                                    label="New worker"
                                    className="min-w-[200px] flex-1"
                                >
                                    <Input
                                        type="text"
                                        name="name"
                                        placeholder="my-app-worker"
                                        required
                                    />
                                </Field>
                                <Field
                                    label="Environment"
                                    className="min-w-[160px] flex-1"
                                >
                                    <Input
                                        type="text"
                                        name="environment"
                                        defaultValue="production"
                                        required
                                    />
                                </Field>
                                <Field label="Queue" className="w-36">
                                    <Input
                                        type="text"
                                        name="queue_name"
                                        defaultValue="default"
                                    />
                                </Field>
                                <button type="submit" className="ui-btn ui-btn-primary">
                                    Create
                                </button>
                            </div>
                        </form>
                        <form
                            method="post"
                            action="/queues/autoscale"
                            className="border-t border-white/8 pt-5"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <div className="flex flex-wrap items-end justify-end gap-3">
                                <button type="submit" className="ui-btn ui-btn-secondary">
                                    <Icon name="refresh" />
                                    Scale queues from backlog
                                </button>
                            </div>
                        </form>
                    </div>
                </Panel>

                <ResourceTable
                    title="Queues"
                    rows={queues}
                    resource="queue"
                    application={application.slug}
                    csrf_token={csrf_token}
                />

                <Panel>
                    <PanelHeader
                        title="Object storage buckets"
                        description={
                            <>
                                External S3-compatible buckets. Create one, then link it to an
                                environment with{' '}
                                <span className="ui-mono">
                                    env-update --resource &lt;name&gt;
                                </span>
                                .
                            </>
                        }
                        actions={
                            <a
                                className="ui-btn ui-btn-secondary ui-btn-sm"
                                href={`/applications/${application.slug}/buckets/export`}
                            >
                                <Icon name="download" />
                                Download buckets CSV
                            </a>
                        }
                    />
                    <div className="ui-panel-body flex flex-col gap-5">
                        {buckets.length === 0 ? (
                            <EmptyState title="No buckets attached." />
                        ) : (
                            <div className="ui-table-wrap">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>Bucket</th>
                                            <th>Connection</th>
                                            <th>Credentials</th>
                                            <th className="text-right">Actions</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {buckets.map((bucket) => (
                                            <tr key={bucket.id}>
                                                <td>
                                                    <Link
                                                        className="ui-link ui-mono"
                                                        href={`/buckets/${bucket.name}`}
                                                    >
                                                        {bucket.name}
                                                    </Link>
                                                </td>
                                                <td className="ui-mono text-[var(--ink-muted)]">
                                                    {bucket.endpoint} · {bucket.bucket_name} ·{' '}
                                                    {bucket.region}
                                                </td>
                                                <td>
                                                    {bucket.credentials_ready === false ? (
                                                        <Link
                                                            href={`/buckets/${bucket.name}`}
                                                            className="ui-btn ui-btn-danger ui-btn-sm"
                                                        >
                                                            credentials missing
                                                        </Link>
                                                    ) : (
                                                        <span className="text-[var(--ink-faint)]">
                                                            —
                                                        </span>
                                                    )}
                                                </td>
                                                <td className="text-right">
                                                    <div className="flex items-center justify-end gap-2 whitespace-nowrap">
                                                        <form
                                                            method="post"
                                                            action={`/buckets/${bucket.name}/delete`}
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
                                                                Remove
                                                            </button>
                                                        </form>
                                                    </div>
                                                </td>
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            </div>
                        )}
                        <form
                            method="post"
                            action={`/applications/${application.slug}/buckets`}
                            className="border-t border-white/8 pt-5"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <div className="ui-form-grid">
                                <Field label="Name" hint="Required">
                                    <Input name="name" placeholder="siren-uploads" required />
                                </Field>
                                <Field label="S3 bucket" hint="Required">
                                    <Input
                                        name="bucket_name"
                                        placeholder="siren-uploads"
                                        required
                                    />
                                </Field>
                                <Field label="Endpoint">
                                    <Input
                                        name="endpoint"
                                        placeholder="https://s3.example.com (or leave blank for bundled)"
                                    />
                                </Field>
                                <Field label="Region">
                                    <Input name="region" defaultValue="us-east-1" />
                                </Field>
                                <Field label="Access key ID" hint="Required">
                                    <Input name="access_key_id" required />
                                </Field>
                                <Field label="Secret access key" hint="Required">
                                    <Input
                                        type="password"
                                        name="secret_access_key"
                                        required
                                    />
                                </Field>
                                <label className="ui-checkbox-row ui-field-span">
                                    <input type="checkbox" name="path_style" value="true" />
                                    <span>Path-style endpoint</span>
                                </label>
                            </div>
                            <div className="ui-form-footer">
                                <span className="ui-help">
                                    Attach an external S3-compatible bucket to this application.
                                </span>
                                <button type="submit" className="ui-btn ui-btn-primary">
                                    Attach bucket
                                </button>
                            </div>
                        </form>
                    </div>
                </Panel>
            </div>
        </Page>
    );
}
