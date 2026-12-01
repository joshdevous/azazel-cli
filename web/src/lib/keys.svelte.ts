// The person's key bindings, kept on the server so every browser has them: action id to combo,
// '' for an action with no key. An action not listed keeps its default (src/lib/actions.ts).
import { api } from '$lib/api';
import type { Overrides } from '$lib/actions';

class Keys {
	map = $state.raw<Overrides>({});
	async load() {
		try {
			this.map = await api.keys();
		} catch {
			/* the defaults stay */
		}
	}
	/** Binds `id` to `combo` ('' unbinds); null puts back its default. */
	async set(id: string, combo: string | null) {
		const next = { ...this.map };
		if (combo === null) delete next[id];
		else next[id] = combo;
		this.map = await api.setKeys(next);
	}
}
export const keys = new Keys();
