import { Link } from '@inertiajs/react';

import { Icon } from '../../components/icons';
import {
    Alert,
    Field,
    Page,
    Panel,
    PanelHeader,
    StatusBadge,
    Textarea,
} from '../../components/ui';

type Approval = {
    id: number;
    kind: string;
    deployment_id: number | null;
    subject: string;
    digest: string;
    summary: string;
    status: string;
    requested_by: string;
    note: string | null;
    expires_at: string;
    decided_at: string | null;
    decided_by: string | null;
    decision_note: string | null;
};

type Deployment = {
    id: number;
    status: string;
    image: string | null;
    commit_sha: string;
};

export default function ApprovalShow({
    approval,
    environment,
    application,
    deployment,
    verified,
    signature,
    action_base,
    expired,
    csrf_token,
}: {
    approval: Approval;
    environment: string | null;
    application: string | null;
    deployment: Deployment | null;
    verified: boolean;
    signature: string;
    action_base: string;
    expired: boolean;
    csrf_token?: string;
}) {
    const pending = approval.status === 'pending' && !expired;
    const effectiveStatus = expired && approval.status === 'pending' ? 'expired' : approval.status;

    return (
        <Page narrow>
            <div className="ui-crumbs">
                <Link className="ui-link" href="/approvals">
                    Approvals
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">#{approval.id}</span>
            </div>

            <div className="ui-page-header">
                <div className="ui-page-header-copy">
                    <div className="flex flex-wrap items-center gap-2">
                        <p className="ui-eyebrow">Approval request</p>
                        <StatusBadge status={effectiveStatus} />
                        {verified && (
                            <span className="inline-flex items-center gap-1 text-[11px] text-[var(--success)]">
                                <Icon name="check" className="h-3.5 w-3.5" />
                                Signed link verified
                            </span>
                        )}
                    </div>
                    <h1 className="ui-title">Approval #{approval.id}</h1>
                    <p className="ui-subtitle">
                        {application ? `${application}/` : ''}
                        {environment ?? approval.subject} · requested by {approval.requested_by}
                    </p>
                </div>
            </div>

            {pending && (
                <Alert tone="warning" className="mb-5" title="Your decision is required">
                    This request expires {approval.expires_at}. Approval is bound to the artifact digest below —
                    a different build or action needs a new request.
                </Alert>
            )}

            <Panel className="mb-5">
                <PanelHeader title="Request details" description="Bound digest and decision context." />
                <div className="ui-panel-body">
                    <dl className="ui-kv">
                        <dt>Status</dt>
                        <dd>
                            <StatusBadge status={effectiveStatus} />
                        </dd>
                        <dt>Artifact</dt>
                        <dd>{approval.summary}</dd>
                        <dt>Digest</dt>
                        <dd className="ui-mono break-all text-[var(--ink-soft)]">{approval.digest}</dd>
                        <dt>Deployment</dt>
                        <dd>
                            {deployment ? (
                                <Link href={`/deployments/${deployment.id}`} className="ui-link">
                                    #{deployment.id} ({deployment.status})
                                </Link>
                            ) : (
                                <span className="text-[var(--ink-muted)]">—</span>
                            )}
                        </dd>
                        <dt>Expires</dt>
                        <dd className="ui-mono">{approval.expires_at}</dd>
                        {approval.note && (
                            <>
                                <dt>Note</dt>
                                <dd>{approval.note}</dd>
                            </>
                        )}
                        {approval.decided_at && (
                            <>
                                <dt>Decided</dt>
                                <dd>
                                    {approval.decided_at} by {approval.decided_by}
                                </dd>
                            </>
                        )}
                        {approval.decision_note && (
                            <>
                                <dt>Decision note</dt>
                                <dd>{approval.decision_note}</dd>
                            </>
                        )}
                    </dl>
                </div>
            </Panel>

            {pending ? (
                <div className="flex flex-col gap-4">
                    <Panel>
                        <PanelHeader
                            title="Decide"
                            description="Approve to let this continue, or reject to stop it."
                        />
                        <div className="ui-panel-body flex flex-wrap gap-2">
                            <form method="post" action={`${action_base}/approve`}>
                                <input type="hidden" name="_token" value={csrf_token ?? ''} />
                                <input type="hidden" name="signature" value={signature} />
                                <button type="submit" className="ui-btn ui-btn-primary">
                                    <Icon name="check" />
                                    Approve
                                </button>
                            </form>
                            <form method="post" action={`${action_base}/reject`}>
                                <input type="hidden" name="_token" value={csrf_token ?? ''} />
                                <input type="hidden" name="signature" value={signature} />
                                <button type="submit" className="ui-btn ui-btn-danger">
                                    Reject
                                </button>
                            </form>
                        </div>
                    </Panel>

                    <Panel>
                        <form method="post" action={`${action_base}/amend`}>
                            <input type="hidden" name="_token" value={csrf_token ?? ''} />
                            <input type="hidden" name="signature" value={signature} />
                            <PanelHeader
                                title="Request changes"
                                description="Amend keeps the requester moving: tell them what should change before this ships."
                            />
                            <div className="ui-panel-body">
                                <Field label="Changes requested" hint="Required">
                                    <Textarea
                                        name="note"
                                        required
                                        rows={3}
                                        placeholder="What should change before this ships?"
                                    />
                                </Field>
                            </div>
                            <div className="ui-panel-footer">
                                <span className="ui-help">The requester can update and ask again.</span>
                                <button type="submit" className="ui-btn ui-btn-secondary">
                                    Amend
                                </button>
                            </div>
                        </form>
                    </Panel>

                    <Panel>
                        <form method="post" action={`${action_base}/ask`}>
                            <input type="hidden" name="_token" value={csrf_token ?? ''} />
                            <input type="hidden" name="signature" value={signature} />
                            <PanelHeader
                                title="Ask a question"
                                description="Keeps the approval pending while you clarify details with the requester."
                            />
                            <div className="ui-panel-body">
                                <Field label="Question" hint="Required">
                                    <Textarea
                                        name="note"
                                        required
                                        rows={2}
                                        placeholder="Ask about this release or action…"
                                    />
                                </Field>
                            </div>
                            <div className="ui-panel-footer">
                                <span className="ui-help">Status stays pending.</span>
                                <button type="submit" className="ui-btn ui-btn-secondary">
                                    Ask
                                </button>
                            </div>
                        </form>
                    </Panel>
                </div>
            ) : (
                <Alert
                    tone={effectiveStatus === 'rejected' || effectiveStatus === 'expired' ? 'danger' : 'success'}
                >
                    This approval is {effectiveStatus}.
                </Alert>
            )}
        </Page>
    );
}
