import { Link } from '@inertiajs/react';

import { Icon } from '../../components/icons';
import { Page, PageHeader, Panel } from '../../components/ui';

export default function InvitationInvalid() {
    return (
        <Page narrow>
            <PageHeader eyebrow="Invitation" title="Invitation unavailable" />
            <Panel>
                <div className="ui-panel-body flex flex-col gap-4">
                    <p className="text-[13px] text-[var(--ink-soft)]">
                        This invitation is invalid, expired, or has already been accepted. Ask an
                        organization admin for a new link.
                    </p>
                    <div className="ui-actions">
                        <Link href="/" className="ui-btn ui-btn-primary">
                            Go to Stratus
                            <Icon name="arrow-right" />
                        </Link>
                    </div>
                </div>
            </Panel>
        </Page>
    );
}
