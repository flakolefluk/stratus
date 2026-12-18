import { Link } from '@inertiajs/react';

import {
    EmptyState,
    Field,
    Page,
    PageHeader,
    Panel,
    Select,
} from '../../components/ui';

type Environment = {
    id: number;
    name: string;
    slug: string;
};

type Entry = { key: string; value: string };
type Change = { key: string; left: string; right: string };

type SecretDiff = {
    only_left: string[];
    only_right: string[];
    same_count: number;
    differences: number;
};

type Diff = {
    environment: string;
    with: string;
    only_left: Entry[];
    only_right: Entry[];
    changed: Change[];
    same_count: number;
    differences: number;
    secrets?: SecretDiff;
};

export default function VariablesDiff({
    environment,
    environments,
    with: compared,
    other,
    diff,
}: {
    environment: Environment;
    environments: Environment[];
    with?: string | null;
    other?: Environment | null;
    diff?: Diff | null;
}) {
    return (
        <Page narrow>
            <div className="ui-crumbs">
                <Link className="ui-link" href={`/environments/${environment.slug}`}>
                    {environment.name}
                </Link>
                <span>/</span>
                <span className="text-[var(--ink-muted)]">Compare variables</span>
            </div>

            <PageHeader
                eyebrow="Environment"
                title="Compare variables"
                subtitle={`Non-secret variables in ${environment.name} compared with another environment.`}
            />

            <Panel className="mb-6">
                <form method="get" action={`/environments/${environment.slug}/variables/diff`}>
                    <div className="ui-panel-body">
                        <div className="flex flex-wrap items-end gap-3">
                            <Field label="Compare with" className="min-w-[260px] flex-1">
                                <Select name="with" defaultValue={compared ?? ''}>
                                    <option value="">Choose an environment</option>
                                    {environments.map((candidate) => (
                                        <option key={candidate.slug} value={candidate.slug}>
                                            {candidate.name} ({candidate.slug})
                                        </option>
                                    ))}
                                </Select>
                            </Field>
                            <button type="submit" className="ui-btn ui-btn-secondary">
                                Compare
                            </button>
                        </div>
                    </div>
                </form>
            </Panel>

            {diff && other ? (
                <div className="flex flex-col gap-5">
                    <p className="ui-help">
                        {diff.differences} difference{diff.differences === 1 ? '' : 's'},{' '}
                        {diff.same_count} identical value{diff.same_count === 1 ? '' : 's'}.
                    </p>

                    {diff.only_left.length > 0 && (
                        <section>
                            <h2 className="ui-section-title mb-3">
                                Only in {environment.name}
                            </h2>
                            <div className="ui-list">
                                {diff.only_left.map((entry) => (
                                    <div key={entry.key} className="ui-list-row">
                                        <span className="ui-mono break-all">
                                            {entry.key}={entry.value}
                                        </span>
                                    </div>
                                ))}
                            </div>
                        </section>
                    )}

                    {diff.only_right.length > 0 && (
                        <section>
                            <h2 className="ui-section-title mb-3">Only in {other.name}</h2>
                            <div className="ui-list">
                                {diff.only_right.map((entry) => (
                                    <div key={entry.key} className="ui-list-row">
                                        <span className="ui-mono break-all">
                                            {entry.key}={entry.value}
                                        </span>
                                    </div>
                                ))}
                            </div>
                        </section>
                    )}

                    {diff.changed.length > 0 && (
                        <section>
                            <h2 className="ui-section-title mb-3">Different values</h2>
                            <div className="ui-table-wrap">
                                <table className="ui-table">
                                    <thead>
                                        <tr>
                                            <th>Key</th>
                                            <th>{environment.name}</th>
                                            <th>{other.name}</th>
                                        </tr>
                                    </thead>
                                    <tbody>
                                        {diff.changed.map((change) => (
                                            <tr key={change.key}>
                                                <td className="ui-mono">{change.key}</td>
                                                <td className="ui-mono">{change.left}</td>
                                                <td className="ui-mono">{change.right}</td>
                                            </tr>
                                        ))}
                                    </tbody>
                                </table>
                            </div>
                        </section>
                    )}

                    {diff.differences === 0 && (
                        <EmptyState title="The environments have identical variables." />
                    )}

                    {diff.secrets && (
                        <section>
                            <h2 className="ui-section-title">Secret keys</h2>
                            <p className="ui-section-desc mb-3">
                                Names only; values are never compared or returned.
                            </p>
                            {diff.secrets.differences === 0 ? (
                                <EmptyState
                                    title={`The environments have the same ${diff.secrets.same_count} secret key${diff.secrets.same_count === 1 ? '' : 's'}.`}
                                />
                            ) : (
                                <div className="grid gap-4 md:grid-cols-2">
                                    <div>
                                        <h3 className="ui-section-title mb-2">
                                            Only in {environment.name}
                                        </h3>
                                        <div className="ui-list">
                                            {diff.secrets.only_left.map((key) => (
                                                <div key={key} className="ui-list-row">
                                                    <span className="ui-mono">{key}</span>
                                                </div>
                                            ))}
                                            {diff.secrets.only_left.length === 0 && (
                                                <div className="ui-list-row text-[var(--ink-muted)]">
                                                    None
                                                </div>
                                            )}
                                        </div>
                                    </div>
                                    <div>
                                        <h3 className="ui-section-title mb-2">
                                            Only in {other.name}
                                        </h3>
                                        <div className="ui-list">
                                            {diff.secrets.only_right.map((key) => (
                                                <div key={key} className="ui-list-row">
                                                    <span className="ui-mono">{key}</span>
                                                </div>
                                            ))}
                                            {diff.secrets.only_right.length === 0 && (
                                                <div className="ui-list-row text-[var(--ink-muted)]">
                                                    None
                                                </div>
                                            )}
                                        </div>
                                    </div>
                                </div>
                            )}
                        </section>
                    )}
                </div>
            ) : (
                <EmptyState title="Choose an environment to compare." />
            )}
        </Page>
    );
}
