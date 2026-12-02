// Shows one fixed line when the server pings that a session needs you. The ping has no text and
// nothing is cached: the page itself always comes from the network.
self.addEventListener('push', (event) => {
	event.waitUntil(
		self.clients.matchAll({ type: 'window', includeUncontrolled: true }).then((tabs) => {
			// Quiet while a tab of the page is visible: the page shows it itself.
			if (tabs.some((t) => t.visibilityState === 'visible')) return;
			return self.registration.showNotification('azazel', {
				body: 'A session needs you.',
				tag: 'azazel-attention',
				icon: '/icon-192.png'
			});
		})
	);
});

self.addEventListener('notificationclick', (event) => {
	event.notification.close();
	event.waitUntil(
		self.clients.matchAll({ type: 'window', includeUncontrolled: true }).then((tabs) => {
			const open = tabs[0];
			return open ? open.focus() : self.clients.openWindow('/');
		})
	);
});
