import { describe, expect, it } from 'vitest';
import { lineBreakOf } from '../../src/lib/code/cm';
import { mention } from '../../src/lib/uploads.svelte';

describe('editing', () => {
	it('finds the one line break a file uses and refuses mixed endings', () => {
		expect(lineBreakOf('a\nb\n')).toBe('\n');
		expect(lineBreakOf('a\r\nb\r\n')).toBe('\r\n');
		expect(lineBreakOf('a\r\nb\n')).toBeNull();
		expect(lineBreakOf('a\rb')).toBeNull();
		expect(lineBreakOf('one line')).toBe('\n');
	});
	it('quotes an uploaded path with spaces as the server reads mentions', () => {
		expect(mention('.azazel/uploads/a.png')).toBe('@.azazel/uploads/a.png');
		expect(mention('.azazel/uploads/a b.png')).toBe('@".azazel/uploads/a b.png"');
	});
});
