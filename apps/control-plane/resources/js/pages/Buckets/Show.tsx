import { useState, type ChangeEvent } from 'react';
import AuditTimeline, { type AuditEntry } from '../../components/AuditTimeline';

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
        <main className="mx-auto max-w-3xl p-8">
            <a className="text-sm underline" href={`/applications/${application.slug}/resources`}>
                {application.name} resources
            </a>

            <h1 className="mt-4 text-3xl font-semibold">{bucket.name}</h1>
            {!credentials_ready ? (
                <p className="mt-2 rounded border border-red-300 bg-red-50 p-3 text-sm text-red-800">
                    Credentials are missing for this bucket. Set the access and secret keys under
                    Settings and credentials before using it.
                </p>
            ) : null}
            <p className="mt-1 text-sm text-neutral-500">
                {bucket.endpoint} · {bucket.bucket_name} · {bucket.region}
            </p>

            {error ? (
                <p className="mt-4 rounded-lg border border-red-300 bg-red-50 p-3 text-sm text-red-800">
                    {error}
                </p>
            ) : null}

            <form method="get" action={`/buckets/${bucket.name}`} className="mt-6 flex items-end gap-3">
                <label className="flex-1 text-sm">
                    <span className="block text-neutral-500">Prefix</span>
                    <input
                        type="text"
                        name="prefix"
                        defaultValue={prefix}
                        placeholder="images/"
                        className="mt-1 w-full rounded border px-3 py-2 font-mono"
                    />
                </label>
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Filter
                </button>
            </form>

            <table className="mt-6 w-full text-left text-sm">
                <thead>
                    <tr>
                        <th className="border-b py-2">Key</th>
                        <th className="border-b py-2">Size</th>
                        <th className="border-b py-2">Modified</th>
                        <th className="border-b py-2"></th>
                    </tr>
                </thead>
                <tbody>
                    {objects.map((object) => (
                        <tr key={object.key}>
                            <td className="border-b py-2 font-mono text-xs">{object.key}</td>
                            <td className="border-b py-2">{object.size}</td>
                            <td className="border-b py-2 font-mono text-xs">
                                {object.last_modified ?? '-'}
                            </td>
                            <td className="border-b py-2 text-right">
                                <div className="flex items-center justify-end gap-3">
                                <a
                                    className="text-xs underline"
                                    target="_blank"
                                    rel="noreferrer"
                                    href={`/buckets/${bucket.name}/objects/preview?key=${encodeURIComponent(object.key)}`}
                                >
                                    View
                                </a>
                                <a
                                    className="text-xs underline"
                                    href={`/buckets/${bucket.name}/objects/download?key=${encodeURIComponent(object.key)}`}
                                >
                                    Download
                                </a>
                                <a
                                    className="ml-2 text-xs underline"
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
                                        if (!window.confirm(`Delete ${object.key}?`)) {
                                            event.preventDefault();
                                        }
                                    }}
                                >
                                    <input type="hidden" name="_token" value={csrf_token} />
                                    <button type="submit" className="text-xs text-red-700 underline">
                                        Delete
                                    </button>
                                </form>
                                </div>
                            </td>
                        </tr>
                    ))}
                </tbody>
            </table>
            {objects.length === 0 ? (
                <p className="mt-3 text-sm text-neutral-500">No objects{prefix ? ' for this prefix' : ''}.</p>
            ) : null}
            {next_token ? (
                <a
                    className="mt-3 inline-block text-sm underline"
                    href={`/buckets/${bucket.name}?prefix=${encodeURIComponent(prefix)}&continuation_token=${encodeURIComponent(next_token)}`}
                >
                    Next page
                </a>
            ) : null}

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Upload text</h2>
                <form
                    method="post"
                    action={`/buckets/${bucket.name}/objects`}
                    className="mt-3 space-y-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="block text-sm">
                        <span className="block text-neutral-500">Key</span>
                        <input
                            type="text"
                            name="key"
                            required
                            placeholder="notes/hello.txt"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="block text-sm">
                        <span className="block text-neutral-500">Content</span>
                        <textarea
                            name="content"
                            required
                            rows={4}
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="block text-sm">
                        <span className="block text-neutral-500">Content type</span>
                        <input
                            type="text"
                            name="content_type"
                            placeholder="text/plain"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        Upload
                    </button>
                </form>

                <h2 className="mt-8 text-xl font-semibold">Copy or move</h2>
                <form
                    method="post"
                    action={`/buckets/${bucket.name}/objects/copy`}
                    className="mt-3 grid grid-cols-2 items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">From key</span>
                        <input
                            type="text"
                            name="from"
                            required
                            placeholder="notes/old.txt"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">To key</span>
                        <input
                            type="text"
                            name="to"
                            required
                            placeholder="notes/new.txt"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="flex items-center gap-2 text-sm">
                        <input type="checkbox" name="move_source" value="true" />
                        Move (delete the source)
                    </label>
                    <button type="submit" className="w-fit rounded-lg border px-3 py-2 text-sm font-medium">
                        Copy
                    </button>
                </form>

                <h2 className="mt-8 text-xl font-semibold">Settings and credentials</h2>
                <form
                    method="post"
                    action={`/buckets/${bucket.name}/update`}
                    className="mt-3 grid grid-cols-2 items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Endpoint</span>
                        <input
                            type="text"
                            name="endpoint"
                            defaultValue={bucket.endpoint}
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Bucket name</span>
                        <input
                            type="text"
                            name="bucket_name"
                            defaultValue={bucket.bucket_name}
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Region</span>
                        <input
                            type="text"
                            name="region"
                            defaultValue={bucket.region}
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="flex items-center gap-2 pb-2 text-sm">
                        <input
                            type="checkbox"
                            name="path_style"
                            value="true"
                            defaultChecked={bucket.path_style}
                        />
                        Path-style endpoint
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">New access key (optional)</span>
                        <input
                            type="password"
                            name="access_key_id"
                            autoComplete="off"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">New secret key (optional)</span>
                        <input
                            type="password"
                            name="secret_access_key"
                            autoComplete="off"
                            className="mt-1 w-full rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <button
                        type="submit"
                        className="col-span-2 w-fit rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Save bucket
                    </button>
                </form>

                <h2 className="mt-8 text-xl font-semibold">Delete prefix</h2>
                <form
                    method="post"
                    action={`/buckets/${bucket.name}/objects/delete-prefix`}
                    className="mt-3 flex items-end gap-3"
                    onSubmit={(event) => {
                        if (!window.confirm('Delete every object under this prefix?')) {
                            event.preventDefault();
                        }
                    }}
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Prefix</span>
                        <input
                            type="text"
                            name="prefix"
                            required
                            placeholder="logs/2026/"
                            className="mt-1 rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="flex items-center gap-2 text-sm">
                        <input type="checkbox" name="confirm" value="true" required />
                        Confirm
                    </label>
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium text-red-700">
                        Delete prefix
                    </button>
                </form>

                <h2 className="mt-8 text-xl font-semibold">Copy or move object</h2>
                <form
                    method="post"
                    action={`/buckets/${bucket.name}/objects/copy`}
                    className="mt-3 flex flex-wrap items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">From key</span>
                        <input
                            type="text"
                            name="from"
                            required
                            className="mt-1 rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">To key</span>
                        <input
                            type="text"
                            name="to"
                            required
                            className="mt-1 rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="flex items-center gap-2 pb-2 text-sm">
                        <input type="checkbox" name="move_source" value="true" />
                        Move source
                    </label>
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        Copy
                    </button>
                </form>

                <h2 className="mt-8 text-xl font-semibold">Presigned upload</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    Open an upload URL to PUT a large object without credentials.
                </p>
                <form
                    method="get"
                    action={`/buckets/${bucket.name}/objects/presign-upload`}
                    target="_blank"
                    className="mt-3 flex flex-wrap items-end gap-3"
                >
                    <label className="text-sm">
                        <span className="block text-neutral-500">Key</span>
                        <input
                            type="text"
                            name="key"
                            required
                            className="mt-1 rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Expires (s)</span>
                        <input
                            type="number"
                            name="expires"
                            min={1}
                            max={604800}
                            defaultValue={900}
                            className="mt-1 w-28 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Content-Type (optional)</span>
                        <input
                            type="text"
                            name="content_type"
                            placeholder="image/png"
                            className="mt-1 rounded border px-3 py-2 font-mono"
                        />
                    </label>
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        Open upload URL
                    </button>
                </form>

                <h2 className="mt-8 text-xl font-semibold">Upload file</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    Binary files up to 25 MB go under the current prefix.
                </p>
                <input
                    type="file"
                    onChange={uploadFile}
                    className="mt-3 block text-sm"
                />
                {uploadState ? (
                    <p className="mt-2 text-sm text-neutral-600">{uploadState}</p>
                ) : null}
            </section>

            <AuditTimeline entries={audit} csvHref={`/buckets/${bucket.name}/activity.csv`} auditHref={`/audit?subject_id=${encodeURIComponent(bucket.name)}`} />
        </main>
    );
}
