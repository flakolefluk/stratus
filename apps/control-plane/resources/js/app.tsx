import '../css/app.css';

import { createInertiaApp } from '@inertiajs/react';
import type { ComponentType } from 'react';
import { createRoot } from 'react-dom/client';

import AppLayout from './layouts/AppLayout';

// Press "/" outside a field to jump to the global search page.
if (typeof window !== 'undefined') {
    window.addEventListener('keydown', (event) => {
        if (event.key !== '/' || event.metaKey || event.ctrlKey || event.altKey) {
            return;
        }
        const target = event.target as HTMLElement | null;
        if (target && ['INPUT', 'TEXTAREA', 'SELECT'].includes(target.tagName)) {
            return;
        }
        event.preventDefault();
        window.location.assign('/search');
    });
}

type PageModule = { default: ComponentType<any> };

createInertiaApp({
    resolve: (name) => {
        const pages = import.meta.glob('./pages/**/*.tsx', { eager: true }) as Record<string, PageModule>;
        const page = pages[`./pages/${name}.tsx`];

        if (!page) {
            throw new Error(`Unknown Inertia page: ${name}`);
        }

        const PageComponent = page.default;

        return {
            default: (props: Record<string, unknown>) => (
                <AppLayout>
                    <PageComponent {...props} />
                </AppLayout>
            ),
        };
    },
    setup({ el, App, props }) {
        createRoot(el).render(<App {...props} />);
    },
});
