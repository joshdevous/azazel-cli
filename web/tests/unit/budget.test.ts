import { describe, expect, it } from 'vitest';
import {
	bootClosure,
	bootEntries,
	breaches,
	importChain,
	packagesOf,
	type Budget,
	type Chunk,
	type Stats
} from '../../scripts/bundle-budget';

const chunk = (file: string, extra: Partial<Chunk> = {}): Chunk => ({
	file,
	imports: [],
	dynamicImports: [],
	css: [],
	modules: [],
	...extra
});
const E = '_app/immutable/entry/';
const C = '_app/immutable/chunks/';
const N = '_app/immutable/nodes/';

// start -> app -> shared -> svelte; the root layout (nodes/0) adds a style sheet and a chunk that
// imports marked; app imports node 2 and a markdown chunk only dynamically.
const stats: Stats = {
	chunks: [
		chunk(`${E}start.js`, { imports: [`${E}app.js`] }),
		chunk(`${E}app.js`, {
			imports: [`${C}shared.js`],
			dynamicImports: [`${N}2.js`, `${C}md.js`]
		}),
		chunk(`${C}shared.js`, { modules: ['node_modules/svelte/src/index.js'] }),
		chunk(`${N}0.js`, { imports: [`${C}render.js`], css: ['_app/immutable/assets/0.css'] }),
		chunk(`${C}render.js`, {
			modules: ['src/lib/render.ts', 'node_modules/marked/lib/marked.esm.js']
		}),
		chunk(`${N}2.js`, { imports: [`${C}md.js`] }),
		chunk(`${C}md.js`, { modules: ['node_modules/highlight.js/es/core.js'] })
	],
	importers: {
		'node_modules/marked/lib/marked.esm.js': ['src/lib/render.ts'],
		'src/lib/render.ts': ['src/routes/+layout.svelte'],
		'src/routes/+layout.svelte': []
	}
};
const budget: Budget = { boot: { raw: 100, gzip: 50 }, forbiddenBoot: ['marked', 'highlight.js'] };

describe('boot closure', () => {
	it('starts from the entries and the root layout', () => {
		expect(bootEntries(stats)).toEqual([`${E}start.js`, `${E}app.js`, `${N}0.js`]);
	});

	it('follows static imports and the style sheets of the chunks it reaches', () => {
		const closure = bootClosure(stats, bootEntries(stats));
		expect(closure).toEqual(
			new Set([
				`${E}start.js`,
				`${E}app.js`,
				`${C}shared.js`,
				`${N}0.js`,
				'_app/immutable/assets/0.css',
				`${C}render.js`
			])
		);
	});

	it('leaves a chunk that is only imported dynamically out', () => {
		const closure = bootClosure(stats, bootEntries(stats));
		expect(closure.has(`${C}md.js`)).toBe(false);
		expect(closure.has(`${N}2.js`)).toBe(false);
		expect(packagesOf(stats, closure)).toEqual(['marked', 'svelte']);
	});
});

describe('budget', () => {
	const closure = bootClosure(stats, bootEntries(stats));

	it('reports a forbidden package with the modules that import it', () => {
		const lines = breaches(stats, closure, { raw: 10, gzip: 5 }, budget);
		expect(lines).toHaveLength(1);
		expect(lines[0]).toContain('marked is in the boot closure');
		expect(importChain(stats, closure, 'marked')).toEqual([
			'node_modules/marked/lib/marked.esm.js',
			'src/lib/render.ts',
			'src/routes/+layout.svelte'
		]);
		expect(lines[0]).toContain('src/lib/render.ts <- src/routes/+layout.svelte');
	});

	it('reports each size over its limit and nothing under it', () => {
		const ok = { ...budget, forbiddenBoot: [] };
		expect(breaches(stats, closure, { raw: 100, gzip: 50 }, ok)).toEqual([]);
		const lines = breaches(stats, closure, { raw: 150, gzip: 51 }, ok);
		expect(lines).toEqual([
			'boot raw is 150 bytes, 50 over the budget of 100',
			'boot gzip is 51 bytes, 1 over the budget of 50'
		]);
	});
});
