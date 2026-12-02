import { describe, expect, it } from 'vitest';
import { lineBreakOf } from '../../src/lib/code/cm';
import { textMatchesHash } from '../../src/lib/code/disk';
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
	it('quotes every path the bare mention form would cut short', () => {
		expect(mention('.azazel/uploads/a@b.txt')).toBe('@".azazel/uploads/a@b.txt"');
		expect(mention('.azazel/uploads/photo(1).jpg')).toBe('@".azazel/uploads/photo(1).jpg"');
		expect(mention('notes.')).toBe('@"notes."');
		const win = String.raw`C:\Users\me\My Docs\a.png`;
		expect(mention(win)).toBe(`@"${win}"`);
		expect(mention('/home/me/project/.azazel/uploads/a-b_1.png')).toBe(
			'@/home/me/project/.azazel/uploads/a-b_1.png'
		);
	});
	it('trusts the received text only when it hashes to the sha256 of the file', async () => {
		// sha256 of "hello" and a newline
		const sha = '5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03';
		expect(await textMatchesHash('hello\n', sha)).toBe(true);
		expect(await textMatchesHash('[redacted:key]\n', sha)).toBe(false);
		expect(await textMatchesHash('hello\n', undefined)).toBe(false);
	});
});
