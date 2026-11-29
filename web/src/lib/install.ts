// The install sheet: how to put the page on a phone's home screen, said for the browser in use.
// Browsers offer no common way to ask, so the steps are text; the page only decides which.
export type InstallKind = 'ios' | 'android-chrome' | 'android-firefox' | 'other';

export function installKind(userAgent: string, touchPoints: number): InstallKind {
	// An iPad asks for the desktop site and says it is a Mac; only its touch screen gives it away.
	if (/iPhone|iPad|iPod/.test(userAgent) || (/Macintosh/.test(userAgent) && touchPoints > 1))
		return 'ios';
	if (/Android/.test(userAgent))
		return /Firefox/.test(userAgent) ? 'android-firefox' : 'android-chrome';
	return 'other';
}

export function installSteps(kind: InstallKind): string[] {
	switch (kind) {
		case 'ios':
			return [
				'Open this page in Safari.',
				'Tap the Share button.',
				'Choose Add to Home Screen, then tap Add.'
			];
		case 'android-chrome':
			return [
				'Tap the menu (three dots) at the top right.',
				'Choose Install app, or Add to Home screen.',
				'Confirm with Install.'
			];
		case 'android-firefox':
			return ['Tap the menu (three dots).', 'Choose Install.', 'Confirm with Add to Home screen.'];
		default:
			return [
				'Open the browser menu.',
				'Look for Install, or Add to Home screen.',
				'Confirm, and open azazel from your home screen.'
			];
	}
}

export function shouldOfferInstall(s: { standalone: boolean; coarse: boolean; seen: boolean }) {
	return !s.standalone && s.coarse && !s.seen;
}

const KEY = 'azazel-install-seen';
export const installSeen = () => {
	try {
		return localStorage.getItem(KEY) === '1';
	} catch {
		return true; // nowhere to remember it: do not ask on every visit
	}
};
export const markInstallSeen = () => {
	try {
		localStorage.setItem(KEY, '1');
	} catch {
		/* asked again next time at worst */
	}
};

/** Opened from the home screen already (Safari's own flag, or the standard media query). */
export const isStandalone = () =>
	matchMedia('(display-mode: standalone)').matches ||
	(navigator as Navigator & { standalone?: boolean }).standalone === true;
