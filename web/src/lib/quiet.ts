// The service worker stays quiet while any tab of the page is visible: the page shows it itself.
export function quiet(tabs: { visibilityState: string }[]): boolean {
	return tabs.some((t) => t.visibilityState === 'visible');
}
