import { afterEach, describe, expect, it } from 'vitest';
import { Tabs } from '$lib/tabs.svelte';

// A BroadcastChannel that reaches the other channels of the same name, like the browser's.
const bus: FakeChannel[] = [];
class FakeChannel {
	onmessage: ((e: MessageEvent) => void) | null = null;
	constructor(public name: string) {
		bus.push(this);
	}
	postMessage(data: unknown) {
		for (const c of bus)
			if (c !== this && c.name === this.name) c.onmessage?.({ data } as MessageEvent);
	}
	close() {
		bus.splice(bus.indexOf(this), 1);
	}
}
const make = (n: string) => new FakeChannel(n) as unknown as BroadcastChannel;

// A lock manager that serves one holder at a time, in order, like Web Locks.
function fakeLocks() {
	let held = false;
	const queue: (() => void)[] = [];
	const grant = async (cb: () => Promise<void>) => {
		held = true;
		await cb();
		held = false;
		queue.shift()?.();
	};
	return {
		request: ((_n: string, cb: () => Promise<void>) =>
			held
				? new Promise<void>((r) => queue.push(() => void grant(cb).then(r)))
				: grant(cb)) as never
	};
}

const tick = () => new Promise((r) => setTimeout(r, 0));
const open: Tabs[] = [];
const tab = (locks = fakeLocks()) => {
	const t = new Tabs();
	t.start(make, locks);
	open.push(t);
	return t;
};
afterEach(() => open.splice(0).forEach((t) => t.stop()));

describe('tabs', () => {
	it('tells the other tabs about a sign-out, not itself', () => {
		const a = tab();
		const b = tab();
		const heard: string[] = [];
		const own: string[] = [];
		b.watchAuth((s) => heard.push(s));
		a.watchAuth((s) => own.push(s));
		a.announceAuth('out');
		expect(heard).toEqual(['out']);
		expect(own).toEqual([]);
	});

	it('shares a draft with its session', () => {
		const a = tab();
		const b = tab();
		const got: [string, string][] = [];
		b.watchDraft((id, text) => got.push([id, text]));
		a.shareDraft('s1', 'half');
		a.shareDraft('s1', '');
		expect(got).toEqual([
			['s1', 'half'],
			['s1', '']
		]);
	});

	it('has one owner, and the next tab takes over when it closes', async () => {
		const locks = fakeLocks();
		const a = tab(locks);
		const b = tab(locks);
		await tick();
		expect([a.owner, b.owner]).toEqual([true, false]);
		a.stop();
		await tick();
		expect(b.owner).toBe(true);
	});

	it('owns itself where the browser has no channel', () => {
		const t = new Tabs();
		t.start(null, null);
		expect(t.owner).toBe(true);
	});
});
