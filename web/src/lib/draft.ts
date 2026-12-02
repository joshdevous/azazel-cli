// The text of a message that was typed and not sent, kept per session in this browser so that a reload
// (an upgrade of the server, a phone that dropped the page) brings it back.
const key = (id: string) => `azazel-draft:${id}`;

type Keep = Pick<Storage, 'getItem' | 'setItem' | 'removeItem'>;
const here = (): Keep | null => {
	try {
		return localStorage;
	} catch {
		return null;
	}
};

export function loadDraft(id: string, keep: Keep | null = here()): string {
	try {
		return keep?.getItem(key(id)) ?? '';
	} catch {
		return '';
	}
}

/** Keeps `text`; an empty one clears the draft. */
export function saveDraft(id: string, text: string, keep: Keep | null = here()) {
	try {
		if (text) keep?.setItem(key(id), text);
		else keep?.removeItem(key(id));
	} catch {
		/* private mode or a full store: the draft lasts for this page */
	}
}
