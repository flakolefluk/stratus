type Quotas = {
    applications: number | null;
    environments: number | null;
    databases: number | null;
    caches: number | null;
    queues: number | null;
    previews: number | null;
};

type Organization = {
    id: number;
    name: string;
    slug: string;
    applications: number;
    quotas: Quotas;
};

function quota(value: number | null): string {
    return value === null ? 'unlimited' : String(value);
}

export default function OrganizationsIndex({
    organizations,
}: {
    organizations: Organization[];
}) {
    return (
        <main className="mx-auto max-w-4xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>

            <h1 className="mt-4 text-3xl font-semibold">Organizations</h1>
            <a className="mt-1 inline-block text-sm underline" href="/organizations/export">
                Download organizations CSV
            </a>
            <p className="mt-1 text-sm text-neutral-500">
                Application counts and per-organization quotas.
            </p>

            <table className="mt-6 w-full text-left text-sm">
                <thead>
                    <tr>
                        <th className="border-b py-2">Organization</th>
                        <th className="border-b py-2">Apps</th>
                        <th className="border-b py-2">Applications</th>
                        <th className="border-b py-2">Environments</th>
                        <th className="border-b py-2">Databases</th>
                        <th className="border-b py-2">Caches</th>
                        <th className="border-b py-2">Queues</th>
                        <th className="border-b py-2">Previews</th>
                    </tr>
                </thead>
                <tbody>
                    {organizations.map((organization) => (
                        <tr key={organization.id}>
                            <td className="border-b py-2">
                                <a className="font-medium underline" href={`/organizations/${organization.slug}`}>
                                    {organization.name}
                                </a>
                                <span className="ml-2 font-mono text-xs text-neutral-500">
                                    {organization.slug}
                                </span>
                            </td>
                            <td className="border-b py-2">{organization.applications}</td>
                            <td className="border-b py-2">
                                {quota(organization.quotas.applications)}
                            </td>
                            <td className="border-b py-2">
                                {quota(organization.quotas.environments)}
                            </td>
                            <td className="border-b py-2">
                                {quota(organization.quotas.databases)}
                            </td>
                            <td className="border-b py-2">
                                {quota(organization.quotas.caches)}
                            </td>
                            <td className="border-b py-2">
                                {quota(organization.quotas.queues)}
                            </td>
                            <td className="border-b py-2">
                                {quota(organization.quotas.previews)}
                            </td>
                        </tr>
                    ))}
                </tbody>
            </table>
        </main>
    );
}
