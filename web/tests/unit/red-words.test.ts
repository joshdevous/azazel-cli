import { cleanup, render } from '@testing-library/svelte';
import { afterEach, describe, expect, it } from 'vitest';
import Badge from '$lib/components/ui/badge/badge.svelte';
import Alert from '$lib/components/ui/alert/alert.svelte';

afterEach(cleanup);

// Red as words reads at 4.5:1 on every surface; `destructive` is the fill and the mark.
describe('red words', () => {
	it('a destructive badge and alert use destructive-text', () => {
		const badge = render(Badge, { variant: 'destructive' }).container.firstElementChild;
		expect(badge?.className).toMatch(/(^|\s)text-destructive-text(\s|$)/);
		expect(badge?.className).not.toMatch(/(^|\s)text-destructive(\s|$)/);
		cleanup();
		const alert = render(Alert, { variant: 'destructive' }).container.firstElementChild;
		expect(alert?.className).toMatch(/(^|\s)text-destructive-text(\s|$)/);
	});
});
