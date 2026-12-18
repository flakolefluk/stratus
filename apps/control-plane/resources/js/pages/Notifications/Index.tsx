import { Link } from '@inertiajs/react';

import {
    EmptyState,
    Field,
    Input,
    Page,
    PageHeader,
    Panel,
    PanelHeader,
    Select,
    StatusBadge,
} from '../../components/ui';

type Delivery = {
    id: number;
    application: string;
    event: string;
    status: string;
    url: string;
    attempts: number;
    response_code?: number | null;
    error?: string | null;
    created_at: string;
    payload?: string | null;
};

export default function NotificationsIndex({
    deliveries,
    total,
    limit,
    offset,
    status,
    application,
    event,
    days,
    applications,
    csrf_token,
}: {
    deliveries: Delivery[];
    total: number;
    limit: number;
    offset: number;
    status?: string | null;
    application?: string | null;
    event?: string | null;
    days?: number | null;
    applications: { slug: string; name: string }[];
    csrf_token: string;
}) {
    const pageUrl = (nextOffset: number) => {
        const params = new URLSearchParams();
        params.set('limit', String(limit));
        params.set('offset', String(Math.max(0, nextOffset)));
        if (status) params.set('status', status);
        if (application) params.set('application', application);
        if (event) params.set('event', event);
        if (days) params.set('days', String(days));
        return `/notifications?${params.toString()}`;
    };
    const end = Math.min(offset + deliveries.length, total);

    return (
        <Page>
            <div className="ui-crumbs">
                <Link className="ui-link" href="/">
                    Applications
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Notifications</span>
            </div>

            <PageHeader
                eyebrow="Observe"
                title="Notification deliveries"
                subtitle={
                    <>
                        Recent webhook deliveries across every application. {total} deliveries · showing{' '}
                        {total === 0 ? 0 : offset + 1}–{end}
                    </>
                }
            />

            <Panel className="mb-5">
                <div className="ui-panel-body">
                    <form
                        method="get"
                        action="/notifications"
                        className="flex flex-wrap items-end gap-3"
                    >
                        <Field label="Application" className="min-w-[180px] flex-1">
                            <Select name="application" defaultValue={application ?? ''}>
                                <option value="">All applications</option>
                                {applications.map((entry) => (
                                    <option key={entry.slug} value={entry.slug}>
                                        {entry.name}
                                    </option>
                                ))}
                            </Select>
                        </Field>
                        <Field label="Status" className="min-w-[140px] flex-1">
                            <Select name="status" defaultValue={status ?? ''}>
                                <option value="">Any</option>
                                <option value="delivered">Delivered</option>
                                <option value="failed">Failed</option>
                            </Select>
                        </Field>
                        <Field label="Event" className="min-w-[160px] flex-1">
                            <Input
                                type="text"
                                name="event"
                                defaultValue={event ?? ''}
                                placeholder="approval.*"
                                className="ui-input-mono"
                            />
                        </Field>
                        <Field label="Last N days" className="w-28">
                            <Input
                                type="number"
                                name="days"
                                min={0}
                                max={3650}
                                defaultValue={days ?? ''}
                            />
                        </Field>
                        <input type="hidden" name="limit" value={limit} />
                        <button type="submit" className="ui-btn ui-btn-secondary">
                            Filter
                        </button>
                        <Link className="ui-btn ui-btn-ghost" href="/notifications">
                            Clear
                        </Link>
                    </form>
                </div>
            </Panel>

            {deliveries.length === 0 ? (
                <EmptyState title="No deliveries match these filters." />
            ) : (
                <Panel>
                    <PanelHeader title="Deliveries" />
                    <div className="ui-panel-body">
                        <div className="ui-table-wrap">
                            <table className="ui-table">
                                <thead>
                                    <tr>
                                        <th>Application</th>
                                        <th>Event</th>
                                        <th>Status</th>
                                        <th>Code</th>
                                        <th>Attempts</th>
                                        <th>Created</th>
                                        <th className="text-right" />
                                    </tr>
                                </thead>
                                <tbody>
                                    {deliveries.map((delivery) => (
                                        <tr key={delivery.id}>
                                            <td className="whitespace-nowrap">
                                                <Link
                                                    className="ui-link"
                                                    href={`/applications/${delivery.application}/notifications`}
                                                >
                                                    {delivery.application}
                                                </Link>
                                            </td>
                                            <td className="ui-mono">
                                                {delivery.event}
                                                {delivery.error ? (
                                                    <span className="mt-1 block font-sans text-xs text-[var(--danger)]">
                                                        {delivery.error}
                                                    </span>
                                                ) : null}
                                            </td>
                                            <td className="whitespace-nowrap">
                                                <StatusBadge
                                                    status={delivery.status}
                                                    label={delivery.status}
                                                />
                                            </td>
                                            <td className="ui-mono">{delivery.response_code ?? '-'}</td>
                                            <td>{delivery.attempts}</td>
                                            <td className="ui-mono whitespace-nowrap text-[var(--ink-muted)]">
                                                {delivery.created_at}
                                            </td>
                                            <td className="whitespace-nowrap text-right">
                                                <form
                                                    method="post"
                                                    action={`/notification-deliveries/${delivery.id}/retry?return_to=notifications`}
                                                    className="inline-flex justify-end"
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
                    </div>
                </Panel>
            )}

            <div className="ui-actions mt-4">
                {offset > 0 ? (
                    <Link className="ui-btn ui-btn-secondary ui-btn-sm" href={pageUrl(offset - limit)}>
                        Previous
                    </Link>
                ) : null}
                {end < total ? (
                    <Link className="ui-btn ui-btn-secondary ui-btn-sm" href={pageUrl(offset + limit)}>
                        Next
                    </Link>
                ) : null}
            </div>
        </Page>
    );
}
