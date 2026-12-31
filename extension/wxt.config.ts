import { defineConfig } from 'wxt';

export default defineConfig({
  manifest: {
    name: 'Cortex',
    short_name: 'Cortex',
    description: 'Brankas konteks lokal untuk AI di browser.',
    version: '0.1.0',
    permissions: ['storage'],
    host_permissions: ['https://claude.ai/*', 'http://127.0.0.1/*'],
  },
});
