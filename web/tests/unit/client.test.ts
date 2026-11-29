import { describe, expect, it } from 'vitest';
import {
	backoffMs,
	offlineNow,
	steadyMs,
	RpcClient,
	type SocketLike,
	type Status,
	type Timers
} from '$lib/rpc/client';
import type { AnyFrame } from '$lib/protocol';

class FakeSocket implements SocketLike {
	onopen = null;
	onmessage: SocketLike['onmessage'] = null;
	onclose: SocketLike['onclose'] = null;
	onerror = null;
	sent: Record<string, unknown>[] = [];
	closed = false;
	send(d: string) {
		this.sent.push(JSON.parse(d));
	}
	close() {
		this.closed = true;
	}
	recv(o: object) {
		this.onmessage?.({ data: JSON.stringify(o) });
	}
	drop(code = 1006) {
		this.onclose?.({ code });
	}
}

function harness(since: () => { at: number; epoch?: string } | null = () => null) {
	const sockets: FakeSocket[] = [];
	const timeouts: { fn: () => void; ms: number; id: number }[] = [];
	let nextId = 0;
	const clock = { now: 0 };
	const timers: Timers = {
		setTimeout: (fn, ms) => {
			timeouts.push({ fn, ms, id: ++nextId });
			return nextId;
		},
		clearTimeout: (id) => {
			const at = timeouts.findIndex((t) => t.id === id);
			if (at >= 0) timeouts.splice(at, 1);
		},
		now: () => clock.now
	};
	const statuses: Status[] = [];
	const frames: AnyFrame[] = [];
	const versions: string[] = [];
	const attached: { resync: boolean; gap?: boolean }[] = [];
	const client = new RpcClient({
		url: 'ws://x/api/ws/s1',
		since,
		factory: () => {
			const s = new FakeSocket();
			sockets.push(s);
			return s;
		},
		timers,
		backoff: (n) => 100 * 2 ** n,
		onFrame: (f) => frames.push(f),
		onHello: (v) => versions.push(v),
		onAttached: (a, resync) => attached.push({ resync, gap: a.gap }),
		onStatus: (s) => statuses.push(s)
	});
	const hello = (s: FakeSocket) => s.recv({ type: 'hello', protocol: 1, version: 'x' });
	const accept = (s: FakeSocket, data: object = { cursor: 5 }) => {
		const attach = s.sent.at(-1)!;
		s.recv({
			type: 'response',
			id: attach.id,
			success: true,
			data: { host: 'h', pid: 1, session_id: 's', session_file: 'f', ...data }
		});
	};
	return { client, sockets, timeouts, statuses, frames, attached, versions, hello, accept, clock };
}

describe('reconnect', () => {
	it('reports the host version on every connection, the reset and gap path included', () => {
		const h = harness();
		h.client.connect();
		h.hello(h.sockets[0]);
		h.accept(h.sockets[0]);
		h.sockets[0].recv({ type: 'gap' });
		h.hello(h.sockets[1]);
		expect(h.versions).toEqual(['x', 'x']);
	});

	it('does not let the grace timer replace the reason an attach was refused', () => {
		const h = harness();
		h.client.connect();
		h.client.reset();
		h.hello(h.sockets[1]);
		const attach = h.sockets[1].sent.at(-1)!;
		h.sockets[1].recv({
			type: 'response',
			id: attach.id,
			success: false,
			error: 'No such session'
		});
		expect(h.client.status).toBe('closed');
		expect(h.timeouts).toEqual([]);
	});

	it('opens one socket for two nudges', () => {
		const h = harness();
		h.client.connect();
		h.sockets[0].drop();
		h.client.nudge();
		h.client.nudge();
		expect(h.sockets).toHaveLength(2);
	});

	it('settles the commands it held when it is closed', async () => {
		const h = harness();
		h.client.connect();
		h.hello(h.sockets[0]);
		h.accept(h.sockets[0]);
		const settled: string[] = [];
		const p = h.client.send({ type: 'abort' }).catch((e) => settled.push(e.code));
		h.sockets[0].drop();
		h.client.close();
		await p;
		expect(settled).toEqual(['disconnected']);
	});

	it('attaches after hello and routes responses to the command that asked', async () => {
		const h = harness();
		h.client.connect();
		h.hello(h.sockets[0]);
		expect(h.sockets[0].sent[0]).toMatchObject({ type: 'attach' });
		h.accept(h.sockets[0]);
		expect(h.client.status).toBe('open');

		const p = h.client.send({ type: 'get_state' });
		const cmd = h.sockets[0].sent.at(-1)!;
		h.sockets[0].recv({ type: 'response', id: cmd.id, success: true, data: { busy: false } });
		await expect(p).resolves.toEqual({ busy: false });

		const bad = h.client.send({ type: 'abort' });
		h.sockets[0].recv({
			type: 'response',
			id: h.sockets[0].sent.at(-1)!.id,
			success: false,
			error: 'A view link cannot send `abort`.',
			code: 'refused'
		});
		await expect(bad).rejects.toMatchObject({
			message: expect.stringContaining('view link'),
			code: 'refused'
		});
	});

	it('comes back after a drop with backoff and asks only for what it missed', () => {
		let seen: number | null = null;
		const h = harness(() => (seen === null ? null : { at: seen }));
		h.client.connect();
		h.hello(h.sockets[0]);
		h.accept(h.sockets[0]);
		expect(h.attached[0].resync).toBe(true); // first connect builds from the snapshot

		h.sockets[0].recv({ type: 'idle', agent: 'lead', stop: 'stop', at: 17 });
		seen = 17;
		h.sockets[0].drop();
		expect(h.client.status).toBe('reconnecting');
		expect(h.timeouts.at(-1)!.ms).toBe(100);
		h.timeouts.at(-1)!.fn();
		h.hello(h.sockets[1]);
		expect(h.sockets[1].sent[0]).toMatchObject({ type: 'attach', since: 17 });
		h.accept(h.sockets[1], { cursor: 20 });
		expect(h.attached[1].resync).toBe(false);

		// Success resets the ladder; failures without success climb it.
		h.clock.now += 6000; // a socket that stayed open is a real connection
		h.sockets[1].drop();
		expect(h.timeouts.at(-1)!.ms).toBe(100);
		h.timeouts.at(-1)!.fn();
		h.sockets[2].drop();
		expect(h.timeouts.at(-1)!.ms).toBe(200);
	});

	it('rebuilds from the snapshot when the host says the cursor is unknown', () => {
		const h = harness(() => ({ at: 99 }));
		h.client.connect();
		h.hello(h.sockets[0]);
		h.accept(h.sockets[0], { cursor: 3, gap: true });
		expect(h.attached[0]).toEqual({ resync: true, gap: true });
	});

	it('fails commands in flight when the socket drops', async () => {
		const h = harness();
		h.client.connect();
		h.hello(h.sockets[0]);
		h.accept(h.sockets[0]);
		const p = h.client.send({ type: 'get_state' });
		h.sockets[0].drop();
		h.clock.now += 15_000;
		h.timeouts.find((t) => t.ms === 15_000)!.fn(); // the grace is over: the page is offline
		await expect(p).rejects.toThrow('Connection lost');
		await expect(h.client.send({ type: 'get_state' })).rejects.toThrow('Not connected');
	});

	it('marks a command lost with the socket as disconnected, so a caller can check what the host did', async () => {
		const h = harness();
		h.client.connect();
		h.hello(h.sockets[0]);
		h.accept(h.sockets[0]);
		const p = h.client.send({ type: 'handoff' });
		h.client.reset();
		h.hello(h.sockets[1]);
		h.accept(h.sockets[1]); // back: the caller may now check what the host did
		await expect(p).rejects.toMatchObject({ code: 'disconnected' });
	});

	it('does not retry when signed out or the session is gone, and resumes at once after 4408', () => {
		const h = harness();
		h.client.connect();
		h.sockets[0].drop(4401);
		expect(h.client.status).toBe('unauthorized');
		expect(h.timeouts).toHaveLength(0);

		const g = harness();
		g.client.connect();
		g.sockets[0].drop(4404);
		expect(g.client.status).toBe('missing');

		const s = harness();
		s.client.connect();
		s.sockets[0].drop(4408);
		expect(s.timeouts.at(-1)!.ms).toBe(0);
	});

	it('ignores late messages from a socket it replaced and stays closed once closed', () => {
		const h = harness();
		h.client.connect();
		h.hello(h.sockets[0]);
		h.accept(h.sockets[0]);
		h.client.reset();
		expect(h.sockets).toHaveLength(2);
		h.sockets[0].recv({ type: 'idle', agent: 'lead', stop: 'stop' });
		expect(h.frames).toHaveLength(0);
		h.client.close();
		h.sockets[1].drop();
		expect(h.timeouts).toHaveLength(0);
		expect(h.client.status).toBe('closed');
	});

	it('keeps climbing the ladder when a host attaches and drops at once', () => {
		const h = harness();
		h.client.connect();
		const waits: number[] = [];
		for (let i = 0; i < 3; i++) {
			h.hello(h.sockets[i]);
			h.accept(h.sockets[i]);
			h.sockets[i].drop();
			waits.push(h.timeouts.at(-1)!.ms);
			h.timeouts.at(-1)!.fn();
		}
		expect(waits).toEqual([100, 200, 400]);
	});

	it('says offline after repeated failures, keeps retrying, and retryNow connects at once', () => {
		const h = harness();
		h.client.connect();
		for (let i = 0; i < 7; i++) {
			h.clock.now += 1_000;
			h.sockets.at(-1)!.drop();
			h.timeouts.at(-1)!.fn();
		}
		expect(h.client.status).toBe('offline');
		h.sockets.at(-1)!.drop();
		expect(h.timeouts.at(-1)!.ms).toBeGreaterThan(0); // still retrying
		const before = h.sockets.length;
		h.client.retryNow();
		expect(h.sockets.length).toBe(before + 1);
		expect(h.client.status).toBe('connecting');
	});

	it('replaces a socket that never gets to attach', () => {
		const h = harness();
		h.client.connect();
		const dog = h.timeouts.find((t) => t.ms === 10_000)!;
		dog.fn();
		expect(h.sockets[0].closed).toBe(true);
		expect(h.client.status).toBe('reconnecting');
	});

	it('rebuilds when the host numbers its frames under another epoch, and sends the epoch it knew', () => {
		const h = harness(() => ({ at: 40, epoch: 'old' }));
		h.client.connect();
		h.hello(h.sockets[0]);
		expect(h.sockets[0].sent[0]).toMatchObject({ type: 'attach', since: 40, epoch: 'old' });
		h.accept(h.sockets[0], { cursor: 7, epoch: 'new' });
		expect(h.attached[0].resync).toBe(true);
	});

	it('attaches again when the host says it dropped frames meant for this page', () => {
		const h = harness(() => ({ at: 3 }));
		h.client.connect();
		h.hello(h.sockets[0]);
		h.accept(h.sockets[0]);
		h.sockets[0].recv({ type: 'gap' });
		expect(h.sockets).toHaveLength(2);
		expect(h.frames).toHaveLength(0);
	});

	it('probe answers true on a reply and replaces the socket when the host stays silent', async () => {
		const h = harness();
		h.client.connect();
		h.hello(h.sockets[0]);
		h.accept(h.sockets[0]);
		const ok = h.client.probe();
		const ping = h.sockets[0].sent.at(-1)!;
		expect(ping).toMatchObject({ type: 'ping' });
		h.sockets[0].recv({ type: 'response', id: ping.id, success: true, data: null });
		await expect(ok).resolves.toBe(true);

		h.clock.now += 5000;
		const dead = h.client.probe(4000);
		h.timeouts.find((t) => t.ms === 4000)!.fn();
		await expect(dead).resolves.toBe(false);
		expect(h.sockets).toHaveLength(2);
	});

	it('backoff grows, is capped and is jittered', () => {
		expect(backoffMs(3, () => 0.5)).toBe(1200);
		expect(backoffMs(20, () => 0.5)).toBe(7500);
		expect(backoffMs(20, () => 1)).toBe(15000);
		expect(backoffMs(2, () => 0)).toBe(250); // never a hammering retry
		expect(backoffMs(2, () => 0.2)).toBeLessThan(backoffMs(2, () => 1));
	});

	it('retries at a steady 15 s, give or take a fifth, once the page says offline', () => {
		expect(steadyMs(() => 0)).toBe(12_000);
		expect(steadyMs(() => 0.5)).toBe(15_000);
		expect(steadyMs(() => 1)).toBe(18_000);
		const h = harness();
		h.client.connect();
		for (let i = 0; i < 8; i++) {
			h.clock.now += 1_000;
			h.sockets.at(-1)!.drop();
			if (i < 7) h.timeouts.at(-1)!.fn();
		}
		expect(h.client.status).toBe('offline');
		const wait = h.timeouts.at(-1)!.ms;
		expect(wait).toBeGreaterThanOrEqual(12_000);
		expect(wait).toBeLessThanOrEqual(18_000);
	});

	it('probes after 30 s of silence, not after up to 60', async () => {
		const h = harness();
		h.client.connect();
		h.hello(h.sockets[0]);
		h.accept(h.sockets[0]);
		const check = h.timeouts.find((t) => t.ms === 30_000)!;
		h.clock.now += 10_000;
		h.sockets[0].recv({ type: 'idle', agent: 'lead', stop: 'stop' });
		h.clock.now += 20_000; // 20 s since the last frame
		check.fn();
		// Too early to probe: it looks again when the silence will have lasted 30 s.
		expect(h.sockets[0].sent.some((c) => c.type === 'ping')).toBe(false);
		expect(h.timeouts.some((t) => t.ms === 10_000)).toBe(true);
		h.clock.now += 10_000;
		h.timeouts
			.filter((t) => t.ms === 10_000)
			.at(-1)!
			.fn();
		expect(h.sockets[0].sent.at(-1)).toMatchObject({ type: 'ping' });
	});

	it('forgets a stale attach when the handshake times out, and stops the watchdog when attach is refused', () => {
		const h = harness();
		h.client.connect();
		h.hello(h.sockets[0]);
		const attach = h.sockets[0].sent[0];
		h.timeouts.find((t) => t.ms === 10_000)!.fn();
		// A late answer from the abandoned socket must change nothing.
		h.sockets[0].recv({ type: 'response', id: attach.id, success: true, data: { cursor: 1 } });
		expect(h.attached).toHaveLength(0);

		const g = harness();
		g.client.connect();
		g.hello(g.sockets[0]);
		g.sockets[0].recv({
			type: 'response',
			id: g.sockets[0].sent[0].id,
			success: false,
			error: 'no'
		});
		expect(g.client.status).toBe('closed');
		expect(g.timeouts.some((t) => t.ms === 10_000)).toBe(false);
	});
});

describe('the offline grace', () => {
	it('says offline after 3 failures and 5 s, or after 15 s whatever the attempts did', () => {
		expect(offlineNow(3, 4_999)).toBe(false);
		expect(offlineNow(3, 5_000)).toBe(true);
		expect(offlineNow(2, 14_999)).toBe(false);
		expect(offlineNow(1, 15_000)).toBe(true);
		expect(offlineNow(0, 0)).toBe(false);
	});

	/** Fires the timer that was set for `ms`, with the clock moved there. */
	const wait = (h: ReturnType<typeof harness>, ms: number) => {
		h.clock.now += ms;
		h.timeouts.find((t) => t.ms === ms)!.fn();
	};
	const failTimes = (h: ReturnType<typeof harness>, n: number) => {
		for (let i = 0; i < n; i++) {
			h.sockets.at(-1)!.drop();
			if (i < n - 1) h.timeouts.at(-1)!.fn();
		}
	};

	it('stays "reconnecting" through quick failures, then turns offline when the grace has passed', () => {
		const h = harness();
		h.client.connect();
		failTimes(h, 3);
		expect(h.client.status).toBe('reconnecting');
		wait(h, 5_000);
		expect(h.client.status).toBe('offline');
	});

	it('turns offline after 15 s even when only one attempt failed', () => {
		const h = harness();
		h.client.connect();
		failTimes(h, 1);
		expect(h.client.status).toBe('reconnecting');
		wait(h, 15_000);
		expect(h.client.status).toBe('offline');
	});

	it('starts the grace over when the page is nudged (focus, visible, online)', () => {
		const h = harness();
		h.client.connect();
		failTimes(h, 3);
		wait(h, 5_000);
		expect(h.client.status).toBe('offline');
		h.client.nudge();
		expect(h.client.status).toBe('reconnecting');
		// The ladder starts from its first step again.
		h.sockets.at(-1)!.drop();
		expect(h.timeouts.at(-1)!.ms).toBe(100);
	});

	it('holds the error of a command that died with the socket until the page is offline or back', async () => {
		const h = harness();
		h.client.connect();
		h.hello(h.sockets[0]);
		h.accept(h.sockets[0]);
		const settled: string[] = [];
		const p = h.client.send({ type: 'abort' }).catch((e) => settled.push(e.code));
		h.sockets[0].drop();
		await Promise.resolve();
		expect(settled).toEqual([]);
		h.timeouts.at(-1)!.fn();
		h.hello(h.sockets[1]);
		h.accept(h.sockets[1]);
		await p;
		expect(settled).toEqual(['disconnected']);

		const q = h.client.send({ type: 'abort' }).catch((e) => settled.push(e.code));
		h.sockets[1].drop();
		wait(h, 15_000);
		await q;
		expect(settled).toEqual(['disconnected', 'disconnected']);
		expect(h.client.status).toBe('offline');
	});
});
