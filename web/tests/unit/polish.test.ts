import { describe, expect, it } from 'vitest';
import { fadeEdges } from '$lib/overflow-fade';
import { LoadBar, type BarTimers } from '$lib/load-bar.svelte';

describe('the edges of a scroller that has more to show', () => {
	it('fades only the side with something hidden', () => {
		expect(fadeEdges({ scrollLeft: 0, clientWidth: 200, scrollWidth: 200 })).toEqual({
			start: false,
			end: false
		});
		expect(fadeEdges({ scrollLeft: 0, clientWidth: 200, scrollWidth: 500 })).toEqual({
			start: false,
			end: true
		});
		expect(fadeEdges({ scrollLeft: 150, clientWidth: 200, scrollWidth: 500 })).toEqual({
			start: true,
			end: true
		});
		expect(fadeEdges({ scrollLeft: 300, clientWidth: 200, scrollWidth: 500 })).toEqual({
			start: true,
			end: false
		});
	});
	it('ignores a sub-pixel remainder', () => {
		expect(fadeEdges({ scrollLeft: 299.6, clientWidth: 200, scrollWidth: 500 }).end).toBe(false);
	});
});

describe('the bar over a route change', () => {
	const harness = () => {
		const t: { fn: () => void; ms: number; id: number }[] = [];
		let n = 0;
		const clock = { now: 0 };
		const timers: BarTimers = {
			setTimeout: (fn, ms) => (t.push({ fn, ms, id: ++n }), n),
			clearTimeout: (id) => {
				const i = t.findIndex((x) => x.id === id);
				if (i >= 0) t.splice(i, 1);
			},
			now: () => clock.now
		};
		return { bar: new LoadBar(timers), t, clock };
	};
	it('does not show for a navigation that finishes at once', () => {
		const h = harness();
		h.bar.set(true);
		h.clock.now = 50;
		h.bar.set(false);
		expect(h.t).toHaveLength(0);
		expect(h.bar.visible).toBe(false);
	});
	it('shows after a delay and stays for a minimum time, so it does not flicker', () => {
		const h = harness();
		h.bar.set(true);
		h.clock.now = 150;
		h.t.shift()!.fn();
		expect(h.bar.visible).toBe(true);
		h.clock.now = 200;
		h.bar.set(false);
		expect(h.bar.visible).toBe(true); // shown too briefly to go yet
		h.clock.now = 550;
		h.t.shift()!.fn();
		expect(h.bar.visible).toBe(false);
	});
});
