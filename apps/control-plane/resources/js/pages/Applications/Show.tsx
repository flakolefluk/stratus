import AuditTimeline, { type AuditEntry } from '../../components/AuditTimeline';

type Application = {
    id: number;
    name: string;
    slug: string;
    region: string;
    runtime: string;
    branch: string;
    repository?: string | null;
    notifications_url?: string | null;
    approval_webhook_url?: string | null;
    notifications_slack_url?: string | null;
    log_drain_url?: string | null;
    traffic_alert_5xx?: number | null;
    wake_alert_ms?: number | null;
    notifications_email?: string | null;
    root_directory?: string | null;
    framework?: string | null;
    build_commands?: string | null;
    buildkit_addr?: string | null;
    preview_database_branch: boolean;
};

type BitbucketRepository = {
    full_name: string;
    default_branch?: string | null;
    private?: boolean;
};

type GitlabProject = {
    path_with_namespace: string;
    default_branch?: string | null;
    visibility?: string | null;
};

type GithubRepository = {
    full_name: string;
    default_branch?: string | null;
    private?: boolean;
    language?: string | null;
};

type Environment = {
    id: number;
    name: string;
    slug: string;
    branch: string;
    status: string;
};

type Preview = {
    id: number;
    pull_request: number;
    branch: string;
    host: string;
    status: string;
};

type ApplicationMember = {
    id: number;
    role: string;
    user_id: number;
    user: { name: string; email: string } | null;
};

type Delivery = {
    id: number;
    event: string;
    url: string;
    status: string;
    attempts: number;
    response_code: number | null;
    error: string | null;
    payload: string | null;
    created_at: string;
};

export default function ApplicationShow({
    application,
    environments,
    previews,
    organizations,
    members,
    deliveries,
    has_notifications_secret,
    has_approval_webhook_secret,
    activity,
    pending,
    github_repositories,
    gitlab_projects,
    bitbucket_repositories,
    csrf_token,
}: {
    application: Application;
    environments: Environment[];
    previews: Preview[];
    organizations: { id: number; name: string; slug: string }[];
    members: ApplicationMember[];
    deliveries: Delivery[];
    has_notifications_secret: boolean;
    has_approval_webhook_secret: boolean;
    activity: AuditEntry[];
    pending: Record<string, number>;
    github_repositories: GithubRepository[];
    gitlab_projects: GitlabProject[];
    bitbucket_repositories: BitbucketRepository[];
    csrf_token: string;
}) {
    return (
        <main className="mx-auto max-w-3xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>
            <h1 className="mt-4 text-3xl font-semibold">{application.name}</h1>
            <a
                className="mt-2 inline-block text-sm underline"
                href={`/applications/${application.slug}/resources`}
            >
                Managed resources
            </a>

            <dl className="mt-8 grid grid-cols-2 gap-4 text-sm">
                <dt className="text-neutral-500">Slug</dt>
                <dd>{application.slug}</dd>
                <dt className="text-neutral-500">Region</dt>
                <dd>{application.region}</dd>
                <dt className="text-neutral-500">Runtime</dt>
                <dd>{application.runtime}</dd>
                <dt className="text-neutral-500">Branch</dt>
                <dd>{application.branch}</dd>
                <dt className="text-neutral-500">Repository</dt>
                <dd>{application.repository ?? 'Not connected'}</dd>
            </dl>

            <p className="mt-4 text-sm">
                <a className="underline" href={`/applications/${application.slug}/export`}>
                    Export manifest
                </a>
                <span className="ml-2 text-neutral-500">
                    JSON with environments, domains, and resources; credential-like values redacted.
                </span>
            </p>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Access</h2>
                <p className="mt-1 text-sm text-neutral-500">
                    Optional access list. With no members, every organization member can use this
                    application. Once you add members, only they (plus organization owners and
                    admins) can reach it.
                </p>
                <ul className="mt-3 divide-y rounded border">
                    {members.map((member) => (
                        <li
                            key={member.id}
                            className="flex items-center justify-between gap-3 px-3 py-2 text-sm"
                        >
                            <span>
                                {member.user?.name ?? `user ${member.user_id}`}
                                <span className="ml-2 font-mono text-xs text-neutral-500">
                                    {member.user?.email}
                                </span>
                                <span className="ml-2 text-neutral-500">{member.role}</span>
                            </span>
                            <form
                                method="post"
                                action={`/applications/${application.slug}/members/${member.id}/delete`}
                            >
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="text-red-700 underline">
                                    Remove
                                </button>
                            </form>
                        </li>
                    ))}
                </ul>
                {members.length === 0 && (
                    <p className="mt-2 text-sm text-neutral-500">
                        No explicit members; the whole organization has access.
                    </p>
                )}
                <form
                    method="post"
                    action={`/applications/${application.slug}/members`}
                    className="mt-3 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">User (email or id)</span>
                        <input
                            type="text"
                            name="user"
                            placeholder="bob@example.test"
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Role</span>
                        <select name="role" className="mt-1 rounded border px-3 py-2">
                            <option value="viewer">viewer</option>
                            <option value="developer">developer</option>
                            <option value="admin">admin</option>
                        </select>
                    </label>
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        Save member
                    </button>
                </form>
            </section>

            <form
                method="post"
                action={`/applications/${application.slug}/settings`}
                className="mt-6 grid grid-cols-2 items-end gap-3"
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <label className="text-sm">
                    <span className="block text-neutral-500">Repository</span>
                    <input
                        name="repository"
                        defaultValue={application.repository ?? ''}
                        placeholder="github.com/acme/app"
                        className="mt-1 w-full rounded border px-3 py-2"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Branch</span>
                    <input
                        name="branch"
                        defaultValue={application.branch}
                        className="mt-1 w-full rounded border px-3 py-2 font-mono"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Root directory</span>
                    <input
                        name="root_directory"
                        defaultValue={application.root_directory ?? ''}
                        placeholder="apps/siren"
                        className="mt-1 w-full rounded border px-3 py-2 font-mono"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Framework</span>
                    <input
                        name="framework"
                        defaultValue={application.framework ?? ''}
                        placeholder="laravel-rust"
                        className="mt-1 w-full rounded border px-3 py-2"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Runtime</span>
                    <select
                        name="runtime"
                        defaultValue={application.runtime}
                        className="mt-1 w-full rounded border px-3 py-2 font-mono"
                    >
                        <option value="laravel-rust">laravel-rust</option>
                        <option value="php-laravel">php-laravel</option>
                    </select>
                </label>
                <label className="col-span-2 text-sm">
                    <span className="block text-neutral-500">Preview databases</span>
                    <select
                        name="preview_database_branch"
                        defaultValue={application.preview_database_branch ? 'true' : ''}
                        className="mt-1 w-full rounded border px-3 py-2"
                    >
                        <option value="">Share the base environment's database</option>
                        <option value="true">Branch a copy for each preview</option>
                    </select>
                </label>
                <label className="col-span-2 text-sm">
                    <span className="block text-neutral-500">Remote BuildKit address (optional)</span>
                    <input
                        name="buildkit_addr"
                        defaultValue={application.buildkit_addr ?? ''}
                        placeholder="tcp://buildkit.example.com:1234"
                        className="mt-1 w-full rounded border px-3 py-2 font-mono"
                    />
                </label>
                <label className="col-span-2 text-sm">
                    <span className="block text-neutral-500">Build commands (one per line)</span>
                    <textarea
                        name="build_commands"
                        defaultValue={application.build_commands ?? ''}
                        rows={3}
                        placeholder="cargo build --release"
                        className="mt-1 w-full rounded border px-3 py-2 font-mono"
                    />
                </label>
                <label className="col-span-2 text-sm">
                    <span className="block text-neutral-500">Deployment notifications URL</span>
                    <input
                        name="notifications_url"
                        defaultValue={application.notifications_url ?? ''}
                        placeholder="https://hooks.example.com/deployments"
                        className="mt-1 w-full rounded border px-3 py-2"
                    />
                </label>
                <label className="col-span-2 text-sm">
                    <span className="block text-neutral-500">
                        Slack webhook URL (optional)
                    </span>
                    <input
                        name="notifications_slack_url"
                        defaultValue={application.notifications_slack_url ?? ''}
                        placeholder="https://hooks.slack.com/services/..."
                        className="mt-1 w-full rounded border px-3 py-2"
                    />
                </label>
                <label className="col-span-2 text-sm">
                    <span className="block text-neutral-500">Log drain URL (optional)</span>
                    <input
                        name="log_drain_url"
                        defaultValue={application.log_drain_url ?? ''}
                        placeholder="https://logs.example.com/ingest"
                        className="mt-1 w-full rounded border px-3 py-2"
                    />
                </label>
                <label className="col-span-2 text-sm">
                    <span className="block text-neutral-500">
                        Notification signing secret
                        {has_notifications_secret ? ' (set; leave blank to keep)' : ' (optional)'}
                    </span>
                    <input
                        type="password"
                        name="notifications_secret"
                        autoComplete="off"
                        placeholder={has_notifications_secret ? '••••••••' : 'HMAC-SHA256 key'}
                        className="mt-1 w-full rounded border px-3 py-2"
                    />
                </label>
                {has_notifications_secret ? (
                    <label className="col-span-2 flex items-center gap-2 text-sm">
                        <input type="checkbox" name="clear_notifications_secret" value="true" />
                        <span className="text-neutral-500">Clear the signing secret</span>
                    </label>
                ) : null}
                <label className="col-span-2 text-sm">
                    <span className="block text-neutral-500">
                        Approval webhook URL (optional; defaults to the organization webhook)
                    </span>
                    <input
                        name="approval_webhook_url"
                        defaultValue={application.approval_webhook_url ?? ''}
                        placeholder="https://hooks.example.com/approvals"
                        className="mt-1 w-full rounded border px-3 py-2"
                    />
                </label>
                <label className="col-span-2 text-sm">
                    <span className="block text-neutral-500">
                        Approval webhook signing secret
                        {has_approval_webhook_secret ? ' (set; leave blank to keep)' : ' (optional; defaults to the organization secret)'}
                    </span>
                    <input
                        type="password"
                        name="approval_webhook_secret"
                        autoComplete="off"
                        placeholder={has_approval_webhook_secret ? '••••••••' : 'HMAC-SHA256 key'}
                        className="mt-1 w-full rounded border px-3 py-2"
                    />
                </label>
                {has_approval_webhook_secret ? (
                    <label className="col-span-2 flex items-center gap-2 text-sm">
                        <input type="checkbox" name="clear_approval_webhook_secret" value="true" />
                        <span className="text-neutral-500">Clear the approval webhook signing secret</span>
                    </label>
                ) : null}
                <label className="text-sm">
                    <span className="block text-neutral-500">Route 5xx alert threshold</span>
                    <input
                        type="number"
                        min={0}
                        name="traffic_alert_5xx"
                        defaultValue={application.traffic_alert_5xx ?? ''}
                        placeholder="e.g. 1 (0 = env default)"
                        className="mt-1 w-full rounded border px-3 py-2"
                    />
                </label>
                <label className="text-sm">
                    <span className="block text-neutral-500">Wake latency alert (ms)</span>
                    <input
                        type="number"
                        min={0}
                        name="wake_alert_ms"
                        defaultValue={application.wake_alert_ms ?? ''}
                        placeholder="e.g. 15000 (0 = env default)"
                        className="mt-1 w-full rounded border px-3 py-2"
                    />
                </label>
                <label className="col-span-2 text-sm">
                    <span className="block text-neutral-500">Deployment notification email</span>
                    <input
                        type="email"
                        name="notifications_email"
                        defaultValue={application.notifications_email ?? ''}
                        placeholder="ops@example.com"
                        className="mt-1 w-full rounded border px-3 py-2"
                    />
                </label>
                <button type="submit" className="col-span-2 w-fit rounded-lg border px-3 py-2 text-sm font-medium">
                    Save settings
                </button>
            </form>

            {bitbucket_repositories.length > 0 && (
                <form
                    method="post"
                    action={`/applications/${application.slug}/bitbucket-repository`}
                    className="mt-6 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Use a Bitbucket repository</span>
                        <select
                            name="repository"
                            defaultValue={application.repository ?? ''}
                            className="mt-1 w-96 rounded border px-3 py-2 font-mono"
                        >
                            {bitbucket_repositories.map((repository) => (
                                <option key={repository.full_name} value={repository.full_name}>
                                    {repository.full_name}
                                </option>
                            ))}
                        </select>
                    </label>
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        Use repository
                    </button>
                </form>
            )}

            {gitlab_projects.length > 0 && (
                <form
                    method="post"
                    action={`/applications/${application.slug}/gitlab-project`}
                    className="mt-6 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Use a GitLab project</span>
                        <select
                            name="project"
                            defaultValue={application.repository ?? ''}
                            className="mt-1 w-96 rounded border px-3 py-2 font-mono"
                        >
                            {gitlab_projects.map((project) => (
                                <option key={project.path_with_namespace} value={project.path_with_namespace}>
                                    {project.path_with_namespace}
                                </option>
                            ))}
                        </select>
                    </label>
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        Use project
                    </button>
                </form>
            )}

            {github_repositories.length > 0 && (
                <form
                    method="post"
                    action={`/applications/${application.slug}/github-repository`}
                    className="mt-6 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Use a GitHub repository</span>
                        <select
                            name="repository"
                            defaultValue={application.repository ?? ''}
                            className="mt-1 w-96 rounded border px-3 py-2 font-mono"
                        >
                            {github_repositories.map((repository) => (
                                <option key={repository.full_name} value={repository.full_name}>
                                    {repository.full_name}
                                    {repository.private ? ' (private)' : ''}
                                </option>
                            ))}
                        </select>
                    </label>
                    <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                        Use repository
                    </button>
                </form>
            )}

            <form
                method="post"
                action={`/applications/${application.slug}/notifications/test`}
                className="mt-3"
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <button type="submit" className="text-sm underline">
                    Send test notification
                </button>
            </form>

            <form
                method="post"
                action={`/applications/${application.slug}/route-alerts/test`}
                className="mt-2"
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <button type="submit" className="text-sm underline">
                    Send test route alert
                </button>
            </form>

            <form
                method="post"
                action={`/applications/${application.slug}/move`}
                className="mt-6 flex items-end gap-3"
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <label className="text-sm">
                    <span className="block text-neutral-500">Move to organization</span>
                    <select name="organization" className="mt-1 rounded border px-3 py-2">
                        {organizations.map((organization) => (
                            <option key={organization.id} value={organization.slug}>
                                {organization.name}
                            </option>
                        ))}
                    </select>
                </label>
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Move
                </button>
            </form>

            <form
                method="post"
                action={`/applications/${application.slug}/delete`}
                className="mt-6"
                onSubmit={(event) => {
                    if (
                        !window.confirm(
                            `Delete ${application.name} with its environments, resources, and previews?`,
                        )
                    ) {
                        event.preventDefault();
                    }
                }}
            >
                <input type="hidden" name="_token" value={csrf_token} />
                <button type="submit" className="text-xs underline text-red-700">
                    Delete application
                </button>
            </form>

            <section className="mt-10">
                <div className="flex items-baseline justify-between">
                    <h2 className="text-xl font-semibold">Notification deliveries</h2>
                    <a
                        className="text-sm underline"
                        href={`/applications/${application.slug}/notifications`}
                    >
                        All deliveries
                    </a>
                </div>
                {deliveries.length === 0 ? (
                    <p className="mt-2 text-sm text-neutral-500">No delivery attempts yet.</p>
                ) : (
                    <table className="mt-3 w-full text-left text-sm">
                        <thead className="text-neutral-500">
                            <tr>
                                <th className="py-2">Event</th>
                                <th>Status</th>
                                <th>Code</th>
                                <th>Attempts</th>
                                <th>Created</th>
                                <th />
                            </tr>
                        </thead>
                        <tbody>
                            {deliveries.map((delivery) => (
                                <tr key={delivery.id} className="border-b">
                                    <td className="py-2 font-mono text-xs">{delivery.event}</td>
                                    <td>{delivery.status}</td>
                                    <td>{delivery.response_code ?? '-'}</td>
                                    <td>{delivery.attempts}</td>
                                    <td className="font-mono text-xs">{delivery.created_at}</td>
                                    <td className="text-right">
                                        <form
                                            method="post"
                                            action={`/notification-deliveries/${delivery.id}/retry`}
                                        >
                                            <input type="hidden" name="_token" value={csrf_token} />
                                            <button
                                                type="submit"
                                                disabled={!delivery.payload}
                                                className="text-xs underline disabled:text-neutral-400"
                                            >
                                                Retry
                                            </button>
                                        </form>
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Environments</h2>
                <a
                    className="mt-1 inline-block text-sm underline"
                    href={`/applications/${application.slug}/environments/export`}
                >
                    Download environments CSV
                </a>
                <form
                    method="post"
                    action={`/applications/${application.slug}/environments`}
                    className="mt-3 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Name</span>
                        <input
                            type="text"
                            name="name"
                            placeholder="Staging"
                            required
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Slug</span>
                        <input
                            type="text"
                            name="slug"
                            placeholder="staging"
                            required
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Branch</span>
                        <input
                            type="text"
                            name="branch"
                            defaultValue={application.branch}
                            required
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <button
                        type="submit"
                        className="rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Create environment
                    </button>
                </form>
                {environments.length === 0 ? (
                    <p className="mt-2 text-sm text-neutral-500">None yet.</p>
                ) : (
                    <ul className="mt-2 divide-y rounded-lg border">
                        {environments.map((environment) => (
                            <li
                                key={environment.id}
                                className="flex items-center justify-between p-3 text-sm"
                            >
                                <div>
                                    <p className="font-medium">{environment.name}</p>
                                    <p className="text-neutral-500">
                                        {environment.slug} · {environment.branch} ·{' '}
                                        {environment.status}
                                        {pending[environment.slug]
                                            ? ` · ${pending[environment.slug]} staged`
                                            : ''}
                                    </p>
                                </div>
                                <a
                                    className="underline"
                                    href={`/environments/${environment.slug}`}
                                >
                                    Open
                                </a>
                            </li>
                        ))}
                    </ul>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Previews</h2>
                <form
                    method="post"
                    action={`/applications/${application.slug}/previews`}
                    className="mt-3 flex items-end gap-3"
                >
                    <input type="hidden" name="_token" value={csrf_token} />
                    <label className="text-sm">
                        <span className="block text-neutral-500">Pull request</span>
                        <input
                            type="number"
                            name="pull_request"
                            min="1"
                            required
                            className="mt-1 w-28 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="text-sm">
                        <span className="block text-neutral-500">Branch</span>
                        <input
                            type="text"
                            name="branch"
                            required
                            className="mt-1 rounded border px-3 py-2"
                        />
                    </label>
                    <label className="flex items-center gap-2 text-sm">
                        <input type="checkbox" name="database_branch" value="true" />
                        Database branch
                    </label>
                    <button
                        type="submit"
                        className="rounded-lg border px-3 py-2 text-sm font-medium"
                    >
                        Create preview
                    </button>
                </form>
                {previews.length === 0 ? (
                    <p className="mt-2 text-sm text-neutral-500">None yet.</p>
                ) : (
                    <ul className="mt-2 divide-y rounded-lg border">
                        {previews.map((preview) => (
                            <li
                                key={preview.id}
                                className="flex items-center justify-between p-3 text-sm"
                            >
                                <div>
                                    <p className="font-medium">
                                        <a className="underline" href={`/previews/${preview.id}`}>
                                            PR #{preview.pull_request}
                                        </a>
                                    </p>
                                    <p className="text-neutral-500">
                                        {preview.branch} · {preview.host} · {preview.status}
                                    </p>
                                </div>
                                <form
                                    method="post"
                                    action={`/previews/${preview.id}/delete`}
                                    onSubmit={(event) => {
                                        if (
                                            !window.confirm(
                                                `Delete preview for PR #${preview.pull_request}?`,
                                            )
                                        ) {
                                            event.preventDefault();
                                        }
                                    }}
                                >
                                    <input type="hidden" name="_token" value={csrf_token} />
                                    <button
                                        type="submit"
                                        className="text-xs underline"
                                    >
                                        Delete
                                    </button>
                                </form>
                            </li>
                        ))}
                    </ul>
                )}
            </section>
            <AuditTimeline
                entries={activity}
                csvHref={`/applications/${application.slug}/activity.csv`}
                auditHref={`/audit?subject_id=${encodeURIComponent(application.slug)}`}
            />
        </main>
    );
}
