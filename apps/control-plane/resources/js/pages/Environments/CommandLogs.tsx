import { Link } from '@inertiajs/react';

import { Page, PageHeader } from '../../components/ui';

export default function CommandLogs({
    environment,
    name,
    logs,
}: {
    environment: { slug: string; name: string };
    name: string;
    logs: string;
}) {
    return (
        <Page narrow>
            <div className="ui-crumbs">
                <Link className="ui-link" href={`/environments/${environment.slug}`}>
                    {environment.name}
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Command logs</span>
            </div>

            <PageHeader
                eyebrow="Environment"
                title="Command logs"
                subtitle={<span className="ui-mono">{name}</span>}
            />

            <pre className="mt-6 max-h-[70vh]">{logs || 'No output yet.'}</pre>
        </Page>
    );
}
