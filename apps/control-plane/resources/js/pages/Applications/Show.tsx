import { Link } from '@inertiajs/react';

import AuditTimeline, { type AuditEntry } from '../../components/AuditTimeline';
import { Icon } from '../../components/icons';
import {
    Badge,
    EmptyState,
    Field,
    Input,
    Page,
    Panel,
    PanelHeader,
    Select,
    StatusBadge,
    Textarea,
} from '../../components/ui';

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
    const hasProviderForm =
        github_repositories.length > 0 ||
        gitlab_projects.length > 0 ||
        bitbucket_repositories.length > 0;

    return (
        <Page>
            <div className="ui-crumbs">
                <Link className="ui-link" href="/">
                    Applications
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">{application.slug}</span>
            </div>

            <div className="ui-page-header">
                <div className="ui-page-header-copy">
                    <div className="flex flex-wrap items-center gap-2">
                        <p className="ui-eyebrow">Application</p>
                        <Badge tone={application.runtime === 'laravel-rust' ? 'neutral' : 'accent'}>
                            {application.runtime === 'php-laravel'
                                ? 'PHP Laravel'
                                : application.runtime === 'laravel-go'
                                  ? 'Laravel Go'
                                  : 'Laravel Rust'}
                        </Badge>
                        <span className="inline-flex items-center gap-1.5 text-[11px] text-[var(--ink-muted)]">
                            <Icon name="branch" className="h-3.5 w-3.5 text-[var(--ink-faint)]" />
                            <span className="ui-mono">{application.branch}</span>
                        </span>
                        <span className="text-[11px] text-[var(--ink-muted)]">{application.region}</span>
                    </div>
                    <h1 className="ui-title">{application.name}</h1>
                    <p className="ui-subtitle">
                        <span className="ui-mono">{application.slug}</span>
                        {application.repository ? (
                            <>
                                {' · '}
                                <span className="ui-mono">{application.repository}</span>
                            </>
                        ) : (
                            ' · Repository not connected'
                        )}
                    </p>
                </div>
                <div className="ui-actions">
                    <Link
                        href={`/applications/${application.slug}/resources`}
                        className="ui-btn ui-btn-secondary"
                    >
                        <Icon name="server" />
                        Managed resources
                    </Link>
                    <a href={`/applications/${application.slug}/export`} className="ui-btn ui-btn-secondary">
                        <Icon name="download" />
                        Export manifest
                    </a>
                </div>
            </div>

            <div className="flex flex-col gap-5">
                <Panel>
                    <form method="post" action={`/applications/${application.slug}/settings`}>
                        <input type="hidden" name="_token" value={csrf_token} />
                        <PanelHeader
                            title="Application settings"
                            description="Source, build configuration, notifications, webhook signing, and alert thresholds."
                        />
                        <div className="ui-panel-body flex flex-col gap-7">
                            <section aria-labelledby="settings-source">
                                <h3 id="settings-source" className="ui-eyebrow mb-3">
                                    Source & build
                                </h3>
                                <div className="ui-form-grid">
                                    <Field label="Repository" hint="owner/name or clone URL">
                                        <Input
                                            name="repository"
                                            defaultValue={application.repository ?? ''}
                                            placeholder="github.com/acme/app"
                                        />
                                    </Field>
                                    <Field label="Branch">
                                        <Input
                                            name="branch"
                                            defaultValue={application.branch}
                                            className="ui-input-mono"
                                        />
                                    </Field>
                                    <Field label="Root directory" hint="Optional monorepo path">
                                        <Input
                                            name="root_directory"
                                            defaultValue={application.root_directory ?? ''}
                                            placeholder="apps/siren"
                                            className="ui-input-mono"
                                        />
                                    </Field>
                                    <Field label="Framework" hint="Optional override">
                                        <Input
                                            name="framework"
                                            defaultValue={application.framework ?? ''}
                                            placeholder="laravel-rust"
                                        />
                                    </Field>
                                    <Field label="Runtime">
                                        <Select name="runtime" defaultValue={application.runtime}>
                                            <option value="laravel-rust">laravel-rust</option>
                                            <option value="php-laravel">php-laravel</option>
                                            <option value="laravel-go">laravel-go</option>
                                        </Select>
                                    </Field>
                                    <Field label="Preview databases">
                                        <Select
                                            name="preview_database_branch"
                                            defaultValue={application.preview_database_branch ? 'true' : ''}
                                        >
                                            <option value="">Share the base environment&apos;s database</option>
                                            <option value="true">Branch a copy for each preview</option>
                                        </Select>
                                    </Field>
                                    <Field
                                        label="Remote BuildKit address"
                                        hint="Optional"
                                        className="ui-field-span"
                                    >
                                        <Input
                                            name="buildkit_addr"
                                            defaultValue={application.buildkit_addr ?? ''}
                                            placeholder="tcp://buildkit.example.com:1234"
                                            className="ui-input-mono"
                                        />
                                    </Field>
                                    <Field
                                        label="Build commands"
                                        hint="One per line"
                                        className="ui-field-span"
                                    >
                                        <Textarea
                                            name="build_commands"
                                            defaultValue={application.build_commands ?? ''}
                                            rows={3}
                                            placeholder="cargo build --release"
                                            className="ui-textarea-mono"
                                        />
                                    </Field>
                                </div>
                            </section>

                            <section aria-labelledby="settings-notifications" className="border-t border-white/8 pt-6">
                                <h3 id="settings-notifications" className="ui-eyebrow mb-3">
                                    Notifications
                                </h3>
                                <div className="ui-form-grid">
                                    <Field label="Deployment notifications URL">
                                        <Input
                                            name="notifications_url"
                                            defaultValue={application.notifications_url ?? ''}
                                            placeholder="https://hooks.example.com/deployments"
                                        />
                                    </Field>
                                    <Field label="Deployment notification email">
                                        <Input
                                            type="email"
                                            name="notifications_email"
                                            defaultValue={application.notifications_email ?? ''}
                                            placeholder="ops@example.com"
                                        />
                                    </Field>
                                    <Field label="Slack webhook URL" hint="Optional">
                                        <Input
                                            name="notifications_slack_url"
                                            defaultValue={application.notifications_slack_url ?? ''}
                                            placeholder="https://hooks.slack.com/services/..."
                                        />
                                    </Field>
                                    <Field label="Log drain URL" hint="Optional">
                                        <Input
                                            name="log_drain_url"
                                            defaultValue={application.log_drain_url ?? ''}
                                            placeholder="https://logs.example.com/ingest"
                                        />
                                    </Field>
                                    <Field
                                        label="Notification signing secret"
                                        hint={
                                            has_notifications_secret
                                                ? 'set; leave blank to keep'
                                                : 'optional HMAC-SHA256 key'
                                        }
                                        className="ui-field-span"
                                    >
                                        <Input
                                            type="password"
                                            name="notifications_secret"
                                            autoComplete="off"
                                            placeholder={
                                                has_notifications_secret
                                                    ? '••••••••'
                                                    : 'HMAC-SHA256 key'
                                            }
                                        />
                                    </Field>
                                    {has_notifications_secret ? (
                                        <label className="ui-checkbox-row ui-field-span">
                                            <input
                                                type="checkbox"
                                                name="clear_notifications_secret"
                                                value="true"
                                            />
                                            <span>Clear the signing secret</span>
                                        </label>
                                    ) : null}
                                    <Field
                                        label="Approval webhook URL"
                                        hint="Optional; defaults to the organization webhook"
                                        className="ui-field-span"
                                    >
                                        <Input
                                            name="approval_webhook_url"
                                            defaultValue={application.approval_webhook_url ?? ''}
                                            placeholder="https://hooks.example.com/approvals"
                                        />
                                    </Field>
                                    <Field
                                        label="Approval webhook signing secret"
                                        hint={
                                            has_approval_webhook_secret
                                                ? 'set; leave blank to keep'
                                                : 'optional; defaults to the organization secret'
                                        }
                                        className="ui-field-span"
                                    >
                                        <Input
                                            type="password"
                                            name="approval_webhook_secret"
                                            autoComplete="off"
                                            placeholder={
                                                has_approval_webhook_secret
                                                    ? '••••••••'
                                                    : 'HMAC-SHA256 key'
                                            }
                                        />
                                    </Field>
                                    {has_approval_webhook_secret ? (
                                        <label className="ui-checkbox-row ui-field-span">
                                            <input
                                                type="checkbox"
                                                name="clear_approval_webhook_secret"
                                                value="true"
                                            />
                                            <span>Clear the approval webhook signing secret</span>
                                        </label>
                                    ) : null}
                                </div>
                            </section>

                            <section aria-labelledby="settings-alerts" className="border-t border-white/8 pt-6">
                                <h3 id="settings-alerts" className="ui-eyebrow mb-3">
                                    Alert thresholds
                                </h3>
                                <div className="ui-form-grid">
                                    <Field label="Route 5xx alert threshold" hint="0 = environment default">
                                        <Input
                                            type="number"
                                            min={0}
                                            name="traffic_alert_5xx"
                                            defaultValue={application.traffic_alert_5xx ?? ''}
                                            placeholder="e.g. 1"
                                        />
                                    </Field>
                                    <Field label="Wake latency alert (ms)" hint="0 = environment default">
                                        <Input
                                            type="number"
                                            min={0}
                                            name="wake_alert_ms"
                                            defaultValue={application.wake_alert_ms ?? ''}
                                            placeholder="e.g. 15000"
                                        />
                                    </Field>
                                </div>
                            </section>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">
                                Changes apply to new deployments unless noted in the environment.
                            </span>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Save settings
                            </button>
                        </div>
                    </form>
                </Panel>

                {hasProviderForm && (
                    <Panel>
                        <PanelHeader
                            title="Repository provider"
                            description="Pick a connected repository from a provider to use for builds."
                        />
                        <div className="ui-panel-body flex flex-col gap-4">
                            {bitbucket_repositories.length > 0 && (
                                <form
                                    method="post"
                                    action={`/applications/${application.slug}/bitbucket-repository`}
                                    className="flex flex-wrap items-end gap-3"
                                >
                                    <input type="hidden" name="_token" value={csrf_token} />
                                    <Field
                                        label="Bitbucket repository"
                                        className="min-w-[240px] flex-1"
                                    >
                                        <Select
                                            name="repository"
                                            defaultValue={application.repository ?? ''}
                                            className="ui-input-mono"
                                        >
                                            {bitbucket_repositories.map((repository) => (
                                                <option key={repository.full_name} value={repository.full_name}>
                                                    {repository.full_name}
                                                </option>
                                            ))}
                                        </Select>
                                    </Field>
                                    <button type="submit" className="ui-btn ui-btn-secondary">
                                        Use repository
                                    </button>
                                </form>
                            )}
                            {gitlab_projects.length > 0 && (
                                <form
                                    method="post"
                                    action={`/applications/${application.slug}/gitlab-project`}
                                    className="flex flex-wrap items-end gap-3"
                                >
                                    <input type="hidden" name="_token" value={csrf_token} />
                                    <Field label="GitLab project" className="min-w-[240px] flex-1">
                                        <Select
                                            name="project"
                                            defaultValue={application.repository ?? ''}
                                            className="ui-input-mono"
                                        >
                                            {gitlab_projects.map((project) => (
                                                <option key={project.path_with_namespace} value={project.path_with_namespace}>
                                                    {project.path_with_namespace}
                                                </option>
                                            ))}
                                        </Select>
                                    </Field>
                                    <button type="submit" className="ui-btn ui-btn-secondary">
                                        Use project
                                    </button>
                                </form>
                            )}
                            {github_repositories.length > 0 && (
                                <form
                                    method="post"
                                    action={`/applications/${application.slug}/github-repository`}
                                    className="flex flex-wrap items-end gap-3"
                                >
                                    <input type="hidden" name="_token" value={csrf_token} />
                                    <Field label="GitHub repository" className="min-w-[240px] flex-1">
                                        <Select
                                            name="repository"
                                            defaultValue={application.repository ?? ''}
                                            className="ui-input-mono"
                                        >
                                            {github_repositories.map((repository) => (
                                                <option key={repository.full_name} value={repository.full_name}>
                                                    {repository.full_name}
                                                    {repository.private ? ' (private)' : ''}
                                                </option>
                                            ))}
                                        </Select>
                                    </Field>
                                    <button type="submit" className="ui-btn ui-btn-secondary">
                                        Use repository
                                    </button>
                                </form>
                            )}
                        </div>
                    </Panel>
                )}

                <Panel>
                    <PanelHeader
                        title="Access"
                        description="With no members, every organization member can use this application. Once you add members, only they (plus organization owners and admins) can reach it."
                    />
                    <div className="ui-panel-body">
                        {members.length === 0 ? (
                            <p className="text-xs text-[var(--ink-muted)]">
                                No explicit members; the whole organization has access.
                            </p>
                        ) : (
                            <div className="ui-list mb-4">
                                {members.map((member) => (
                                    <div key={member.id} className="ui-list-row">
                                        <div className="flex min-w-0 items-center gap-3">
                                            <span className="app-brand-mark !h-8 !w-8 !rounded-full !text-[11px]">
                                                {(member.user?.name ?? `U${member.user_id}`).slice(0, 2).toUpperCase()}
                                            </span>
                                            <div className="min-w-0">
                                                <p className="text-[13px] font-[530] text-[var(--ink)]">
                                                    {member.user?.name ?? `user ${member.user_id}`}
                                                </p>
                                                <p className="ui-mono text-[var(--ink-muted)]">
                                                    {member.user?.email ?? '—'}
                                                </p>
                                            </div>
                                            <Badge>{member.role}</Badge>
                                        </div>
                                        <form
                                            method="post"
                                            action={`/applications/${application.slug}/members/${member.id}/delete`}
                                        >
                                            <input type="hidden" name="_token" value={csrf_token} />
                                            <button type="submit" className="ui-btn ui-btn-danger ui-btn-sm">
                                                Remove
                                            </button>
                                        </form>
                                    </div>
                                ))}
                            </div>
                        )}
                        <form
                            method="post"
                            action={`/applications/${application.slug}/members`}
                            className="flex flex-wrap items-end gap-3 border-t border-white/8 pt-4"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <Field label="User" hint="Email or id" className="min-w-[220px] flex-1">
                                <Input type="text" name="user" placeholder="bob@example.test" />
                            </Field>
                            <Field label="Role" className="w-40">
                                <Select name="role" defaultValue="viewer">
                                    <option value="viewer">viewer</option>
                                    <option value="developer">developer</option>
                                    <option value="admin">admin</option>
                                </Select>
                            </Field>
                            <button type="submit" className="ui-btn ui-btn-secondary">
                                Save member
                            </button>
                        </form>
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Notification deliveries"
                        description="Outbound deployment and approval webhook attempts."
                        actions={
                            <Link
                                href={`/applications/${application.slug}/notifications`}
                                className="ui-btn ui-btn-secondary ui-btn-sm"
                            >
                                All deliveries
                                <Icon name="arrow-right" />
                            </Link>
                        }
                    />
                    <div className="ui-panel-body">
                        {deliveries.length === 0 ? (
                            <p className="text-xs text-[var(--ink-muted)]">No delivery attempts yet.</p>
                        ) : (
                            <div className="ui-table-wrap">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>Event</th>
                                            <th>Status</th>
                                            <th>Code</th>
                                            <th>Attempts</th>
                                            <th>Created</th>
                                            <th className="text-right">Retry</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {deliveries.map((delivery) => (
                                            <tr key={delivery.id}>
                                                <td className="ui-mono">{delivery.event}</td>
                                                <td>
                                                    <StatusBadge status={delivery.status} />
                                                </td>
                                                <td className="ui-mono">{delivery.response_code ?? '—'}</td>
                                                <td>{delivery.attempts}</td>
                                                <td className="ui-mono text-[var(--ink-muted)]">
                                                    {delivery.created_at}
                                                </td>
                                                <td className="text-right">
                                                    <form
                                                        method="post"
                                                        action={`/notification-deliveries/${delivery.id}/retry`}
                                                    >
                                                        <input type="hidden" name="_token" value={csrf_token} />
                                                        <button
                                                            type="submit"
                                                            disabled={!delivery.payload}
                                                            className="ui-btn ui-btn-secondary ui-btn-sm"
                                                        >
                                                            Retry
                                                        </button>
                                                    </form>
                                                </td>
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            </div>
                        )}
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Environments"
                        description="Each environment deploys from the application branch and can override configuration."
                        actions={
                            <Link
                                href={`/applications/${application.slug}/environments/export`}
                                className="ui-btn ui-btn-secondary ui-btn-sm"
                            >
                                <Icon name="download" />
                                Export CSV
                            </Link>
                        }
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        <form
                            method="post"
                            action={`/applications/${application.slug}/environments`}
                            className="flex flex-wrap items-end gap-3"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <Field label="Name" className="min-w-[150px] flex-1">
                                <Input type="text" name="name" placeholder="Staging" required />
                            </Field>
                            <Field label="Slug" className="min-w-[140px] flex-1">
                                <Input type="text" name="slug" placeholder="staging" required />
                            </Field>
                            <Field label="Branch" className="min-w-[140px] flex-1">
                                <Input type="text" name="branch" defaultValue={application.branch} required />
                            </Field>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Create environment
                            </button>
                        </form>

                        {environments.length === 0 ? (
                            <p className="text-xs text-[var(--ink-muted)]">No environments yet.</p>
                        ) : (
                            <div className="ui-list">
                                {environments.map((environment) => (
                                    <div key={environment.id} className="ui-list-row">
                                        <div className="flex min-w-0 items-center gap-3">
                                            <Badge tone={environment.status === 'stopped' ? 'neutral' : 'success'} dot>
                                                {environment.status}
                                            </Badge>
                                            <div className="min-w-0">
                                                <p className="text-[13px] font-[540] text-[var(--ink)]">
                                                    {environment.name}
                                                </p>
                                                <p className="mt-0.5 flex flex-wrap items-center gap-2 text-[11.5px] text-[var(--ink-muted)]">
                                                    <span className="ui-mono">{environment.slug}</span>
                                                    <span>·</span>
                                                    <span className="inline-flex items-center gap-1">
                                                        <Icon name="branch" className="h-3 w-3" />
                                                        <span className="ui-mono">{environment.branch}</span>
                                                    </span>
                                                    {pending[environment.slug] ? (
                                                        <>
                                                            <span>·</span>
                                                            <Badge tone="warning">
                                                                {pending[environment.slug]} staged
                                                            </Badge>
                                                        </>
                                                    ) : null}
                                                </p>
                                            </div>
                                        </div>
                                        <div className="flex flex-wrap items-center gap-2">
                                            <Link
                                                href={`/environments/${environment.slug}/deployments`}
                                                className="ui-btn ui-btn-secondary ui-btn-sm"
                                            >
                                                Deployments
                                            </Link>
                                            <Link
                                                href={`/environments/${environment.slug}`}
                                                className="ui-btn ui-btn-secondary ui-btn-sm"
                                            >
                                                Open
                                                <Icon name="arrow-right" />
                                            </Link>
                                        </div>
                                    </div>
                                ))}
                            </div>
                        )}
                    </div>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Previews"
                        description="Pull request environments with isolated hostnames and optional database branches."
                    />
                    <div className="ui-panel-body flex flex-col gap-4">
                        <form
                            method="post"
                            action={`/applications/${application.slug}/previews`}
                            className="flex flex-wrap items-end gap-3"
                        >
                            <input type="hidden" name="_token" value={csrf_token} />
                            <Field label="Pull request" className="w-32">
                                <Input type="number" name="pull_request" min="1" required placeholder="7" />
                            </Field>
                            <Field label="Branch" className="min-w-[180px] flex-1">
                                <Input type="text" name="branch" required placeholder="feature/login" className="ui-input-mono" />
                            </Field>
                            <label className="ui-checkbox-row pb-2">
                                <input type="checkbox" name="database_branch" value="true" />
                                <span>Database branch</span>
                            </label>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Create preview
                            </button>
                        </form>

                        {previews.length === 0 ? (
                            <p className="text-xs text-[var(--ink-muted)]">No previews yet.</p>
                        ) : (
                            <div className="ui-list">
                                {previews.map((preview) => (
                                    <div key={preview.id} className="ui-list-row">
                                        <div className="min-w-0">
                                            <div className="flex flex-wrap items-center gap-2">
                                                <Link
                                                    href={`/previews/${preview.id}`}
                                                    className="ui-link text-[13px] font-[540]"
                                                >
                                                    PR #{preview.pull_request}
                                                </Link>
                                                <StatusBadge status={preview.status} />
                                            </div>
                                            <p className="mt-1 flex flex-wrap items-center gap-2 text-[11.5px] text-[var(--ink-muted)]">
                                                <span className="ui-mono">{preview.branch}</span>
                                                <span>·</span>
                                                <span className="ui-mono">{preview.host}</span>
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
                                            <button type="submit" className="ui-btn ui-btn-danger ui-btn-sm">
                                                Delete
                                            </button>
                                        </form>
                                    </div>
                                ))}
                            </div>
                        )}
                    </div>
                </Panel>

                <div className="grid gap-5 md:grid-cols-2">
                    <Panel>
                        <PanelHeader
                            title="Alerts & tests"
                            description="Verify notification destinations before relying on them."
                        />
                        <div className="ui-panel-body flex flex-col gap-3">
                            <form method="post" action={`/applications/${application.slug}/notifications/test`}>
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="ui-btn ui-btn-secondary">
                                    Send test notification
                                </button>
                            </form>
                            <form method="post" action={`/applications/${application.slug}/route-alerts/test`}>
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="ui-btn ui-btn-secondary">
                                    Send test route alert
                                </button>
                            </form>
                        </div>
                    </Panel>

                    <Panel>
                        <PanelHeader title="Move application" description="Move this application to another organization." />
                        <form method="post" action={`/applications/${application.slug}/move`}>
                            <input type="hidden" name="_token" value={csrf_token} />
                            <div className="ui-panel-body">
                                <Field label="Move to organization">
                                    <Select name="organization">
                                        {organizations.map((organization) => (
                                            <option key={organization.id} value={organization.slug}>
                                                {organization.name}
                                            </option>
                                        ))}
                                    </Select>
                                </Field>
                            </div>
                            <div className="ui-panel-footer">
                                <span className="ui-help">Memberships and quotas follow the target organization.</span>
                                <button type="submit" className="ui-btn ui-btn-secondary">
                                    Move
                                </button>
                            </div>
                        </form>
                    </Panel>
                </div>

                <Panel style={{ borderColor: 'rgba(255,107,107,.22)' }}>
                    <PanelHeader
                        title="Danger zone"
                        description="Deleting an application removes its environments, resources, previews, and releases."
                    />
                    <form
                        method="post"
                        action={`/applications/${application.slug}/delete`}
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
                        <div className="ui-panel-footer">
                            <span className="ui-help">This cannot be undone.</span>
                            <button type="submit" className="ui-btn ui-btn-danger">
                                Delete application
                            </button>
                        </div>
                    </form>
                </Panel>
            </div>

            <AuditTimeline
                entries={activity}
                csvHref={`/applications/${application.slug}/activity.csv`}
                auditHref={`/audit?subject_id=${encodeURIComponent(application.slug)}`}
            />
        </Page>
    );
}
