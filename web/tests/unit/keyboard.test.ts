import { describe, expect, it } from 'vitest';
import { keyboardInset } from '$lib/keyboard.svelte';

describe('the height the soft keyboard takes', () => {
	it('is what the visual viewport lost at the bottom', () => {
		expect(keyboardInset({ innerHeight: 844, vvHeight: 500, vvOffsetTop: 0 })).toBe(344);
	});
	it('does not count the part the page was scrolled up by (iOS pans the viewport)', () => {
		expect(keyboardInset({ innerHeight: 844, vvHeight: 500, vvOffsetTop: 100 })).toBe(244);
	});
	it('ignores a gap under 80 px: the address bar, not a keyboard', () => {
		expect(keyboardInset({ innerHeight: 844, vvHeight: 790, vvOffsetTop: 0 })).toBe(0);
		expect(keyboardInset({ innerHeight: 844, vvHeight: 764, vvOffsetTop: 0 })).toBe(80);
	});
	it('is 0 when the browser resized the layout itself (both heights shrank)', () => {
		expect(keyboardInset({ innerHeight: 500, vvHeight: 500, vvOffsetTop: 0 })).toBe(0);
	});
	it('is never negative, pinch-zoomed or not', () => {
		expect(keyboardInset({ innerHeight: 800, vvHeight: 900, vvOffsetTop: 0 })).toBe(0);
	});
});
