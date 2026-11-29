import { describe, expect, it } from 'vitest';
import { installKind, installSteps, shouldOfferInstall } from '$lib/install';

const IPHONE =
	'Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1';
const IPAD_DESKTOP_UA =
	'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15';
const ANDROID_CHROME =
	'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0 Mobile Safari/537.36';
const ANDROID_FIREFOX = 'Mozilla/5.0 (Android 14; Mobile; rv:131.0) Gecko/131.0 Firefox/131.0';

describe('which browser is asking to be installed', () => {
	it('tells the phones apart', () => {
		expect(installKind(IPHONE, 5)).toBe('ios');
		expect(installKind(IPAD_DESKTOP_UA, 5)).toBe('ios'); // an iPad that says it is a Mac
		expect(installKind(IPAD_DESKTOP_UA, 0)).toBe('other');
		expect(installKind(ANDROID_CHROME, 5)).toBe('android-chrome');
		expect(installKind(ANDROID_FIREFOX, 5)).toBe('android-firefox');
		expect(installKind('Mozilla/5.0 (X11; Linux x86_64) Chrome/130', 0)).toBe('other');
	});
	it('has steps for each, and every step is a sentence', () => {
		for (const k of ['ios', 'android-chrome', 'android-firefox', 'other'] as const) {
			const steps = installSteps(k);
			expect(steps.length).toBeGreaterThanOrEqual(2);
			for (const s of steps) expect(s).toMatch(/\.$/);
		}
		expect(installSteps('ios').join(' ')).toContain('Add to Home Screen');
	});
});

describe('when the sheet is offered', () => {
	it('is once, on a phone, outside an installed app', () => {
		const base = { standalone: false, coarse: true, seen: false };
		expect(shouldOfferInstall(base)).toBe(true);
		expect(shouldOfferInstall({ ...base, standalone: true })).toBe(false);
		expect(shouldOfferInstall({ ...base, coarse: false })).toBe(false);
		expect(shouldOfferInstall({ ...base, seen: true })).toBe(false);
	});
});
