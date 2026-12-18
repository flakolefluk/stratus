import { Link } from '@inertiajs/react';
import { useState, type ChangeEvent } from 'react';

import AuditTimeline, { type AuditEntry } from '../../components/AuditTimeline';
import { Icon } from '../../components/icons';
import {
    Alert,
    EmptyState,
    Field,
    Input,
    Page,
    PageHeader,
    Panel,
    PanelHeader,
    Textarea,
} from '../../components/ui';

type Bucket = {
    id: number;
    name: string;
    endpoint: string;
    region: string;
    bucket_name: string;
    path_style: boolean;
};

type Object = {
    key: string;
    size: number;
    last_modified: string | null;
};

export default function BucketShow({
    bucket,
    application,
    objects,
    prefix,
    next_token,
    error,
    credentials_ready,
    audit,
    csrf_token,
}: {
    bucket: Bucket;
    application: { name: string; slug: string };
    objects: Object[];
    prefix: string;
    next_token: string | null;
    error: string | null;
    credentials_ready: boolean;
    audit: AuditEntry[];
    csrf_token: string;
}) {
    const [uploadState, setUploadState] = useState<string | null>(null);

    async function uploadFile(event: ChangeEvent<HTMLInputElement>) {
        const file = event.target.files?.[0];
        if (!file) return;

        const key = prefix
            ? `${prefix.replace(/\/$/, '')}/${file.name}`
            : file.name;
        setUploadState(`Uploading ${file.name}...`);

        try {
            const response = await fetch(
                `/buckets/${bucket.name}/objects/raw?key=${encodeURIComponent(key)}`,
                {
                    method: 'PUT',
                    headers: {
                        'content-type': file.type || 'application/octet-stream',
                    },
                    body: file,
                },
            );
            if (!response.ok) {
                throw new Error(await response.text());
            }
            setUploadState(`Uploaded ${key}`);
            window.location.reload();
        } catch (error) {
            setUploadState(`Upload failed: ${String(error)}`);
        }
    }

    return (
        <Page>
            <div className="ui-crumbs">
                <Link className="ui-link" href={`/applications/${application.slug}/resources`}>
                    {application.name} resources
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">{bucket.name}</span>
            </div>

            <PageHeader
                eyebrow="Object storage"
                title={bucket.name}
                subtitle={
                    <span className="ui-mono">
                        {bucket.endpoint} · {bucket.bucket_name} · {bucket.region}
                    </span>
                }
            />

            {!credentials_ready ? (
                <Alert tone="danger" className="mb-4">
                    Credentials are missing for this bucket. Set the access and secret keys under
                    Settings and credentials before using it.
                </Alert>
            ) : null}

            {error ? (
                <Alert tone="danger" className="mb-4">
                    {error}
                </Alert>
            ) : null}

            <div className="flex flex-col gap-5">
                <Panel>
                    <form method="get" action={`/buckets/${bucket.name}`}>
                        <div className="ui-panel-body">
                            <div className="flex flex-wrap items-end gap-3">
                                <Field label="Prefix" className="min-w-[220px] flex-1">
                                    <Input
                                        type="text"
                                        name="prefix"
                                        defaultValue={prefix}
                                        placeholder="images/"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <button type="submit" className="ui-btn ui-btn-secondary">
                                    Filter
                                </button>
                            </div>
                        </div>
                    </form>
                </Panel>

                <Panel>
                    <PanelHeader title="Objects" />
                    <div className="ui-panel-body flex flex-col gap-4">
                        {objects.length === 0 ? (
                            <EmptyState
                                title={`No objects${prefix ? ' for this prefix' : ''}.`}
                            />
                        ) : (
                            <div className="ui-table-wrap">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>Key</th>
                                            <th>Size</th>
                                            <th>Modified</th>
                                            <th className="text-right">Actions</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {objects.map((object) => (
                                            <tr key={object.key}>
                                                <td className="ui-mono break-all">{object.key}</td>
                                                <td>{object.size}</td>
                                                <td className="ui-mono whitespace-nowrap">
                                                    {object.last_modified ?? '-'}
                                                </td>
                                                <td className="text-right">
                                                    <div className="flex items-center justify-end gap-2 whitespace-nowrap">
                                                        <a
                                                            className="ui-btn ui-btn-ghost ui-btn-sm"
                                                            target="_blank"
                                                            rel="noreferrer"
                                                            href={`/buckets/${bucket.name}/objects/preview?key=${encodeURIComponent(object.key)}`}
                                                        >
                                                            View
                                                        </a>
                                                        <a
                                                            className="ui-btn ui-btn-secondary ui-btn-sm"
                                                            href={`/buckets/${bucket.name}/objects/download?key=${encodeURIComponent(object.key)}`}
                                                        >
                                                            Download
                                                        </a>
                                                        <a
                                                            className="ui-btn ui-btn-ghost ui-btn-sm"
                                                            target="_blank"
                                                            rel="noreferrer"
                                                            href={`/buckets/${bucket.name}/objects/presign?key=${encodeURIComponent(object.key)}`}
                                                        >
                                                            Link
                                                        </a>
                                                        <form
                                                            method="post"
                                                            action={`/buckets/${bucket.name}/objects/delete?key=${encodeURIComponent(object.key)}`}
                                                            onSubmit={(event) => {
                                                                if (
                                                                    !window.confirm(`Delete ${object.key}?`)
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
                                                </td>
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            </div>
                        )}
                        {next_token ? (
                            <div>
                                <Link
                                    className="ui-btn ui-btn-secondary ui-btn-sm"
                                    href={`/buckets/${bucket.name}?prefix=${encodeURIComponent(prefix)}&continuation_token=${encodeURIComponent(next_token)}`}
                                >
                                    Next page
                                    <Icon name="arrow-right" />
                                </Link>
                            </div>
                        ) : null}
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader title="Upload text" />
                    <form method="post" action={`/buckets/${bucket.name}/objects`}>
                        <input type="hidden" name="_token" value={csrf_token} />
                        <div className="ui-panel-body">
                            <div className="ui-form-grid">
                                <Field label="Key" hint="Required">
                                    <Input
                                        type="text"
                                        name="key"
                                        required
                                        placeholder="notes/hello.txt"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="Content type">
                                    <Input
                                        type="text"
                                        name="content_type"
                                        placeholder="text/plain"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="Content" hint="Required" className="ui-field-span">
                                    <Textarea
                                        name="content"
                                        required
                                        rows={4}
                                        className="ui-textarea-mono"
                                    />
                                </Field>
                            </div>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">Text objects are written under the current prefix.</span>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Upload
                            </button>
                        </div>
                    </form>
                </Panel>

                <Panel>
                    <PanelHeader title="Copy or move" />
                    <form method="post" action={`/buckets/${bucket.name}/objects/copy`}>
                        <input type="hidden" name="_token" value={csrf_token} />
                        <div className="ui-panel-body">
                            <div className="ui-form-grid">
                                <Field label="From key" hint="Required">
                                    <Input
                                        type="text"
                                        name="from"
                                        required
                                        placeholder="notes/old.txt"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="To key" hint="Required">
                                    <Input
                                        type="text"
                                        name="to"
                                        required
                                        placeholder="notes/new.txt"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <label className="ui-checkbox-row ui-field-span">
                                    <input type="checkbox" name="move_source" value="true" />
                                    <span>Move (delete the source)</span>
                                </label>
                            </div>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">
                                Copying creates a new object; moving deletes the source afterwards.
                            </span>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Copy
                            </button>
                        </div>
                    </form>
                </Panel>

                <Panel>
                    <PanelHeader title="Settings and credentials" />
                    <form method="post" action={`/buckets/${bucket.name}/update`}>
                        <input type="hidden" name="_token" value={csrf_token} />
                        <div className="ui-panel-body">
                            <div className="ui-form-grid">
                                <Field label="Endpoint">
                                    <Input
                                        type="text"
                                        name="endpoint"
                                        defaultValue={bucket.endpoint}
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="Bucket name">
                                    <Input
                                        type="text"
                                        name="bucket_name"
                                        defaultValue={bucket.bucket_name}
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="Region">
                                    <Input
                                        type="text"
                                        name="region"
                                        defaultValue={bucket.region}
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="New access key (optional)">
                                    <Input
                                        type="password"
                                        name="access_key_id"
                                        autoComplete="off"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="New secret key (optional)">
                                    <Input
                                        type="password"
                                        name="secret_access_key"
                                        autoComplete="off"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <label className="ui-checkbox-row ui-field-span">
                                    <input
                                        type="checkbox"
                                        name="path_style"
                                        value="true"
                                        defaultChecked={bucket.path_style}
                                    />
                                    <span>Path-style endpoint</span>
                                </label>
                            </div>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">
                                Leave the access and secret keys blank to keep the current credentials.
                            </span>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Save bucket
                            </button>
                        </div>
                    </form>
                </Panel>

                <Panel>
                    <PanelHeader title="Delete prefix" />
                    <form
                        method="post"
                        action={`/buckets/${bucket.name}/objects/delete-prefix`}
                        onSubmit={(event) => {
                            if (!window.confirm('Delete every object under this prefix?')) {
                                event.preventDefault();
                            }
                        }}
                    >
                        <input type="hidden" name="_token" value={csrf_token} />
                        <div className="ui-panel-body">
                            <div className="flex flex-wrap items-end gap-3">
                                <Field
                                    label="Prefix"
                                    hint="Required"
                                    className="min-w-[220px] flex-1"
                                >
                                    <Input
                                        type="text"
                                        name="prefix"
                                        required
                                        placeholder="logs/2026/"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <label className="ui-checkbox-row pb-2">
                                    <input
                                        type="checkbox"
                                        name="confirm"
                                        value="true"
                                        required
                                    />
                                    <span>Confirm</span>
                                </label>
                            </div>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">
                                Removes every object under the given prefix.
                            </span>
                            <button type="submit" className="ui-btn ui-btn-danger">
                                Delete prefix
                            </button>
                        </div>
                    </form>
                </Panel>

                <Panel>
                    <PanelHeader title="Copy or move object" />
                    <form method="post" action={`/buckets/${bucket.name}/objects/copy`}>
                        <input type="hidden" name="_token" value={csrf_token} />
                        <div className="ui-panel-body">
                            <div className="ui-form-grid">
                                <Field label="From key" hint="Required">
                                    <Input
                                        type="text"
                                        name="from"
                                        required
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="To key" hint="Required">
                                    <Input
                                        type="text"
                                        name="to"
                                        required
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <label className="ui-checkbox-row ui-field-span">
                                    <input type="checkbox" name="move_source" value="true" />
                                    <span>Move source</span>
                                </label>
                            </div>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">
                                Use full object keys, including any prefix.
                            </span>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Copy
                            </button>
                        </div>
                    </form>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Presigned upload"
                        description="Open an upload URL to PUT a large object without credentials."
                    />
                    <form
                        method="get"
                        action={`/buckets/${bucket.name}/objects/presign-upload`}
                        target="_blank"
                    >
                        <div className="ui-panel-body">
                            <div className="flex flex-wrap items-end gap-3">
                                <Field
                                    label="Key"
                                    hint="Required"
                                    className="min-w-[200px] flex-1"
                                >
                                    <Input
                                        type="text"
                                        name="key"
                                        required
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="Expires (s)" className="w-32">
                                    <Input
                                        type="number"
                                        name="expires"
                                        min={1}
                                        max={604800}
                                        defaultValue={900}
                                    />
                                </Field>
                                <Field
                                    label="Content-Type (optional)"
                                    className="min-w-[200px] flex-1"
                                >
                                    <Input
                                        type="text"
                                        name="content_type"
                                        placeholder="image/png"
                                        className="ui-input-mono"
                                    />
                                </Field>
                            </div>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">
                                Opens in a new tab with a signed upload URL.
                            </span>
                            <button type="submit" className="ui-btn ui-btn-secondary">
                                Open upload URL
                            </button>
                        </div>
                    </form>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Upload file"
                        description="Binary files up to 25 MB go under the current prefix."
                    />
                    <div className="ui-panel-body flex flex-col gap-3">
                        <input
                            type="file"
                            onChange={uploadFile}
                            className="block text-sm"
                        />
                        {uploadState ? <p className="ui-help">{uploadState}</p> : null}
                    </div>
                </Panel>
            </div>

            <AuditTimeline
                entries={audit}
                csvHref={`/buckets/${bucket.name}/activity.csv`}
                auditHref={`/audit?subject_id=${encodeURIComponent(bucket.name)}`}
            />
        </Page>
    );
}
