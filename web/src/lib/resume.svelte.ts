// The resume picker: whether it is open, and going on with an earlier session in the background.
import { entryHref } from '$lib/search';
import { goto } from '$app/navigation';
import { app } from '$lib/app.svelte';
import { startSession } from '$lib/trust.svelte';
import { sessions } from '$lib/sessions.svelte';
import { newId } from '$lib/ids';

class Resume {
	open = $state(false);

	/** Going on with a session starts a background session: a control device, on a server that can. */
	get available() {
		return app.me?.access === 'control' && !!app.me?.can_start;
	}
	show() {
		this.open = true;
	}
	close() {
		this.open = false;
	}
	/**
	 * Continues the saved session `id` in a background session and opens it. When one has it open
	 * already, the server answers with that one. An untrusted folder is asked about first; "Not
	 * now" leaves the picker as it was.
	 */
	async continueWith(id: string, entry?: string) {
		const host = await startSession({ resume: id, request_id: newId() });
		if (host === null) return;
		this.close();
		void sessions.refresh();
		await goto(entryHref(host, entry));
	}
}
export const resume = new Resume();
