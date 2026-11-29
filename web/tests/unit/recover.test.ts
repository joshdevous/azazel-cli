import { describe, expect, it } from 'vitest';
import { isStaleChunk, reloadOnce, serverMoved } from '$lib/recover';

const store = () => {
	const m = new Map<string, string>();
	return {
		getItem: (k: string) => m.get(k) ?? null,
		setItem: (k: string, v: string) => void m.set(k, v)
	};
};

describe('a page left open across an upgrade', () => {
	it('knows the errors a missing chunk throws, in each browser', () => {
		for (const message of [
			'Failed to fetch dynamically imported module: https://x/_app/immutable/nodes/3.abc.js',
			'Importing a module script failed.',
			'Unable to preload CSS for /_app/immutable/assets/3.abc.css',
			'error loading dynamically imported module: https://x/a.js'
		])
			expect(isStaleChunk(new TypeError(message))).toBe(true);
		expect(isStaleChunk('Failed to fetch dynamically imported module')).toBe(true);
		expect(isStaleChunk(new Error('x is undefined'))).toBe(false);
		expect(isStaleChunk(null)).toBe(false);
	});

	it('reloads once, and not again until a minute has passed', () => {
		const s = store();
		let reloads = 0;
		let now = 1_000;
		const go = () =>
			reloadOnce(
				() => reloads++,
				s,
				() => now
			);
		expect(go()).toBe(true);
		expect(go()).toBe(false); // the reload did not help: show the fallback, no loop
		now += 59_000;
		expect(go()).toBe(false);
		now += 2_000; // a later upgrade in the same tab may recover again
		expect(go()).toBe(true);
		expect(reloads).toBe(2);
	});

	it('does not reload when the browser will not keep the flag', () => {
		const broken = {
			getItem: () => {
				throw new Error('denied');
			},
			setItem: () => {
				throw new Error('denied');
			}
		};
		let reloads = 0;
		expect(reloadOnce(() => reloads++, broken)).toBe(false);
		expect(reloads).toBe(0);
	});
});

describe('a server that came back as another version', () => {
	const me = (version: string) => () => Promise.resolve({ version });
	it('is noticed when the version differs from the one the page loaded with', async () => {
		expect(await serverMoved('0.23.0', me('0.24.0'))).toBe(true);
		expect(await serverMoved('0.23.0', me('0.23.0'))).toBe(false);
	});
	it('is not guessed when the page does not know its own version or the server cannot say', async () => {
		expect(await serverMoved(undefined, me('0.24.0'))).toBe(false);
		expect(await serverMoved('0.23.0', () => Promise.reject(new Error('down')))).toBe(false);
	});
});
