import { describe, expect, it } from 'vitest';
import { fuzzy } from './source';

describe('fuzzy', () => {
	it('matches letters in order, ignoring case', () => {
		expect(fuzzy('mrs', 'src/Main.rs')).toBe(true);
		expect(fuzzy('srm', 'src/main.rs')).toBe(true);
		expect(fuzzy('zz', 'src/main.rs')).toBe(false);
		expect(fuzzy('sm', 'main.rs')).toBe(false);
	});
});
