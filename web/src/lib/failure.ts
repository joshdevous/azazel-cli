// What the page offers after a failed run, by the kind the server names. Plain words: what
// happened, and what can be done about it.
export type FailureAction = 'retry' | 'model' | 'compact';

export interface Recovery {
	hint?: string;
	actions: FailureAction[];
}

export function recovery(kind: string | undefined): Recovery {
	switch (kind) {
		case 'auth':
			return {
				hint: 'The sign-in was refused. Sign in again on the machine that runs azazel (azazel login), then retry.',
				actions: ['model', 'retry']
			};
		case 'rate_limit':
			return {
				hint: 'The provider is limiting requests. Wait a little, or use another model.',
				actions: ['retry', 'model']
			};
		case 'network':
			return { hint: 'The connection to the provider failed.', actions: ['retry'] };
		case 'context_too_long':
			return {
				hint: 'The conversation no longer fits the model. Compact it, then retry.',
				actions: ['compact', 'retry']
			};
		case 'provider':
			return { hint: 'The provider returned an error.', actions: ['retry', 'model'] };
		case 'tool_crash':
			return { hint: 'A tool crashed.', actions: ['retry'] };
		default:
			return { actions: ['retry'] };
	}
}

/** Minutes of silence in a busy turn before the page says so. */
export const SILENT_MS = 2 * 60_000;

/**
 * A turn is silent when the agent is busy, nothing waits on the user (an approval or a question
 * is a reason to be quiet) and no frame has arrived for `SILENT_MS`.
 */
export function isSilent(s: {
	busy: boolean;
	waiting: boolean;
	lastFrameAt: number;
	now: number;
}): boolean {
	return s.busy && !s.waiting && s.now - s.lastFrameAt > SILENT_MS;
}

/** Reads a tool output the server cut, range by range, and joins it. */
export async function fetchWhole(
	get: (
		offset: number
	) => Promise<{ offset: number; len: number; size: number; text: string } | null>
): Promise<string> {
	let text = '';
	let at = 0;
	for (;;) {
		const r = await get(at);
		if (!r) throw new Error('no answer');
		text += r.text;
		at = r.offset + r.len;
		if (at >= r.size || r.len === 0) return text;
	}
}
