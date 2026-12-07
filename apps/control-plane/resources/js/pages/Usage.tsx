type Total = {
    kind: string;
    unit: string;
    quantity: number;
    daily_average: number;
    monthly_forecast: number;
};
type ApplicationUsage = { application: string; organization_id: number; totals: Total[] };
type Report = {
    days: number;
    records: number;
    totals: Total[];
    applications: ApplicationUsage[];
};
type Current = {
    application: string;
    subject: string;
    kind: string;
    quantity: number;
    unit: string;
};

function format(quantity: number) {
    return quantity >= 1000 ? quantity.toLocaleString() : quantity.toFixed(2);
}

export default function Usage({
    report,
    current,
    days,
}: {
    report: Report;
    current: Current[];
    days: number;
}) {
    return (
        <main className="mx-auto max-w-4xl p-8">
            <a className="text-sm underline" href="/">
                Applications
            </a>
            <h1 className="mt-4 text-3xl font-semibold">Usage</h1>
            <p className="mt-1 text-sm text-neutral-500">
                {report.records} hourly buckets over the last {days} day(s).
            </p>

            <form method="get" action="/usage" className="mt-4 flex items-end gap-3">
                <label className="text-sm">
                    <span className="block text-neutral-500">Days</span>
                    <input
                        type="number"
                        name="days"
                        min={1}
                        max={365}
                        defaultValue={days}
                        className="mt-1 w-24 rounded border px-3 py-2"
                    />
                </label>
                <button type="submit" className="rounded-lg border px-3 py-2 text-sm font-medium">
                    Refresh
                </button>
                <a
                    className="rounded-lg border px-3 py-2 text-sm font-medium"
                    href={`/api/usage/export?days=${days}`}
                >
                    Download CSV
                </a>
            </form>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Totals</h2>
                <table className="mt-3 w-full text-left text-sm">
                    <thead className="text-neutral-500">
                        <tr>
                            <th className="py-2">Kind</th>
                            <th>Unit</th>
                            <th className="text-right">Quantity</th>
                            <th className="text-right">Daily avg</th>
                            <th className="text-right">30-day forecast</th>
                        </tr>
                    </thead>
                    <tbody className="divide-y">
                        {report.totals.map((total) => (
                            <tr key={`${total.kind}-${total.unit}`}>
                                <td className="py-2">{total.kind}</td>
                                <td className="font-mono text-xs">{total.unit}</td>
                                <td className="text-right">{format(total.quantity)}</td>
                                <td className="text-right">{format(total.daily_average)}</td>
                                <td className="text-right">{format(total.monthly_forecast)}</td>
                            </tr>
                        ))}
                    </tbody>
                </table>
                {report.totals.length === 0 && (
                    <p className="mt-2 text-sm text-neutral-500">
                        No usage buckets yet. Run <span className="font-mono">usage:collect</span>.
                    </p>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">By application</h2>
                <ul className="mt-3 divide-y rounded border text-sm">
                    {report.applications.map((application) => (
                        <li key={application.application} className="px-3 py-3">
                            <p className="font-medium">{application.application}</p>
                            <p className="mt-1 text-neutral-500">
                                {application.totals
                                    .map((total) => `${total.kind} ${format(total.quantity)} ${total.unit}`)
                                    .join(' · ')}
                            </p>
                        </li>
                    ))}
                </ul>
                {report.applications.length === 0 && (
                    <p className="mt-2 text-sm text-neutral-500">No application usage.</p>
                )}
            </section>

            <section className="mt-10">
                <h2 className="text-xl font-semibold">Live resources</h2>
                <ul className="mt-3 divide-y rounded border text-sm">
                    {current.map((record) => (
                        <li key={record.subject} className="flex justify-between gap-3 px-3 py-2">
                            <span className="font-mono text-xs">{record.subject}</span>
                            <span className="text-neutral-500">
                                {record.application} · {format(record.quantity)} {record.unit}
                            </span>
                        </li>
                    ))}
                </ul>
                {current.length === 0 && (
                    <p className="mt-2 text-sm text-neutral-500">No live resources.</p>
                )}
            </section>
        </main>
    );
}
