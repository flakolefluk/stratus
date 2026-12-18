import { Link } from '@inertiajs/react';

import { Icon } from '../../components/icons';
import {
    Alert,
    Badge,
    Field,
    Input,
    Page,
    PageHeader,
    Panel,
    PanelHeader,
    Select,
    Textarea,
} from '../../components/ui';

type Organization = { id: number; name: string; slug: string };

type Plan = {
    application: { slug: string; name: string; exists: boolean };
    environments: { slug: string; host: string; exists: boolean }[];
    skipped_previews?: string[];
    resources: Record<string, { old: string; name: string; exists: boolean }[]>;
    buckets: { old: string; name: string; exists: boolean; credentials: boolean }[];
    reverbs?: {
        environment: string;
        name: string;
        host: string | null;
        host_conflict: boolean;
        replicas: number;
        exists: boolean;
    }[];
    conflicts: string[];
    creatable: boolean;
};

export default function ApplicationImport({
    organizations,
    organization_id,
    plan,
    manifest,
    slug,
    name,
    prefix,
    csrf_token,
}: {
    organizations: Organization[];
    organization_id: number;
    plan: Plan | null;
    manifest: string;
    slug: string | null;
    name: string | null;
    prefix: string | null;
    csrf_token: string;
}) {
    return (
        <Page>
            <div className="ui-crumbs">
                <Link className="ui-link" href="/">
                    Applications
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Import</span>
            </div>

            <PageHeader
                eyebrow="Applications"
                title="Import application"
                subtitle="Paste an export manifest, preview the planned names and conflicts, then confirm."
            />

            <div className="flex flex-col gap-5">
                <Panel>
                    <PanelHeader
                        title="Manifest"
                        description="Choose an organization and paste the exported application manifest JSON."
                    />
                    <form method="post" action="/applications/import/preview">
                        <input type="hidden" name="_token" value={csrf_token} />
                        <div className="ui-panel-body">
                            <div className="ui-form-grid-3">
                                <Field label="Organization" className="ui-field-span">
                                    <Select
                                        name="organization_id"
                                        defaultValue={organization_id}
                                    >
                                        {organizations.map((organization) => (
                                            <option key={organization.id} value={organization.id}>
                                                {organization.name} ({organization.slug})
                                            </option>
                                        ))}
                                    </Select>
                                </Field>
                                <Field label="New slug (optional)">
                                    <Input
                                        type="text"
                                        name="slug"
                                        defaultValue={slug ?? ''}
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field label="Name (optional)">
                                    <Input
                                        type="text"
                                        name="name"
                                        defaultValue={name ?? ''}
                                    />
                                </Field>
                                <Field label="Environment prefix">
                                    <Input
                                        type="text"
                                        name="prefix"
                                        defaultValue={prefix ?? ''}
                                        placeholder="copy-"
                                        className="ui-input-mono"
                                    />
                                </Field>
                                <Field
                                    label="Manifest JSON"
                                    hint="Required"
                                    className="ui-field-span"
                                >
                                    <Textarea
                                        name="manifest"
                                        required
                                        rows={12}
                                        defaultValue={manifest}
                                        className="ui-textarea-mono"
                                    />
                                </Field>
                            </div>
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">Previewing does not create any resources.</span>
                            <button type="submit" className="ui-btn ui-btn-primary">
                                Preview import
                            </button>
                        </div>
                    </form>
                </Panel>

                {plan ? (
                    <Panel>
                        <PanelHeader title="Preview" />
                        <div className="ui-panel-body flex flex-col gap-4">
                            <Alert tone={plan.creatable ? 'success' : 'danger'}>
                                {plan.creatable
                                    ? `Creatable: ${plan.application.slug} · ${plan.environments.length} environment(s) · ${plan.reverbs?.length ?? 0} reverb(s)`
                                    : `Conflicts: ${plan.conflicts.join('; ')}`}
                            </Alert>

                            {plan.skipped_previews && plan.skipped_previews.length > 0 ? (
                                <p className="ui-help">
                                    Skipping ephemeral preview environments:{' '}
                                    {plan.skipped_previews.join(', ')}
                                </p>
                            ) : null}

                            {plan.environments.length > 0 ? (
                                <div className="ui-table-wrap">
                                    <table className="ui-table">
                                        <thead>
                                            <tr>
                                                <th>Environment</th>
                                                <th>Host</th>
                                                <th>Exists</th>
                                            </tr>
                                        </thead>
                                        <tbody>
                                            {plan.environments.map((environment) => (
                                                <tr key={environment.slug}>
                                                    <td className="ui-mono">
                                                        {environment.slug}
                                                    </td>
                                                    <td className="ui-mono">
                                                        {environment.host}
                                                    </td>
                                                    <td>
                                                        <Badge
                                                            tone={
                                                                environment.exists
                                                                    ? 'warning'
                                                                    : 'neutral'
                                                            }
                                                        >
                                                            {environment.exists ? 'yes' : 'no'}
                                                        </Badge>
                                                    </td>
                                                </tr>
                                            ))}
                                        </tbody>
                                    </table>
                                </div>
                            ) : null}

                            {plan.reverbs && plan.reverbs.length > 0 ? (
                                <div className="ui-table-wrap">
                                    <table className="ui-table">
                                        <thead>
                                            <tr>
                                                <th>Reverb</th>
                                                <th>Host</th>
                                                <th>Replicas</th>
                                                <th>Exists</th>
                                            </tr>
                                        </thead>
                                        <tbody>
                                            {plan.reverbs.map((reverb) => (
                                                <tr key={reverb.name}>
                                                    <td className="ui-mono">{reverb.name}</td>
                                                    <td className="ui-mono">
                                                        {reverb.host ?? 'auto'}
                                                        {reverb.host_conflict ? (
                                                            <Badge
                                                                tone="warning"
                                                                className="ml-2"
                                                            >
                                                                host in use → fallback
                                                            </Badge>
                                                        ) : null}
                                                    </td>
                                                    <td>{reverb.replicas}</td>
                                                    <td>
                                                        <Badge
                                                            tone={
                                                                reverb.exists
                                                                    ? 'warning'
                                                                    : 'neutral'
                                                            }
                                                        >
                                                            {reverb.exists ? 'yes' : 'no'}
                                                        </Badge>
                                                    </td>
                                                </tr>
                                            ))}
                                        </tbody>
                                    </table>
                                </div>
                            ) : null}
                        </div>
                        <div className="ui-panel-footer">
                            <span className="ui-help">
                                Download the plan for review or confirm to create the resources.
                            </span>
                            <div className="ui-actions">
                                <form
                                    method="post"
                                    action="/applications/import/preview/download"
                                >
                                    <input
                                        type="hidden"
                                        name="_token"
                                        value={csrf_token}
                                    />
                                    <input
                                        type="hidden"
                                        name="manifest"
                                        value={manifest}
                                    />
                                    <input
                                        type="hidden"
                                        name="organization_id"
                                        value={organization_id}
                                    />
                                    <input type="hidden" name="slug" value={slug ?? ''} />
                                    <input type="hidden" name="name" value={name ?? ''} />
                                    <input
                                        type="hidden"
                                        name="prefix"
                                        value={prefix ?? ''}
                                    />
                                    <button
                                        type="submit"
                                        className="ui-btn ui-btn-secondary"
                                    >
                                        <Icon name="download" />
                                        Download plan (JSON)
                                    </button>
                                </form>
                                <form method="post" action="/applications/import/execute">
                                    <input
                                        type="hidden"
                                        name="_token"
                                        value={csrf_token}
                                    />
                                    <input
                                        type="hidden"
                                        name="manifest"
                                        value={manifest}
                                    />
                                    <input
                                        type="hidden"
                                        name="organization_id"
                                        value={organization_id}
                                    />
                                    <input type="hidden" name="slug" value={slug ?? ''} />
                                    <input type="hidden" name="name" value={name ?? ''} />
                                    <input
                                        type="hidden"
                                        name="prefix"
                                        value={prefix ?? ''}
                                    />
                                    <input type="hidden" name="confirm" value="true" />
                                    <button
                                        type="submit"
                                        disabled={!plan.creatable}
                                        className="ui-btn ui-btn-primary"
                                    >
                                        Confirm import
                                    </button>
                                </form>
                            </div>
                        </div>
                    </Panel>
                ) : null}
            </div>
        </Page>
    );
}
