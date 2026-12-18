import { Link } from '@inertiajs/react';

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
} from '../../components/ui';

type Checkpoint = {
    id: number;
    up_to_id: number;
    row_count: number;
    digest: string;
    created_at: string;
    age_seconds: number;
};

type Verify = {
    ok: boolean;
    reason?: string | null;
    expected_rows?: number | null;
    actual_rows?: number | null;
    uncheckpointed: number;
    expected_digest?: string | null;
    actual_digest?: string | null;
};

type Event = {
    id: number;
    action: string;
    actor: string;
    subject_type: string;
    subject_id: string;
    created_at: string;
};

export default function AuditIndex({
    events,
    action,
    actor,
    subject_type,
    subject_id,
    days,
    before_id,
    next_before,
    checkpoint,
    verify,
    csrf_token,
}: {
    events: Event[];
    action: string;
    actor: string;
    subject_type: string;
    subject_id: string;
    days: number;
    before_id: number | null;
    next_before: number | null;
    checkpoint: Checkpoint | null;
    verify: Verify | null;
    csrf_token: string;
}) {
    return (
        <Page>
            <div className="ui-crumbs">
                <Link className="ui-link" href="/">
                    Applications
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Audit log</span>
            </div>

            <PageHeader
                eyebrow="Governance"
                title="Audit log"
                subtitle={
                    before_id ? 'Older events, newest first.' : 'The 200 most recent events, newest first.'
                }
            />

            <Panel className="mt-6">
                <PanelHeader
                    title="Integrity checkpoint"
                    description={
                        checkpoint ? (
                            <>
                                #{checkpoint.id} covers rows up to {checkpoint.up_to_id} ({checkpoint.row_count}{' '}
                                rows), created {checkpoint.created_at} ({checkpoint.age_seconds}s ago).
                            </>
                        ) : (
                            'No checkpoint has been created yet.'
                        )
                    }
                    actions={
                        <>
                            <form method="post" action="/audit/checkpoint">
                                <input type="hidden" name="_token" value={csrf_token} />
                                <button type="submit" className="ui-btn ui-btn-secondary">
                                    Create checkpoint
                                </button>
                            </form>
                            <Link href="/audit?verify=1" className="ui-btn ui-btn-secondary">
                                Verify newest
                            </Link>
                        </>
                    }
                />
                {verify ? (
                    <div className="ui-panel-body">
                        <Alert tone={verify.ok ? 'success' : 'warning'}>
                            {verify.ok
                                ? `Verified ${verify.actual_rows ?? 0} rows; ${verify.uncheckpointed} uncheckpointed.`
                                : `Verification failed: ${verify.reason ?? 'digest or row count mismatch'} (expected ${verify.expected_rows ?? '?'} rows, found ${verify.actual_rows ?? '?'}).`}
                        </Alert>
                    </div>
                ) : null}
            </Panel>

            <Panel className="mt-6">
                <form method="get" action="/audit">
                    <div className="ui-panel-body">
                        <div className="ui-form-grid-3">
                            <Field label="Action">
                                <Input
                                    type="text"
                                    name="action"
                                    defaultValue={action}
                                    placeholder="deployment.succeeded or deployment.*"
                                />
                            </Field>
                            <Field label="Actor">
                                <Input
                                    type="text"
                                    name="actor"
                                    defaultValue={actor}
                                    placeholder="system:*"
                                />
                            </Field>
                            <Field label="Client IP">
                                <Input name="ip" placeholder="203.0.113.7" className="ui-input-mono" />
                            </Field>
                            <Field label="User agent">
                                <Input name="user_agent" placeholder="curl/8" className="ui-input-mono" />
                            </Field>
                            <Field label="Client">
                                <Input name="client" placeholder="stratus-mcp/*" className="ui-input-mono" />
                            </Field>
                            <Field label="Subject type">
                                <Input
                                    type="text"
                                    name="subject_type"
                                    defaultValue={subject_type}
                                    placeholder="environment or domain*"
                                />
                            </Field>
                            <Field label="Subject id">
                                <Input
                                    type="text"
                                    name="subject_id"
                                    defaultValue={subject_id}
                                    placeholder="staging or siren*"
                                />
                            </Field>
                            <Field label="Days">
                                <Input
                                    type="number"
                                    name="days"
                                    min={1}
                                    max={3650}
                                    defaultValue={days || ''}
                                />
                            </Field>
                        </div>
                        <div className="ui-actions mt-4">
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Filter
                            </button>
                            <a
                                className="ui-btn ui-btn-secondary"
                                href={`/api/audit-logs/export?limit=5000${action ? `&action=${encodeURIComponent(action)}` : ''}${actor ? `&actor=${encodeURIComponent(actor)}` : ''}${subject_type ? `&subject_type=${encodeURIComponent(subject_type)}` : ''}${subject_id ? `&subject_id=${encodeURIComponent(subject_id)}` : ''}${days ? `&days=${days}` : ''}`}
                            >
                                <Icon name="download" />
                                Download CSV
                            </a>
                        </div>
                    </div>
                </form>
            </Panel>

            {events.length === 0 ? (
                <div className="mt-6">
                    <EmptyState title="No events match." />
                </div>
            ) : (
                <>
                    <div className="ui-actions mt-4">
                        {before_id ? (
                            <Link
                                className="ui-btn ui-btn-secondary ui-btn-sm"
                                href={`/audit?action=${encodeURIComponent(action)}&actor=${encodeURIComponent(actor)}&subject_type=${encodeURIComponent(subject_type)}&subject_id=${encodeURIComponent(subject_id)}${days ? `&days=${days}` : ''}`}
                            >
                                Back to newest
                            </Link>
                        ) : null}
                        {next_before ? (
                            <Link
                                className="ui-btn ui-btn-secondary ui-btn-sm"
                                href={`/audit?action=${encodeURIComponent(action)}&actor=${encodeURIComponent(actor)}&subject_type=${encodeURIComponent(subject_type)}&subject_id=${encodeURIComponent(subject_id)}${days ? `&days=${days}` : ''}&before_id=${next_before}`}
                            >
                                Older events
                            </Link>
                        ) : null}
                    </div>

                    <div className="ui-table-wrap mt-4">
                        <table className="ui-table">
                            <thead>
                                <tr>
                                    <th>When</th>
                                    <th>Action</th>
                                    <th>Actor</th>
                                    <th>Subject</th>
                                </tr>
                            </thead>
                            <tbody>
                                {events.map((event) => (
                                    <tr key={event.id}>
                                        <td className="ui-mono whitespace-nowrap text-[var(--ink-muted)]">
                                            {event.created_at}
                                        </td>
                                        <td className="ui-mono text-[var(--ink)]">{event.action}</td>
                                        <td>{event.actor}</td>
                                        <td className="ui-mono text-xs">
                                            {event.subject_type}/{event.subject_id}
                                        </td>
                                    </tr>
                                ))}
                            </tbody>
                        </table>
                    </div>
                </>
            )}
        </Page>
    );
}
