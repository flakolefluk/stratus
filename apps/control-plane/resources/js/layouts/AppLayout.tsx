import { Link, usePage } from '@inertiajs/react';
import { useState, type ReactNode } from 'react';

import { Icon, StratusMark, type IconName } from '../components/icons';

type NavItem = {
    href: string;
    label: string;
    icon: IconName;
};

const NAV_SECTIONS: { label: string; items: NavItem[] }[] = [
    {
        label: 'Workspace',
        items: [
            { href: '/', label: 'Applications', icon: 'overview' },
            { href: '/approvals', label: 'Approvals', icon: 'approvals' },
            { href: '/routes', label: 'Routes', icon: 'routes' },
            { href: '/schedules', label: 'Schedules', icon: 'schedules' },
        ],
    },
    {
        label: 'Observe',
        items: [
            { href: '/usage', label: 'Usage', icon: 'usage' },
            { href: '/audit', label: 'Audit log', icon: 'audit' },
            { href: '/notifications', label: 'Notifications', icon: 'notifications' },
            { href: '/platform', label: 'Platform', icon: 'platform' },
        ],
    },
    {
        label: 'Manage',
        items: [
            { href: '/organizations', label: 'Organizations', icon: 'organizations' },
            { href: '/users', label: 'Users', icon: 'users' },
            { href: '/tokens', label: 'API tokens', icon: 'tokens' },
            { href: '/profile', label: 'Profile', icon: 'profile' },
        ],
    },
];

const ROOT_PATHS = [
    '/applications',
    '/environments',
    '/deployments',
    '/previews',
    '/databases',
    '/caches',
    '/queues',
    '/buckets',
    '/search',
];

function isItemActive(href: string, path: string): boolean {
    if (href === '/') {
        return path === '/' || ROOT_PATHS.some((root) => path === root || path.startsWith(`${root}/`));
    }
    return path === href || path.startsWith(`${href}/`);
}

const SEGMENT_LABELS: Record<string, string> = {
    '': 'Applications',
    applications: 'Applications',
    environments: 'Environments',
    deployments: 'Deployments',
    previews: 'Previews',
    databases: 'Databases',
    caches: 'Caches',
    queues: 'Queues',
    buckets: 'Buckets',
    approvals: 'Approvals',
    routes: 'Routes',
    schedules: 'Schedules',
    usage: 'Usage',
    audit: 'Audit log',
    notifications: 'Notifications',
    platform: 'Platform',
    organizations: 'Organizations',
    users: 'Users',
    tokens: 'API tokens',
    profile: 'Profile',
    search: 'Search',
};

function pageTitle(url: string): string {
    const path = url.split('?')[0].replace(/\/+$/, '') || '/';
    if (path === '/') {
        return 'Applications';
    }
    const segments = path.split('/').filter(Boolean).map(decodeURIComponent);
    const root = segments[0] ?? '';
    const rootLabel = SEGMENT_LABELS[root] ?? root.replace(/-/g, ' ').replace(/^\w/, (char) => char.toUpperCase());
    if (segments.length === 1) {
        return rootLabel;
    }
    const detail = segments.slice(1).join(' / ');
    return `${rootLabel} / ${detail}`;
}

function isBarePath(url: string): boolean {
    const path = url.split('?')[0];
    return path.startsWith('/invitations/');
}

export function BareLayout({ children }: { children: ReactNode }) {
    return (
        <div className="ui-auth-shell">
            <div className="w-full max-w-2xl">
                <div className="mb-6 flex items-center justify-center gap-2.5">
                    <span className="app-brand-mark">
                        <StratusMark className="h-[18px] w-[18px]" />
                    </span>
                    <span className="app-brand-name">Stratus</span>
                </div>
                {children}
            </div>
        </div>
    );
}

export default function AppLayout({ children }: { children: ReactNode }) {
    const page = usePage();
    const props = page.props as { version?: string; csrf_token?: string };
    const url = page.url ?? '/';
    const path = url.split('?')[0].replace(/\/+$/, '') || '/';
    const [navOpen, setNavOpen] = useState(false);
    const title = pageTitle(url);

    if (isBarePath(url)) {
        return <BareLayout>{children}</BareLayout>;
    }

    return (
        <div className="app-shell" data-nav-open={navOpen ? 'true' : 'false'}>
            <button
                type="button"
                className="app-mobile-overlay"
                aria-label="Close navigation"
                onClick={() => setNavOpen(false)}
            />

            <aside className="app-sidebar" aria-label="Primary navigation">
                <Link href="/" className="app-brand" onClick={() => setNavOpen(false)}>
                    <span className="app-brand-mark">
                        <StratusMark className="h-[18px] w-[18px]" />
                    </span>
                    <span>
                        <span className="app-brand-name block">Stratus</span>
                        <span className="app-brand-sub block">Self-hosted cloud</span>
                    </span>
                </Link>

                <nav className="app-nav">
                    {NAV_SECTIONS.map((section) => (
                        <div key={section.label} className="app-nav-section">
                            <p className="app-nav-label">{section.label}</p>
                            {section.items.map((item) => {
                                const active = isItemActive(item.href, path);
                                return (
                                    <Link
                                        key={item.href}
                                        href={item.href}
                                        className="app-nav-link"
                                        data-active={active ? 'true' : 'false'}
                                        aria-current={active ? 'page' : undefined}
                                        onClick={() => setNavOpen(false)}
                                    >
                                        <Icon name={item.icon} />
                                        <span>{item.label}</span>
                                    </Link>
                                );
                            })}
                        </div>
                    ))}
                </nav>

                <div className="app-sidebar-footer">
                    <div className="app-sidebar-status">
                        <span className="flex items-center gap-2">
                            <span className="app-status-dot" />
                            Control plane
                        </span>
                        <span>v{props.version ?? '0.2.0'}</span>
                    </div>
                    <div className="app-sidebar-actions">
                        <a className="app-sidebar-action" href="/docs" title="API documentation">
                            <Icon name="terminal" className="h-3.5 w-3.5" />
                            API docs
                        </a>
                        <form method="post" action="/logout" className="inline-flex">
                            <input type="hidden" name="_token" value={props.csrf_token ?? ''} />
                            <button type="submit" className="app-sidebar-action" title="Sign out">
                                <Icon name="logout" className="h-3.5 w-3.5" />
                                Sign out
                            </button>
                        </form>
                    </div>
                </div>
            </aside>

            <div className="app-main">
                <header className="app-topbar">
                    <div className="app-topbar-left">
                        <button
                            type="button"
                            className="app-mobile-menu"
                            aria-label="Open navigation"
                            aria-expanded={navOpen}
                            onClick={() => setNavOpen((open) => !open)}
                        >
                            <Icon name={navOpen ? 'close' : 'menu'} className="h-4 w-4" />
                        </button>
                        <span className="app-topbar-eyebrow">Workspace</span>
                        <span className="app-topbar-sep">/</span>
                        <span className="app-topbar-title">{title}</span>
                    </div>

                    <div className="app-topbar-right">
                        <form method="get" action="/search" className="app-search">
                            <Icon name="search" />
                            <input
                                type="search"
                                name="q"
                                placeholder="Search apps, environments…"
                                aria-label="Search"
                            />
                            <kbd>/</kbd>
                        </form>
                        <a href="/docs" className="ui-btn ui-btn-ghost ui-btn-sm hidden sm:inline-flex">
                            API docs
                            <Icon name="arrow-up-right" />
                        </a>
                    </div>
                </header>

                <div className="app-content">{children}</div>
            </div>
        </div>
    );
}
