import { expect, it } from 'vitest';
import { quiet } from '$lib/quiet';

it('is quiet when one tab is visible, speaks when none is', () => {
	expect(quiet([{ visibilityState: 'hidden' }, { visibilityState: 'visible' }])).toBe(true);
	expect(quiet([{ visibilityState: 'hidden' }])).toBe(false);
	expect(quiet([])).toBe(false);
});
