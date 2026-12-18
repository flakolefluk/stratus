import { Icon } from '../../components/icons';
import { Field, Input, Page, PageHeader, Panel } from '../../components/ui';

export default function InvitationAccept({
    token,
    email,
    organization,
    csrf_token,
}: {
    token: string;
    email: string;
    organization: { name: string; slug: string };
    csrf_token: string;
}) {
    return (
        <Page narrow>
            <PageHeader
                eyebrow="Invitation"
                title={`Join ${organization.name}`}
                subtitle={
                    <>
                        You were invited as <span className="font-[560] text-[var(--ink)]">{email}</span>.
                        Choose a name and password to accept.
                    </>
                }
            />

            <Panel>
                <form method="post" action={`/invitations/${token}`}>
                    <input type="hidden" name="_token" value={csrf_token} />
                    <div className="ui-panel-body flex flex-col gap-4">
                        <Field label="Name">
                            <Input type="text" name="name" placeholder="Your name" />
                        </Field>
                        <Field label="Password" hint="Min 8 characters">
                            <Input
                                type="password"
                                name="password"
                                required
                                minLength={8}
                                autoComplete="new-password"
                            />
                        </Field>
                    </div>
                    <div className="ui-panel-footer">
                        <span className="ui-help">
                            Accepting joins <span className="ui-mono">{organization.slug}</span>.
                        </span>
                        <button type="submit" className="ui-btn ui-btn-primary">
                            <Icon name="check" />
                            Accept invitation
                        </button>
                    </div>
                </form>
            </Panel>
        </Page>
    );
}
