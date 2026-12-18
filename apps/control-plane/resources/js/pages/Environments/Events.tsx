import { Link } from '@inertiajs/react';

import { Icon } from '../../components/icons';
import {
    Badge,
    EmptyState,
    Page,
    PageHeader,
} from '../../components/ui';

type Environment = { name: string; slug: string };
type Event = {
    name: string | null;
    type: string | null;
    reason: string | null;
    message: string | null;
    count: number | null;
    involved_kind: string | null;
    involved_name: string | null;
    first_seen: string | null;
    last_seen: string | null;
};

export default function EnvironmentEvents({
    environment,
    events,
    limit,
}: {
    environment: Environment;
    events: Event[];
    limit: number;
}) {
    return (
        <Page>
            <div className="ui-crumbs">
                <Link className="ui-link" href={`/environments/${environment.slug}`}>
                    {environment.name}
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Events</span>
            </div>

            <PageHeader
                eyebrow="Environment"
                title={`${environment.name} events`}
                subtitle="Kubernetes events involving the environment, its Deployments, and pods."
                actions={
                    <a
                        className="ui-btn ui-btn-secondary"
                        href={`/environments/${environment.slug}/events/export?limit=${limit}`}
                    >
                        <Icon name="download" />
                        Download events CSV
                    </a>
                }
            />

            {events.length === 0 ? (
                <EmptyState
                    title={`No events in the last ${limit} (they expire after about an hour).`}
                />
            ) : (
                <div className="ui-table-wrap">
                    <table className="ui-table">
                        <thead>
                            <tr>
                                <th>Last seen</th>
                                <th>Type</th>
                                <th>Reason</th>
                                <th>Object</th>
                                <th>Message</th>
                            </tr>
                        </thead>
                        <tbody>
                            {events.map((event) => (
                                <tr key={event.name ?? `${event.reason}-${event.last_seen}`}>
                                    <td className="ui-mono whitespace-nowrap text-[var(--ink-muted)]">
                                        {event.last_seen ?? '—'}
                                    </td>
                                    <td>
                                        <Badge tone={event.type === 'Warning' ? 'warning' : 'neutral'}>
                                            {event.type ?? '—'}
                                        </Badge>
                                    </td>
                                    <td className="font-medium text-[var(--ink)]">
                                        {event.reason ?? '—'}
                                    </td>
                                    <td className="ui-mono">
                                        {event.involved_kind}/{event.involved_name}
                                    </td>
                                    <td className="text-[var(--ink-soft)]">
                                        {event.message ?? ''}
                                        {event.count && event.count > 1
                                            ? ` ×${event.count}`
                                            : ''}
                                    </td>
                                </tr>
                            ))}
                        </tbody>
                    </table>
                </div>
            )}
        </Page>
    );
}
