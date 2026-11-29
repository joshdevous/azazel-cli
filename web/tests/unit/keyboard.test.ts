import { afterEach, describe, expect, it } from 'vitest';
import { isTyping, keyboardInset, watchKeyboard } from '$lib/keyboard.svelte';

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
	it('is 0 while pinch-zoomed: the visual viewport shrinks to innerHeight / scale, no keys involved', () => {
		expect(keyboardInset({ innerHeight: 900, vvHeight: 600, vvOffsetTop: 0, scale: 1.5 })).toBe(0);
	});
	it('still counts the keyboard at a scale of 1', () => {
		expect(keyboardInset({ innerHeight: 844, vvHeight: 500, vvOffsetTop: 0, scale: 1 })).toBe(344);
	});
});

describe('what counts as typing', () => {
	it('is a text field, a text area or editable content, not a button or a checkbox', () => {
		const make = (html: string) => {
			const d = document.createElement('div');
			d.innerHTML = html;
			return d.firstElementChild as Element;
		};
		expect(isTyping(make('<textarea></textarea>'))).toBe(true);
		expect(isTyping(make('<input type="text">'))).toBe(true);
		expect(isTyping(make('<input>'))).toBe(true);
		expect(isTyping(make('<div contenteditable="true"></div>'))).toBe(true);
		expect(isTyping(make('<input type="checkbox">'))).toBe(false);
		expect(isTyping(make('<button></button>'))).toBe(false);
		expect(isTyping(null)).toBe(false);
	});
});

describe('data-typing', () => {
	const coarse = (matches: boolean) =>
		(window.matchMedia = ((q: string) => ({ matches: matches && q.includes('coarse') })) as never);
	afterEach(() => (document.body.innerHTML = ''));

	it('is set on a touch screen while a field has the focus', () => {
		coarse(true);
		document.body.innerHTML = '<textarea></textarea>';
		const stop = watchKeyboard();
		(document.querySelector('textarea') as HTMLElement).focus();
		expect(document.documentElement.hasAttribute('data-typing')).toBe(true);
		stop();
	});

	it('is never set with a mouse: the padding under the composer must not move on a desktop', () => {
		coarse(false);
		document.body.innerHTML = '<textarea></textarea>';
		const stop = watchKeyboard();
		(document.querySelector('textarea') as HTMLElement).focus();
		expect(document.documentElement.hasAttribute('data-typing')).toBe(false);
		stop();
	});
});
