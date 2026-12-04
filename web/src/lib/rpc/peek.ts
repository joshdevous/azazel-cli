// What a session that is not on screen waits on, for the Needs you page: attach, read the requests
// still open, close. Nothing is answered here; the page answers through `oneShot`.
import { wsUrl } from '$lib/api';
import type { AnyFrame } from '$lib/protocol';
import { RpcClient } from './client';

export type Waiting =
	Extract<AnyFrame, { type: 'approval_request' }> | Extract<AnyFrame, { type: 'ui_request' }>;

/** The open requests of session `id`, oldest first; none when it cannot be reached in time. */
export function peekRequests(id: string, timeoutMs = 5000): Promise<Waiting[]> {
	return new Promise((resolve) => {
		const found = new Map<string, Waiting>();
		let done = false;
		let settle: ReturnType<typeof setTimeout> | undefined;
		const add = (f: AnyFrame) => {
			if (f.type === 'approval_request') found.set(f.request_id, f);
			else if (f.type === 'ui_request' && f.kind !== 'notify') found.set(f.request_id, f);
			else if (f.type === 'request_closed') found.delete(f.request_id);
		};
		const finish = () => {
			if (done) return;
			done = true;
			clearTimeout(timer);
			clearTimeout(settle);
			client.close();
			resolve([...found.values()]);
		};
		const client: RpcClient = new RpcClient({
			url: wsUrl(id),
			since: () => null,
			onFrame: add,
			onAttached: (a) => {
				for (const f of a.snapshot?.requests ?? []) add(f as AnyFrame);
				// A host may send the frames of open requests right after its answer to `attach`.
				settle = setTimeout(finish, 400);
			},
			onStatus: (s) => {
				if (s === 'ended' || s === 'unauthorized' || s === 'missing') finish();
			}
		});
		const timer = setTimeout(finish, timeoutMs);
		client.connect();
	});
}
