import { describe, expect, it } from 'vitest';
import { Session } from '$lib/session/session.svelte';
import type { SocketLike, Timers } from '$lib/rpc/client';
import type { AnyFrame } from '$lib/protocol';

type Sent = Record<string, unknown>;

class Sock implements SocketLike {
	onopen = null;
	onmessage: SocketLike['onmessage'] = null;
	onclose: SocketLike['onclose'] = null;
	onerror = null;
	sent: Sent[] = [];
	/** Commands whose answer the test gives by hand. */
	held = new Set(['prompt', 'steer', 'follow_up']);
	constructor(private attached: object) {}
	send(d: string) {
		const c = JSON.parse(d) as Sent;
		this.sent.push(c);
		if (c.type === 'attach') this.answer(c.id, this.attached);
		else if (!this.held.has(c.type as string)) this.answer(c.id, null);
	}
	close() {}
	answer(id: unknown, data: unknown) {
		this.recv({ type: 'response', id, success: true, data });
	}
	recv(o: object) {
		this.onmessage?.({ data: JSON.stringify(o) });
	}
	drop() {
		this.onclose?.({ code: 1006 });
	}
	hello() {
		this.recv({ type: 'hello', protocol: 1, version: 'x' });
	}
	last(type: string) {
		return this.sent.filter((c) => c.type === type).at(-1);
	}
}

function harness(...attaches: object[]) {
	const sockets: Sock[] = [];
	const due: (() => void)[] = [];
	const timers: Timers = {
		setTimeout: (fn) => (due.push(fn), due.length),
		clearTimeout: () => {},
		now: () => 0
	};
	const base = { host: 'h', pid: 1, session_id: 's', session_file: 'f' };
	const session = new Session({
		id: 's',
		url: 'ws://x/api/ws/s',
		sync: true,
		timers,
		factory: () => {
			const s = new Sock({
				...base,
				...(attaches[Math.min(sockets.length, attaches.length - 1)] ?? {})
			});
			sockets.push(s);
			return s;
		}
	});
	session.start();
	const open = async (n: number) => {
		sockets[n].hello();
		await Promise.resolve();
	};
	/** The socket dies; the page connects again and attaches. */
	const reconnect = async () => {
		sockets.at(-1)!.drop();
		due.splice(0).at(-1)?.();
		await open(sockets.length - 1);
	};
	return { session, sockets, open, reconnect };
}

const users = (s: Session) => s.model.items.filter((i) => i.kind === 'user');
const echo = (at: number, text: string, request_id: string, kind = 'prompt') =>
	({ type: 'user_input', kind, text, request_id, at }) as unknown as AnyFrame;
const newer = { cursor: 50, epoch: 'e1', last_at: 40 };

describe('a Session after the connection drops', () => {
	it('shows input sent as the socket dropped once, whichever of the answer and the replay comes first', async () => {
		for (const replayFirst of [true, false]) {
			const h = harness(newer);
			await h.open(0);
			expect(h.session.status).toBe('open');
			const sending = h.session.prompt('hello');
			const first = h.sockets[0].last('prompt')!;
			await h.reconnect();
			const second = h.sockets[1];
			const again = await vi_waitFor(() => second.last('prompt'));
			expect(again.request_id).toBe(first.request_id);
			const replay = () => second.recv(echo(41, 'hello', again.request_id as string));
			if (replayFirst) replay();
			second.answer(again.id, null);
			await sending;
			if (!replayFirst) replay();
			expect(users(h.session), `replay first: ${replayFirst}`).toHaveLength(1);
			h.session.stop();
		}
	});

	it('resends a steer or follow-up only to a host that numbers its frames, and a prompt to any', async () => {
		for (const [epoch, steer] of [
			['e1', true],
			[undefined, false]
		] as const) {
			const h = harness(
				{ cursor: 50, epoch, last_at: epoch ? 40 : undefined },
				{ cursor: 60, epoch }
			);
			await h.open(0);
			h.sockets[0].recv({ type: 'agent_start', agent: 'lead', at: 61 });
			expect(h.session.busy).toBe(true);
			const sending = h.session.prompt('careful').catch((e: Error) => e);
			expect(h.sockets[0].last('steer')).toBeDefined();
			await h.reconnect();
			if (steer) {
				const again = await vi_waitFor(() => h.sockets[1].last('steer'));
				h.sockets[1].answer(again.id, null);
				expect(await sending).toBeUndefined();
			} else {
				// An older host does not take a steer once: it is not sent again.
				expect(await sending).toBeInstanceOf(Error);
				expect(h.sockets[1].last('steer')).toBeUndefined();
			}
			h.session.stop();
		}
	});

	it('keeps frames the old log numbered out of a restarted host, and takes its frames from 0', async () => {
		const h = harness(newer, { cursor: 0, epoch: 'e2' });
		await h.open(0);
		h.sockets[0].recv({ type: 'turn_start', agent: 'lead', turn: 1, at: 45 });
		expect(h.session.model.lastAt).toBe(45);
		await h.reconnect();
		expect(h.session.attached?.epoch).toBe('e2');
		expect(h.session.model.lastAt).toBeNull();
		// The first frame of the new log is at 0, below the old lastAt, and is applied.
		h.sockets[1].recv({ type: 'agent_start', agent: 'lead', at: 0 });
		expect(h.session.busy).toBe(true);
		h.session.stop();
	});

	it('lets the frame at the cursor of an older host through', async () => {
		const h = harness({ cursor: 100 });
		await h.open(0);
		h.sockets[0].recv({ type: 'agent_start', agent: 'lead', at: 100 });
		expect(h.session.busy).toBe(true);
		h.session.stop();
	});
});

/** Waits (real microtasks and timers) until `get` has a value. */
async function vi_waitFor<T>(get: () => T | undefined): Promise<T> {
	for (let i = 0; i < 100; i++) {
		const v = get();
		if (v !== undefined) return v;
		await new Promise((r) => setTimeout(r, 20));
	}
	throw new Error('never happened');
}
