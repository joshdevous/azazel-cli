import { cleanup, render } from '@testing-library/svelte';
import { afterEach, describe, expect, it } from 'vitest';
import ToolSteps from '$lib/components/ToolSteps.svelte';
import type { ToolItem } from '$lib/session/reduce';

const tool = (id: string, name: string, status: ToolItem['status']): ToolItem => ({
	kind: 'tool',
	id,
	agent: 'lead',
	callId: id,
	name,
	input: {},
	argsText: '',
	status,
	live: '',
	output: '',
	imageCount: 0
});

afterEach(cleanup);

const label = (c: HTMLElement) => c.querySelector('[data-row-text]') as HTMLElement;

describe('a run of tool calls', () => {
	it('shimmers while a call runs, even when another one failed', () => {
		const { container } = render(ToolSteps, {
			tools: [tool('a', 'shell', 'error'), tool('b', 'shell', 'running')]
		});
		expect(label(container).className).toContain('shimmer');
		expect(label(container).className).not.toContain('text-destructive-text');
	});

	it('is red once every call has ended and one failed', () => {
		const { container } = render(ToolSteps, {
			tools: [tool('a', 'shell', 'error'), tool('b', 'shell', 'done')]
		});
		expect(label(container).className).toContain('text-destructive-text');
	});

	it('says "running" to a screen reader while a call runs, whatever its kind', () => {
		const { getByRole } = render(ToolSteps, { tools: [tool('a', 'mystery_tool', 'running')] });
		expect(getByRole('button').textContent).toContain('running');
	});

	it('lets the label take the button colour on hover, so it never sits dim on the wash', () => {
		const { container } = render(ToolSteps, {
			tools: [tool('a', 'shell', 'done'), tool('b', 'read', 'done')],
			settled: true
		});
		expect(label(container).className).not.toContain('text-recede-foreground');
	});
});
