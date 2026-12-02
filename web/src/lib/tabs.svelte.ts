import { SvelteSet } from 'svelte/reactivity';
// Tabs of this page that share one browser profile: they tell each other about sign-in and sign-out and
// about the draft of a session, and one of them owns what must happen once (notifications, sounds).
type Message = { type: 'auth'; state: 'in' | 'out' } | { type: 'draft'; id: string; text: string };

type Locks = Pick<LockManager, 'request'>;

export class Tabs {
	/** This tab is the one that raises notifications and plays sounds. */
	owner = $state(false);
	private channel: BroadcastChannel | null = null;
	private onAuth = new SvelteSet<(state: 'in' | 'out') => void>();
	private onDraft = new SvelteSet<(id: string, text: string) => void>();

	/**
	 * Opens the channel and queues for the ownership. The browser holds the lock for as long as the tab
	 * lives and hands it to the next waiting tab when this one closes or crashes, so no heartbeat is needed.
	 * Without Web Locks or BroadcastChannel a tab acts alone and owns itself.
	 */
	start(
		make: ((name: string) => BroadcastChannel) | null = typeof BroadcastChannel === 'undefined'
			? null
			: (n) => new BroadcastChannel(n),
		locks: Locks | null = typeof navigator === 'undefined' ? null : (navigator.locks ?? null)
	) {
		this.stop();
		this.channel = make?.('azazel-tabs') ?? null;
		if (this.channel) {
			this.channel.onmessage = (e: MessageEvent<Message>) => {
				const m = e.data;
				if (m?.type === 'auth') this.onAuth.forEach((f) => f(m.state));
				else if (m?.type === 'draft' && typeof m.id === 'string' && typeof m.text === 'string')
					this.onDraft.forEach((f) => f(m.id, m.text));
			};
		}
		if (this.channel && locks) {
			void locks
				.request(
					'azazel-attention-owner',
					() =>
						new Promise<void>((release) => {
							this.owner = true;
							this.release = release;
						})
				)
				.catch(() => (this.owner = true));
		} else this.owner = true;
	}
	private release: (() => void) | null = null;

	stop() {
		this.release?.();
		this.release = null;
		this.channel?.close();
		this.channel = null;
		this.owner = false;
	}

	private send(m: Message) {
		try {
			this.channel?.postMessage(m);
		} catch {
			/* a closed channel: the other tabs find out when they reload */
		}
	}
	announceAuth(state: 'in' | 'out') {
		this.send({ type: 'auth', state });
	}
	shareDraft(id: string, text: string) {
		this.send({ type: 'draft', id, text });
	}
	/** Calls `f` when another tab signs in or out; returns the way to stop. */
	watchAuth(f: (state: 'in' | 'out') => void) {
		this.onAuth.add(f);
		return () => this.onAuth.delete(f);
	}
	/** Calls `f` when another tab changes the draft of a session; returns the way to stop. */
	watchDraft(f: (id: string, text: string) => void) {
		this.onDraft.add(f);
		return () => this.onDraft.delete(f);
	}
}

export const tabs = new Tabs();
