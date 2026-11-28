import { sveltekit } from '@sveltejs/kit/vite';
import tailwindcss from '@tailwindcss/vite';
import { mkdirSync, writeFileSync } from 'node:fs';
import { relative } from 'node:path';
import { fileURLToPath } from 'node:url';
import type { Plugin } from 'vite';
import { defineConfig } from 'vitest/config';

// fileURLToPath, not URL.pathname: a checkout path with spaces would otherwise be percent-encoded.
const root = fileURLToPath(new URL('.', import.meta.url));
// A module id as the budget reads it: no virtual-module marker, no query, forward slashes.
const clean = (id: string) =>
	relative(root, id.replace(/^\0/, '').replace(/\?.*$/, '')).replaceAll('\\', '/');

// Writes what scripts/bundle-budget.ts measures: for each chunk of the client build its imports, the
// modules it holds and its size, and for each module the modules that import it (for the "why" line).
// SvelteKit's manifest does not say which packages a chunk contains.
function bundleStats(): Plugin {
	return {
		name: 'azazel-bundle-stats',
		apply: 'build',
		generateBundle(_options, bundle) {
			// The server build runs through here too; only the client build has the start entry.
			if (!Object.keys(bundle).some((f) => f.startsWith('_app/immutable/entry/start.'))) return;
			const chunks = [];
			const importers: Record<string, string[]> = {};
			for (const c of Object.values(bundle)) {
				if (c.type !== 'chunk') continue;
				const modules = Object.keys(c.modules);
				for (const id of modules) {
					const from = this.getModuleInfo(id)?.importers ?? [];
					importers[clean(id)] = [...new Set(from.map(clean))];
				}
				chunks.push({
					file: c.fileName,
					isEntry: c.isEntry,
					isDynamicEntry: c.isDynamicEntry,
					imports: c.imports,
					dynamicImports: c.dynamicImports,
					css: [...(c.viteMetadata?.importedCss ?? [])],
					modules: modules.map(clean),
					bytes: Buffer.byteLength(c.code)
				});
			}
			const out = new URL('.svelte-kit/output/', import.meta.url);
			mkdirSync(out, { recursive: true });
			writeFileSync(
				new URL('bundle-stats.json', out),
				JSON.stringify({ chunks, importers }, null, 1)
			);
		}
	};
}

// The azazel server stays strict about Origin and Host, so the dev proxy rewrites them.
const target = process.env.AZAZEL_REMOTE ?? 'http://127.0.0.1:7420';

export default defineConfig({
	plugins: [tailwindcss(), sveltekit(), bundleStats()],
	server: {
		proxy: {
			'/api': {
				target,
				ws: true,
				changeOrigin: true,
				configure(proxy) {
					proxy.on('proxyReqWs', (req) => req.setHeader('Origin', target));
					proxy.on('proxyReq', (req) => req.setHeader('Origin', target));
				}
			}
		}
	},
	test: {
		include: ['tests/unit/**/*.test.ts'],
		environment: 'jsdom',
		alias: { $lib: new URL('./src/lib', import.meta.url).pathname.replace(/^\/([A-Za-z]:)/, '$1') }
	},
	resolve: process.env.VITEST ? { conditions: ['browser'] } : undefined
});
