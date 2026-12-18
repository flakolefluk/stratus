import { Link } from '@inertiajs/react';

import { Icon } from '../../components/icons';
import {
    Avatar,
    Badge,
    EmptyState,
    Field,
    Input,
    Page,
    PageHeader,
    Panel,
    PanelHeader,
} from '../../components/ui';

type User = {
    id: number;
    name: string;
    email: string;
    has_password: boolean;
    sso: boolean;
    two_factor: boolean;
};

export default function UsersIndex({
    users,
    csrf_token,
}: {
    users: User[];
    csrf_token: string;
}) {
    return (
        <Page narrow>
            <PageHeader
                eyebrow="Access"
                title="Users"
                subtitle="Dashboard users can log in with email and password and are added to organizations from the organization page."
                actions={
                    <Link href="/users/export" className="ui-btn ui-btn-secondary">
                        <Icon name="download" />
                        Export CSV
                    </Link>
                }
            />

            <section aria-labelledby="users-list-heading" className="mb-8">
                <div className="mb-3">
                    <h2 id="users-list-heading" className="ui-section-title">
                        Dashboard users
                    </h2>
                    <p className="ui-section-desc">
                        {users.length === 0
                            ? 'No dashboard users yet.'
                            : `${users.length} user${users.length === 1 ? '' : 's'} on this control plane.`}
                    </p>
                </div>

                {users.length === 0 ? (
                    <EmptyState
                        title="No users yet"
                        description="Create a dashboard user below, or let people join through invitations and SSO."
                    />
                ) : (
                    <div className="ui-list">
                        {users.map((user) => (
                            <div key={user.id} className="ui-list-row ui-list-row-start">
                                <div className="flex min-w-0 flex-1 items-start gap-3">
                                    <Avatar label={user.name || user.email} />
                                    <div className="min-w-0">
                                        <p className="text-[13px] font-[560] text-[var(--ink)]">{user.name}</p>
                                        <p className="ui-mono mt-0.5 text-[var(--ink-muted)]">{user.email}</p>
                                        <div className="mt-2 flex flex-wrap items-center gap-2">
                                            <Badge tone={user.sso ? 'accent' : user.has_password ? 'success' : 'warning'} dot>
                                                {user.sso
                                                    ? 'SSO'
                                                    : user.has_password
                                                      ? 'password set'
                                                      : 'no dashboard password'}
                                            </Badge>
                                            <Badge tone={user.two_factor ? 'success' : 'neutral'}>
                                                {user.two_factor ? '2FA on' : '2FA off'}
                                            </Badge>
                                        </div>
                                    </div>
                                </div>

                                <div className="flex flex-none flex-wrap items-center gap-2">
                                    <form
                                        method="post"
                                        action={`/users/${user.id}/password`}
                                        className="flex items-center gap-2"
                                    >
                                        <input type="hidden" name="_token" value={csrf_token} />
                                        <input
                                            type="password"
                                            name="password"
                                            placeholder="New password"
                                            minLength={8}
                                            aria-label={`New password for ${user.email}`}
                                            className="ui-input"
                                            style={{
                                                width: 156,
                                                height: 30,
                                                minHeight: 30,
                                                padding: '0 10px',
                                                fontSize: 12,
                                            }}
                                        />
                                        <button type="submit" className="ui-btn ui-btn-secondary ui-btn-sm">
                                            Set password
                                        </button>
                                    </form>
                                    <form
                                        method="post"
                                        action={`/users/${user.id}/delete`}
                                        onSubmit={(event) => {
                                            if (!window.confirm(`Delete ${user.email}?`)) {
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
                            </div>
                        ))}
                    </div>
                )}
            </section>

            <section id="create-user" aria-labelledby="create-user-heading">
                <Panel>
                    <PanelHeader
                        title="Create user"
                        description="Add a dashboard user directly. Leave password blank to send or set credentials later."
                    />
                    <form method="post" action="/users">
                        <input type="hidden" name="_token" value={csrf_token} />
                        <div className="ui-panel-body">
                            <div className="ui-form-grid-3">
                                <Field label="Name" hint="Required">
                                    <Input name="name" required placeholder="Alex Rivera" />
                                </Field>
                                <Field label="Email" hint="Required">
                                    <Input type="email" name="email" required placeholder="alex@example.com" />
                                </Field>
                                <Field label="Password" hint="Optional; min 8 characters">
                                    <Input
                                        type="password"
                                        name="password"
                                        minLength={8}
                                        placeholder="••••••••"
                                        autoComplete="new-password"
                                    />
                                </Field>
                            </div>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">
                                Organization roles and access lists are managed from the organization page.
                            </span>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                <Icon name="plus" />
                                Create user
                            </button>
                        </div>
                    </form>
                </Panel>
            </section>
        </Page>
    );
}
