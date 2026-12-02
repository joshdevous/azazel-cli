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
