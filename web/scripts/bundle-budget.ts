// Fails the build when what the page loads before it can show anything (the boot closure) grows past
// web/bundle-budget.json, or when a package that is meant to load lazily reaches it. Reads the stats
// file that the `bundleStats` plugin of vite.config.ts writes, and measures the files in build/.
// To raise the budget, edit the JSON and give the measured sizes in the description of the change.
import { readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { gzipSync } from 'node:zlib';

export type Chunk = {
	file: string;
	imports: string[];
	dynamicImports: string[];
	css: string[];
	modules: string[];
};
export type Stats = { chunks: Chunk[]; importers: Record<string, string[]> };
export type Budget = { boot: { raw: number; gzip: number }; forbiddenBoot: string[] };

/** The files (chunks and style sheets) that load before the app can draw: `entries`, the root layout, and everything they import statically. A dynamic import stays out. */
export function bootClosure(stats: Stats, entries: string[]): Set<string> {
	const byFile = new Map(stats.chunks.map((c) => [c.file, c]));
	const seen = new Set<string>();
	const todo = [...entries];
	for (let file = todo.pop(); file !== undefined; file = todo.pop()) {
		const chunk = byFile.get(file);
		if (!chunk || seen.has(file)) continue;
		seen.add(file);
		for (const css of chunk.css) seen.add(css);
		todo.push(...chunk.imports);
	}
	return seen;
}

/** The entry chunks and the root layout node (`nodes/0`), which the first page load fetches. */
export function bootEntries(stats: Stats): string[] {
	return stats.chunks
		.map((c) => c.file)
		.filter((f) => f.startsWith('_app/immutable/entry/') || /^_app\/immutable\/nodes\/0\./.test(f));
}

/** The npm package a module id belongs to, or null for the page's own code. */
export function packageOf(module: string): string | null {
	const i = module.lastIndexOf('node_modules/');
	if (i < 0) return null;
	const [first, second] = module.slice(i + 'node_modules/'.length).split('/');
	return first.startsWith('@') ? `${first}/${second}` : first;
}

/** The packages that have a module in a chunk of the closure. */
export function packagesOf(stats: Stats, closure: Set<string>): string[] {
	const found = new Set<string>();
	for (const chunk of stats.chunks) {
		if (!closure.has(chunk.file)) continue;
		for (const m of chunk.modules) {
			const p = packageOf(m);
			if (p) found.add(p);
		}
	}
	return [...found].sort();
}

/** One chain of modules from a module of `pkg` in the closure up to the module nothing imports. */
export function importChain(stats: Stats, closure: Set<string>, pkg: string): string[] {
	const start = stats.chunks
		.filter((c) => closure.has(c.file))
		.flatMap((c) => c.modules)
		.find((m) => packageOf(m) === pkg);
	if (!start) return [];
	const chain = [start];
	const seen = new Set(chain);
	for (let at = start; ;) {
		const next = (stats.importers[at] ?? []).find((m) => !seen.has(m));
		if (!next) break;
		chain.push(next);
		seen.add(next);
		at = next;
	}
	return chain;
}

/** Sizes of the files under `dir`: as written, and gzipped at level 9 (the page is served gzipped). */
export function measure(files: Iterable<string>, dir: string): { raw: number; gzip: number } {
	let raw = 0;
	let gzip = 0;
	for (const f of files) {
		const body = readFileSync(join(dir, f));
		raw += body.length;
		gzip += gzipSync(body, { level: 9 }).length;
	}
	return { raw, gzip };
}

/** One line per breach of `budget`; empty when the closure is within it. */
export function breaches(
	stats: Stats,
	closure: Set<string>,
	size: { raw: number; gzip: number },
	budget: Budget
): string[] {
	const lines: string[] = [];
	for (const kind of ['raw', 'gzip'] as const) {
		if (size[kind] > budget.boot[kind]) {
			lines.push(
				`boot ${kind} is ${size[kind]} bytes, ${size[kind] - budget.boot[kind]} over the budget of ${budget.boot[kind]}`
			);
		}
	}
	const present = new Set(packagesOf(stats, closure));
	for (const pkg of budget.forbiddenBoot) {
		if (present.has(pkg)) {
			lines.push(
				`${pkg} is in the boot closure but must load lazily: ${importChain(stats, closure, pkg).join(' <- ')}`
			);
		}
	}
	return lines;
}

if (import.meta.main) {
	const web = resolve(import.meta.dirname, '..');
	const stats: Stats = JSON.parse(
		readFileSync(join(web, '.svelte-kit', 'output', 'bundle-stats.json'), 'utf8')
	);
	const budget: Budget = JSON.parse(readFileSync(join(web, 'bundle-budget.json'), 'utf8'));
	const closure = bootClosure(stats, bootEntries(stats));
	const size = measure(closure, join(web, 'build'));
	console.log(
		`boot closure: ${closure.size} files, ${size.raw} bytes raw (budget ${budget.boot.raw}), ${size.gzip} bytes gzip (budget ${budget.boot.gzip})`
	);
	console.log(`boot packages: ${packagesOf(stats, closure).join(', ')}`);
	const lines = breaches(stats, closure, size, budget);
	if (lines.length) {
		for (const l of lines) console.error(`bundle budget: ${l}`);
		console.error('To raise the budget on purpose, edit web/bundle-budget.json (see AGENTS.md).');
		process.exit(1);
	}
}
