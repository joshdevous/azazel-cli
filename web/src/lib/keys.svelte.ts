// The person's key bindings, kept on the server so every browser has them: action id to combo,
// '' for an action with no key. An action not listed keeps its default (src/lib/actions.ts).
import { api } from '$lib/api';
import { cleanOverrides, type Overrides } from '$lib/actions';

class Keys {
	map = $state.raw<Overrides>({});
	loaded = $state(false);
	async load() {
		try {
			this.map = cleanOverrides(await api.keys());
			this.loaded = true;
		} catch {
			/* the defaults stay, and nothing is written until the stored ones have been read */
		}
	}
	/**
	 * Changes some bindings in one write: a combo sets one, '' leaves an action without a key, null
	 * puts back its default. The server applies each entry to what it holds, so a page with an old
	 * copy cannot erase what another device set.
	 */
	async patch(changes: Record<string, string | null>) {
		if (!this.loaded) await this.load();
		if (!this.loaded) throw new Error('The key bindings could not be read from the computer.');
		this.map = cleanOverrides(await api.setKeys(changes));
	}
}
export const keys = new Keys();
