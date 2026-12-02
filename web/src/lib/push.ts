// Web push from this browser: registers the service worker and keeps one subscription per device.
import { api } from '$lib/api';

export const pushSupported = () =>
	typeof navigator !== 'undefined' &&
	'serviceWorker' in navigator &&
	typeof PushManager !== 'undefined' &&
	typeof Notification !== 'undefined';

/** Registers the worker; the page works without it. */
export async function registerWorker(): Promise<ServiceWorkerRegistration | null> {
	if (!('serviceWorker' in navigator)) return null;
	return navigator.serviceWorker.register('/sw.js', { scope: '/' }).catch(() => null);
}

function keyBytes(key: string): Uint8Array<ArrayBuffer> {
	const raw = atob(key.replace(/-/g, '+').replace(/_/g, '/'));
	return Uint8Array.from(raw, (c) => c.charCodeAt(0));
}

const same = (a: Uint8Array, b: Uint8Array) =>
	a.length === b.length && a.every((v, i) => v === b[i]);

/** Whether this device is subscribed; null when the server sends no push. */
export async function pushState(): Promise<boolean | null> {
	try {
		return (await api.pushState()).subscribed;
	} catch {
		return null;
	}
}

export async function enablePush(): Promise<boolean> {
	if (!pushSupported() || (await Notification.requestPermission()) !== 'granted') return false;
	await registerWorker();
	const reg = await navigator.serviceWorker.ready;
	const { key } = await api.pushState();
	const wanted = keyBytes(key);
	let sub = await reg.pushManager.getSubscription();
	// A subscription made for another server key is of no use: make a new one.
	const have = sub?.options.applicationServerKey;
	if (sub && have && !same(new Uint8Array(have), wanted)) {
		await sub.unsubscribe();
		sub = null;
	}
	sub ??= await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: wanted });
	await api.pushSubscribe(sub.endpoint);
	return true;
}

export async function disablePush(): Promise<void> {
	await api.pushUnsubscribe().catch(() => {});
	const reg = await navigator.serviceWorker?.getRegistration('/');
	await (await reg?.pushManager.getSubscription())?.unsubscribe();
}
