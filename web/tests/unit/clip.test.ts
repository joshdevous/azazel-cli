import { describe, expect, it } from 'vitest';
import { clip } from '$lib/clip';

const lines = (n: number) => Array.from({ length: n }, (_, i) => `line ${i + 1}`).join('\n');

describe('clipping tool output for display', () => {
	it('leaves text of 320 lines or fewer whole', () => {
		const text = lines(320);
		expect(clip(text)).toEqual({ head: text, tail: '', hiddenLines: 0, hiddenChars: 0 });
	});

	it('keeps the first 80 and the last 240 lines and counts the rest', () => {
		const text = lines(1000);
		const c = clip(text);
		expect(c.head.split('\n')).toHaveLength(80);
		expect(c.head.endsWith('line 80')).toBe(true);
		expect(c.tail.split('\n')).toHaveLength(240);
		expect(c.tail.startsWith('line 761')).toBe(true);
		expect(c.hiddenLines).toBe(680);
		// What is hidden is the text less the two parts and the line breaks that joined them.
		expect(c.hiddenChars).toBe(text.length - c.head.length - c.tail.length);
		expect(text.slice(c.head.length + 1, text.length - c.tail.length - 1)).toBe(
			lines(760).split('\n').slice(80).join('\n')
		);
	});

	it('caps one very long line by characters and keeps its end', () => {
		const text = `${'x'.repeat(200_000)}END`;
		const c = clip(text, { maxChars: 1000 });
		expect(c.head.length + c.tail.length).toBe(1000);
		expect(c.tail.endsWith('END')).toBe(true);
		expect(c.hiddenChars).toBe(text.length - 1000);
		expect(c.hiddenLines).toBe(0);
	});

	it('caps a few long lines by characters too', () => {
		const text = `${'a'.repeat(30_000)}\n${'b'.repeat(30_000)}`;
		const c = clip(text);
		expect(c.head.length + c.tail.length).toBeLessThanOrEqual(32_000);
		expect(c.head.startsWith('a')).toBe(true);
		expect(c.tail.endsWith('b')).toBe(true);
		expect(c.hiddenChars).toBeGreaterThan(0);
	});

	it('leaves 321 lines clipped, with one line hidden', () => {
		const c = clip(lines(321));
		expect(c.hiddenLines).toBe(1);
		expect(c.head.split('\n')).toHaveLength(80);
		expect(c.tail.split('\n')).toHaveLength(240);
	});

	it('does not cut a surrogate pair in two', () => {
		const text = '\u{1F600}'.repeat(1000);
		const c = clip(text, { maxChars: 1001 });
		for (const part of [c.head, c.tail]) expect(part.isWellFormed()).toBe(true);
		expect(c.hiddenChars).toBe(text.length - c.head.length - c.tail.length);
	});

	it('counts the line a character cut leaves whole after a line break as hidden', () => {
		const text = `${'a'.repeat(249)}\n${'b'.repeat(4)}\n${'c'.repeat(5000)}`;
		const c = clip(text, { maxChars: 1000 });
		expect(c.head.endsWith('\n')).toBe(true);
		expect(c.hiddenLines).toBe(1);
	});

	it('counts no hidden line for a text that ends in a line break and is only cut by characters', () => {
		const text = `${'x'.repeat(5000)}\n`;
		expect(clip(text, { maxChars: 1000 }).hiddenLines).toBe(0);
	});
});
