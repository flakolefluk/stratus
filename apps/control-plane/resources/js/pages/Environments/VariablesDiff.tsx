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
        <main className="mx-auto max-w-4xl p-8">
            <a className="text-sm underline" href={`/environments/${environment.slug}`}>
                {environment.name}
            </a>
            <h1 className="mt-4 text-3xl font-semibold">Compare variables</h1>
            <p className="mt-1 text-sm text-neutral-500">
                Non-secret variables in {environment.name} compared with another environment.
            </p>

            <form method="get" action={`/environments/${environment.slug}/variables/diff`} className="mt-4 flex items-end gap-3">
                <label className="text-sm">
                    <span className="block text-neutral-500">Compare with</span>
                    <select name="with" defaultValue={compared ?? ''} className="mt-1 rounded border px-3 py-2">
                        <option value="">Choose an environment</option>
                        {environments.map((candidate) => (
                            <option key={candidate.slug} value={candidate.slug}>
                                {candidate.name} ({candidate.slug})
                            </option>
                        ))}
                    </select>
                </label>
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Compare
                </button>
            </form>

            {diff && other ? (
                <>
                    <p className="mt-6 text-sm text-neutral-500">
                        {diff.differences} difference{diff.differences === 1 ? '' : 's'}, {diff.same_count} identical
                        value{diff.same_count === 1 ? '' : 's'}.
                    </p>

                    {diff.only_left.length > 0 && (
                        <>
                            <h2 className="mt-6 text-lg font-semibold">Only in {environment.name}</h2>
                            <ul className="mt-2 space-y-1 text-sm">
                                {diff.only_left.map((entry) => (
                                    <li key={entry.key} className="rounded border px-3 py-2 font-mono text-xs">
                                        {entry.key}={entry.value}
                                    </li>
                                ))}
                            </ul>
                        </>
                    )}

                    {diff.only_right.length > 0 && (
                        <>
                            <h2 className="mt-6 text-lg font-semibold">Only in {other.name}</h2>
                            <ul className="mt-2 space-y-1 text-sm">
                                {diff.only_right.map((entry) => (
                                    <li key={entry.key} className="rounded border px-3 py-2 font-mono text-xs">
                                        {entry.key}={entry.value}
                                    </li>
                                ))}
                            </ul>
                        </>
                    )}

                    {diff.changed.length > 0 && (
                        <>
                            <h2 className="mt-6 text-lg font-semibold">Different values</h2>
                            <table className="mt-2 w-full text-left text-sm">
                                <thead className="text-neutral-500">
                                    <tr>
                                        <th className="border-b py-2">Key</th>
                                        <th className="border-b py-2">{environment.name}</th>
                                        <th className="border-b py-2">{other.name}</th>
                                    </tr>
                                </thead>
                                <tbody>
                                    {diff.changed.map((change) => (
                                        <tr key={change.key}>
                                            <td className="border-b py-2 font-mono text-xs">{change.key}</td>
                                            <td className="border-b py-2 font-mono text-xs">{change.left}</td>
                                            <td className="border-b py-2 font-mono text-xs">{change.right}</td>
                                        </tr>
                                    ))}
                                </tbody>
                            </table>
                        </>
                    )}

                    {diff.differences === 0 && (
                        <p className="mt-4 rounded-lg border border-dashed p-6 text-neutral-500">
                            The environments have identical variables.
                        </p>
                    )}

                    {diff.secrets && (
                        <>
                            <h2 className="mt-8 text-lg font-semibold">Secret keys</h2>
                            <p className="mt-1 text-sm text-neutral-500">
                                Names only; values are never compared or returned.
                            </p>
                            {diff.secrets.differences === 0 ? (
                                <p className="mt-3 rounded-lg border border-dashed p-6 text-neutral-500">
                                    The environments have the same {diff.secrets.same_count} secret key
                                    {diff.secrets.same_count === 1 ? '' : 's'}.
                                </p>
                            ) : (
                                <div className="mt-3 grid gap-4 md:grid-cols-2">
                                    <div>
                                        <h3 className="text-sm font-semibold">Only in {environment.name}</h3>
                                        <ul className="mt-2 space-y-1 font-mono text-xs">
                                            {diff.secrets.only_left.map((key) => (
                                                <li key={key} className="rounded border px-3 py-2">
                                                    {key}
                                                </li>
                                            ))}
                                            {diff.secrets.only_left.length === 0 && (
                                                <li className="text-neutral-500">None</li>
                                            )}
                                        </ul>
                                    </div>
                                    <div>
                                        <h3 className="text-sm font-semibold">Only in {other.name}</h3>
                                        <ul className="mt-2 space-y-1 font-mono text-xs">
                                            {diff.secrets.only_right.map((key) => (
                                                <li key={key} className="rounded border px-3 py-2">
                                                    {key}
                                                </li>
                                            ))}
                                            {diff.secrets.only_right.length === 0 && (
                                                <li className="text-neutral-500">None</li>
                                            )}
                                        </ul>
                                    </div>
                                </div>
                            )}
                        </>
                    )}
                </>
            ) : (
                <p className="mt-6 rounded-lg border border-dashed p-8 text-neutral-500">
                    Choose an environment to compare.
                </p>
            )}
        </main>
    );
}
