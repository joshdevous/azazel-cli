import { cleanup, render } from '@testing-library/svelte';
import { afterEach, describe, expect, it } from 'vitest';
import Badge from '$lib/components/ui/badge/badge.svelte';
import Alert from '$lib/components/ui/alert/alert.svelte';

afterEach(cleanup);

// One red: `destructive` is the word and the mark, and a red box is a wash of it, never a solid fill.
describe('red words', () => {
	it('a destructive badge and alert write in destructive on a wash or a card', () => {
		const badge = render(Badge, { variant: 'destructive' }).container.firstElementChild;
		expect(badge?.className).toMatch(/(^|\s)text-destructive(\s|$)/);
		expect(badge?.className).not.toMatch(/(^|\s)bg-destructive(\s|$)/);
		cleanup();
		const alert = render(Alert, { variant: 'destructive' }).container.firstElementChild;
		expect(alert?.className).toMatch(/(^|\s)text-destructive(\s|$)/);
	});
});
