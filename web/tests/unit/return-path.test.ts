import { describe, expect, it } from 'vitest';
import { forgetReturn, rememberReturn, safeNext, takeReturn } from '$lib/return-path';

describe('where to go after signing in again', () => {
	it('takes a path of this site, with its query and fragment', () => {
		expect(safeNext('/s/abc123')).toBe('/s/abc123');
		expect(safeNext('/s/abc?x=1#top')).toBe('/s/abc?x=1#top');
		expect(safeNext('/')).toBe('/');
	});

	it('refuses everything that could leave the site', () => {
		for (const bad of [
			'https://evil.example/',
			'//evil.example/',
			'/\\evil.example',
			'\\evil.example',
			'/%2f/evil.example',
			'javascript:alert(1)',
			'  //evil.example',
			'/s/a\nb',
			'evil',
			'',
			null,
			undefined
		])
			expect(safeNext(bad as string | null | undefined), String(bad)).toBeNull();
	});

	it('remembers the path, once, and only for a while', () => {
		const m = new Map<string, string>();
		const store = {
			getItem: (k: string) => m.get(k) ?? null,
			setItem: (k: string, v: string) => void m.set(k, v),
			removeItem: (k: string) => void m.delete(k)
		};
		rememberReturn('/s/abc', store);
		expect(takeReturn(store)).toBe('/s/abc');
		expect(takeReturn(store)).toBeNull();
		rememberReturn('//evil.example', store); // never stored
		expect(takeReturn(store)).toBeNull();
		rememberReturn('/s/abc', store);
		forgetReturn(store);
		expect(takeReturn(store)).toBeNull();
		// Half an hour on, it is no longer where the person was heading.
		rememberReturn('/s/abc', store, () => 0);
		expect(takeReturn(store, () => 31 * 60_000)).toBeNull();
		rememberReturn('/s/abc', store, () => 0);
		expect(takeReturn(store, () => 60_000)).toBe('/s/abc');
	});
});
