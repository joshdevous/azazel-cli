import { describe, expect, it } from 'vitest';
import {
	buildChanged,
	isStaleChunk,
	mayReload,
	reloadHeld,
	reloadIfBuildChanged,
	reloadOnce,
	serverMoved
} from '$lib/recover';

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

describe('a missing file of the page', () => {
	const served = (version: string, ok = true) =>
		(async () =>
			new Response(JSON.stringify({ version }), { status: ok ? 200 : 500 })) as typeof fetch;

	it('reloads when the server serves another build', async () => {
		let reloads = 0;
		const done = await reloadIfBuildChanged('1', {
			get: served('2'),
			reload: () => reloads++,
			flag: store(),
			online: true
		});
		expect(done).toBe(true);
		expect(reloads).toBe(1);
	});

	it('does not reload on the same build: the file stays missing and a reload would loop', async () => {
		let reloads = 0;
		const flag = store();
		for (let i = 0; i < 3; i++)
			expect(
				await reloadIfBuildChanged('1', {
					get: served('1'),
					reload: () => reloads++,
					flag,
					online: true
				})
			).toBe(false);
		expect(reloads).toBe(0);
		expect(flag.getItem('azazel-reloaded-at')).toBeNull();
	});

	it('does not reload offline, and does not ask the server', async () => {
		let asked = 0;
		const get = (async () => (asked++, new Response('{}'))) as unknown as typeof fetch;
		expect(mayReload(store(), Date.now, false)).toBe(false);
		expect(
			await reloadIfBuildChanged('1', { get, reload: () => {}, flag: store(), online: false })
		).toBe(false);
		expect(asked).toBe(0);
	});

	it('does not guess when the server cannot say', async () => {
		expect(await buildChanged('1', served('2', false))).toBe(false);
		expect(await buildChanged('1', (() => Promise.reject(new Error('down'))) as typeof fetch)).toBe(
			false
		);
	});
});

describe('holding a reload', () => {
	it('waits while a message is being written or a request is open', () => {
		expect(reloadHeld(true, 0)).toBe(true);
		expect(reloadHeld(false, 1)).toBe(true);
		expect(reloadHeld(false, 0)).toBe(false);
	});
});
