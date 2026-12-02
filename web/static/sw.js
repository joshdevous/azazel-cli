// Shows one fixed line when the server pings that a session needs you. The ping has no text and
// nothing is cached: the page itself always comes from the network.
self.addEventListener('push', (event) => {
	event.waitUntil(
		self.clients.matchAll({ type: 'window', includeUncontrolled: true }).then((tabs) => {
			// A push must show something (browsers punish silent ones). While a tab of the page is
			// visible the page shows it itself, so the notice is closed at once.
			const seen = tabs.some((t) => t.visibilityState === 'visible');
			return self.registration
				.showNotification('azazel', {
					body: 'A session needs you.',
					tag: 'azazel-attention',
					icon: '/icon-192.png',
					silent: seen
				})
				.then(() => (seen ? self.registration.getNotifications({ tag: 'azazel-attention' }) : []))
				.then((list) => list.forEach((n) => n.close()));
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
