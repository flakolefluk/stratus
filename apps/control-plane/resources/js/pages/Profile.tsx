import { Link } from '@inertiajs/react';

import AuditTimeline, { type AuditEntry } from '../components/AuditTimeline';
import {
    Field,
    Input,
    Page,
    PageHeader,
    Panel,
    PanelHeader,
} from '../components/ui';

type User = {
    id: number;
    name: string;
    email: string;
    two_factor_enabled: boolean;
};

export default function Profile({
    user,
    activity,
    csrf_token,
}: {
    user: User;
    activity: AuditEntry[];
    csrf_token: string;
}) {
    return (
        <Page narrow>
            <div className="ui-crumbs">
                <Link className="ui-link" href="/">
                    Applications
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Profile</span>
            </div>

            <PageHeader
                eyebrow="Account"
                title="Profile"
                subtitle={
                    <>
                        {user.name} · {user.email}
                    </>
                }
            />

            <div className="flex flex-col gap-5">
                <Panel>
                    <PanelHeader
                        title="Two-step verification"
                        description={
                            user.two_factor_enabled
                                ? 'On. After your password, Stratus emails a six-digit code that expires in 10 minutes.'
                                : 'Off. Turn it on to require a six-digit code emailed after your password.'
                        }
                    />
                    <form method="post" action="/profile/two-factor">
                        <input type="hidden" name="_token" value={csrf_token} />
                        <input
                            type="hidden"
                            name="enabled"
                            value={user.two_factor_enabled ? 'false' : 'true'}
                        />
                        <div className="ui-panel-footer">
                            <span className="ui-help">
                                {user.two_factor_enabled
                                    ? 'Turning this off removes the emailed code requirement.'
                                    : 'Turning this on adds an emailed code after your password.'}
                            </span>
                            <button type="submit" className="ui-btn ui-btn-secondary">
                                {user.two_factor_enabled ? 'Turn off' : 'Turn on'}
                            </button>
                        </div>
                    </form>
                </Panel>

                <Panel>
                    <PanelHeader title="Change password" />
                    <form method="post" action="/profile/password">
                        <input type="hidden" name="_token" value={csrf_token} />
                        <div className="ui-panel-body">
                            <div className="ui-form-grid">
                                <Field label="Current password">
                                    <Input
                                        type="password"
                                        name="current_password"
                                        required
                                        autoComplete="current-password"
                                    />
                                </Field>
                                <Field label="New password">
                                    <Input
                                        type="password"
                                        name="password"
                                        required
                                        minLength={8}
                                        autoComplete="new-password"
                                    />
                                </Field>
                                <Field label="Confirm new password">
                                    <Input
                                        type="password"
                                        name="password_confirmation"
                                        required
                                        minLength={8}
                                        autoComplete="new-password"
                                    />
                                </Field>
                            </div>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">Passwords must be at least 8 characters.</span>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Update password
                            </button>
                        </div>
                    </form>
                </Panel>

                <Panel>
                    <PanelHeader
                        title="Sessions"
                        description="Signing out everywhere invalidates every browser session for this account, including this one."
                    />
                    <form method="post" action="/profile/sign-out-everywhere">
                        <input type="hidden" name="_token" value={csrf_token} />
                        <div className="ui-panel-body">
                            <button type="submit" className="ui-btn ui-btn-danger">
                                Sign out everywhere
                            </button>
                        </div>
                    </form>
                </Panel>
            </div>

            <AuditTimeline
                entries={activity}
                csvHref="/profile/activity.csv"
                showSubject
            />
        </Page>
    );
}
