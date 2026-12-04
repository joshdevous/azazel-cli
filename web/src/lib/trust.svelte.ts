// Starting a session in a folder nobody trusted, on a server nobody sits at (`azazel serve`): the
// server answers `needs_trust`, the page asks, and a yes sends the request again with `trust: true`.
// With `azazel remote` the terminal there is asked instead and this never opens.
import { api, ApiError } from '$lib/api';
import { newId } from '$lib/ids';
import type { NewSession } from '$lib/protocol';

class Trust {
	/** The question on screen: the folder when the caller knows it, and the server's reason. */
	asking = $state<{ folder: string | null; why: string } | null>(null);
	private settle: ((yes: boolean) => void) | null = null;

	ask(folder: string | null, why: string): Promise<boolean> {
		this.settle?.(false);
		this.asking = { folder, why };
		return new Promise((done) => (this.settle = done));
	}
	answer(yes: boolean) {
		this.asking = null;
		this.settle?.(yes);
		this.settle = null;
	}
}
export const trust = new Trust();

/**
 * `api.start`, asking first when the folder is not trusted. Returns the session's id, or null when
 * the person said "Not now": nothing was started.
 */
export async function startSession(body: NewSession, folder?: string): Promise<string | null> {
	try {
		return await api.start(body);
	} catch (e) {
		if (!(e instanceof ApiError) || !e.extra.needsTrust) throw e;
		if (!(await trust.ask(folder ?? body.cwd ?? null, e.message))) return null;
		// The refusal was final for that request id; the confirmed one is a new request.
		return await api.start({ ...body, trust: true, request_id: newId() });
	}
}
