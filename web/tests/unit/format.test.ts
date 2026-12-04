import { describe, expect, it } from 'vitest';
import { browserName, cacheLeft } from '$lib/format';

describe('the cache clock', () => {
	it('counts whole minutes and seconds down and ends cold', () => {
		expect(cacheLeft(252)).toBe('4:12');
		expect(cacheLeft(251.9)).toBe('4:11');
		expect(cacheLeft(5)).toBe('0:05');
		expect(cacheLeft(3600)).toBe('60:00');
		expect(cacheLeft(0)).toBe('cold');
		expect(cacheLeft(-3)).toBe('cold');
	});
});

describe('the name of a signed-in browser', () => {
	it('names the browser and the system, and keeps what it does not know', () => {
		expect(
			browserName(
				'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36'
			)
		).toBe('Chrome on Windows');
		expect(
			browserName(
				'Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1'
			)
		).toBe('Safari on iPhone');
		expect(
			browserName('Mozilla/5.0 (X11; Linux x86_64; rv:133.0) Gecko/20100101 Firefox/133.0')
		).toBe('Firefox on Linux');
		expect(
			browserName(
				'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0'
			)
		).toBe('Edge on Windows');
		expect(browserName('curl/8.5.0')).toBe('curl/8.5.0');
		expect(browserName('  ')).toBe('Unknown browser');
	});
});
