import type {
    HTMLAttributes,
    InputHTMLAttributes,
    ReactNode,
    SelectHTMLAttributes,
    TextareaHTMLAttributes,
} from 'react';

export function cx(...classes: Array<string | false | null | undefined>): string {
    return classes.filter(Boolean).join(' ');
}

export function Page({
    children,
    className,
    narrow = false,
    wide = false,
}: {
    children: ReactNode;
    className?: string;
    narrow?: boolean;
    wide?: boolean;
}) {
    return (
        <main className={cx('ui-page', narrow && 'ui-page-narrow', wide && 'ui-page-wide', className)}>
            {children}
        </main>
    );
}

export function PageHeader({
    eyebrow,
    title,
    subtitle,
    actions,
    children,
}: {
    eyebrow?: string;
    title: ReactNode;
    subtitle?: ReactNode;
    actions?: ReactNode;
    children?: ReactNode;
}) {
    return (
        <header className="ui-page-header">
            <div className="ui-page-header-copy">
                {eyebrow && <p className="ui-eyebrow">{eyebrow}</p>}
                <h1 className="ui-title">{title}</h1>
                {subtitle && <p className="ui-subtitle">{subtitle}</p>}
                {children}
            </div>
            {actions && <div className="ui-actions">{actions}</div>}
        </header>
    );
}

export type Tone = 'neutral' | 'success' | 'warning' | 'danger' | 'accent';

export function Badge({
    children,
    tone = 'neutral',
    mono = false,
    dot = false,
    className,
}: {
    children: ReactNode;
    tone?: Tone;
    mono?: boolean;
    dot?: boolean;
    className?: string;
}) {
    return (
        <span
            className={cx(
                'ui-badge',
                tone === 'success' && 'ui-badge-success',
                tone === 'warning' && 'ui-badge-warning',
                tone === 'danger' && 'ui-badge-danger',
                tone === 'accent' && 'ui-badge-accent',
                mono && 'ui-badge-mono',
                className,
            )}
        >
            {dot && (
                <span
                    className={cx(
                        'ui-dot',
                        tone === 'success' && 'ui-dot-success',
                        tone === 'warning' && 'ui-dot-warning',
                        tone === 'danger' && 'ui-dot-danger',
                        tone === 'accent' && 'ui-dot-accent',
                    )}
                />
            )}
            {children}
        </span>
    );
}

const STATUS_TONES: Record<string, Tone> = {
    ready: 'success',
    active: 'success',
    succeeded: 'success',
    success: 'success',
    completed: 'success',
    healthy: 'success',
    ok: 'success',
    running: 'accent',
    deploying: 'accent',
    building: 'accent',
    provisioning: 'accent',
    starting: 'accent',
    pending: 'warning',
    queued: 'warning',
    waiting: 'warning',
    'awaiting approval': 'warning',
    awaiting_approval: 'warning',
    approval_required: 'warning',
    pending_approval: 'warning',
    amended: 'warning',
    paused: 'neutral',
    sleeping: 'neutral',
    asleep: 'neutral',
    stopped: 'neutral',
    deleted: 'neutral',
    failed: 'danger',
    failure: 'danger',
    error: 'danger',
    rejected: 'danger',
    expired: 'danger',
    cancelled: 'danger',
    crashed: 'danger',
};

export function statusTone(status: string | null | undefined): Tone {
    if (!status) {
        return 'neutral';
    }
    const normalized = status.toLowerCase().replace(/-/g, '_');
    if (STATUS_TONES[normalized]) {
        return STATUS_TONES[normalized];
    }
    if (normalized.includes('failed') || normalized.includes('error')) {
        return 'danger';
    }
    if (normalized.includes('pending') || normalized.includes('awaiting')) {
        return 'warning';
    }
    if (normalized.includes('ready') || normalized.includes('active') || normalized.includes('healthy')) {
        return 'success';
    }
    return STATUS_TONES[status.toLowerCase()] ?? 'neutral';
}

export function StatusBadge({
    status,
    label,
    className,
}: {
    status: string | null | undefined;
    label?: string;
    className?: string;
}) {
    const text = label ?? String(status ?? 'unknown').replace(/_/g, ' ');
    return (
        <Badge tone={statusTone(status)} dot className={className}>
            {text}
        </Badge>
    );
}

export function Panel({
    children,
    className,
    ...props
}: HTMLAttributes<HTMLDivElement> & { children: ReactNode }) {
    return (
        <div className={cx('ui-panel', className)} {...props}>
            {children}
        </div>
    );
}

export function PanelHeader({
    title,
    description,
    actions,
    className,
}: {
    title: ReactNode;
    description?: ReactNode;
    actions?: ReactNode;
    className?: string;
}) {
    return (
        <div className={cx('ui-panel-header', className)}>
            <div className="min-w-0">
                <h2 className="ui-section-title">{title}</h2>
                {description && <p className="ui-section-desc">{description}</p>}
            </div>
            {actions && <div className="ui-actions">{actions}</div>}
        </div>
    );
}

export function Field({
    label,
    hint,
    help,
    error,
    children,
    className,
}: {
    label?: ReactNode;
    hint?: ReactNode;
    help?: ReactNode;
    error?: ReactNode;
    children: ReactNode;
    className?: string;
}) {
    return (
        <label className={cx('ui-field', className)}>
            {(label || hint) && (
                <span className="ui-label">
                    <span>{label}</span>
                    {hint && <span className="ui-label-hint">{hint}</span>}
                </span>
            )}
            {children}
            {help && !error && <span className="ui-help">{help}</span>}
            {error && <span className="ui-error-text">{error}</span>}
        </label>
    );
}

export function Input({ className, ...props }: InputHTMLAttributes<HTMLInputElement>) {
    return <input className={cx('ui-input', className)} {...props} />;
}

export function Select({ className, children, ...props }: SelectHTMLAttributes<HTMLSelectElement>) {
    return (
        <select className={cx('ui-select', className)} {...props}>
            {children}
        </select>
    );
}

export function Textarea({ className, ...props }: TextareaHTMLAttributes<HTMLTextAreaElement>) {
    return <textarea className={cx('ui-textarea', className)} {...props} />;
}

export function Alert({
    tone = 'neutral',
    title,
    children,
    className,
}: {
    tone?: 'neutral' | 'accent' | 'success' | 'warning' | 'danger';
    title?: ReactNode;
    children?: ReactNode;
    className?: string;
}) {
    return (
        <div
            className={cx(
                'ui-alert',
                tone === 'accent' && 'ui-alert-accent',
                tone === 'success' && 'ui-alert-success',
                tone === 'warning' && 'ui-alert-warning',
                tone === 'danger' && 'ui-alert-danger',
                className,
            )}
        >
            <div className="min-w-0">
                {title && <p className="ui-alert-title">{title}</p>}
                {children && <div>{children}</div>}
            </div>
        </div>
    );
}

export function EmptyState({
    title,
    description,
    action,
}: {
    title: ReactNode;
    description?: ReactNode;
    action?: ReactNode;
}) {
    return (
        <div className="ui-empty">
            <p className="ui-empty-title">{title}</p>
            {description && <p className="ui-empty-desc">{description}</p>}
            {action && <div className="mt-2">{action}</div>}
        </div>
    );
}

export function StatCard({
    label,
    value,
    meta,
    accent = false,
}: {
    label: ReactNode;
    value: ReactNode;
    meta?: ReactNode;
    accent?: boolean;
}) {
    return (
        <div className="ui-stat">
            <p className="ui-stat-label">{label}</p>
            <p className="ui-stat-value" style={accent ? { color: 'var(--accent-ink)' } : undefined}>
                {value}
            </p>
            {meta && <p className="ui-stat-meta">{meta}</p>}
        </div>
    );
}

export function Kbd({ children }: { children: ReactNode }) {
    return <kbd className="ui-kbd">{children}</kbd>;
}

export function Avatar({ label }: { label: string }) {
    const initials = label
        .split(/\s+/)
        .filter(Boolean)
        .slice(0, 2)
        .map((part) => part[0])
        .join('');
    return <span className="ui-avatar">{initials || '?'}</span>;
}
