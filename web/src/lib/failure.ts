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
				hint: 'The provider is limiting requests, or the usage allowance is used up. A limit can last hours or days; another model may answer now.',
				actions: ['model', 'retry']
			};
		case 'network':
			return { hint: 'The connection to the provider failed.', actions: ['retry'] };
		case 'context_too_long':
			return {
				hint: 'The conversation no longer fits the model, and compacting did not help. Use a model with a larger window, or rewind to an earlier message.',
				actions: ['model']
			};
		case 'compaction':
			return {
				hint: 'Compacting the conversation failed.',
				actions: ['compact', 'model']
			};
		case 'provider':
			return { hint: 'The provider returned an error.', actions: ['retry', 'model'] };
		default:
			return { actions: ['retry'] };
	}
}

/** Time of silence in a busy turn before the page says so. */
export const SILENT_MS = 3 * 60_000;

/**
 * A turn is silent when the agent is busy with the socket open, nothing waits on the user (an
 * approval or a question) and no tool runs (a build is quiet), and no frame has arrived, nor the
 * turn begun, for `SILENT_MS`. A provider that sends nothing is ended by `retry.stall_secs`
 * (120 s) with a frame of its own, so this note is for what that does not catch.
 */
export function isSilent(s: {
	busy: boolean;
	open: boolean;
	waiting: boolean;
	toolRunning: boolean;
	lastFrameAt: number;
	busySince: number;
	now: number;
}): boolean {
	const since = Math.max(s.lastFrameAt, s.busySince);
	return s.busy && s.open && !s.waiting && !s.toolRunning && s.now - since > SILENT_MS;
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
