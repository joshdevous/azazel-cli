import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import Composer from '$lib/components/Composer.svelte';
import { toasts } from '$lib/toasts.svelte';
import { addQueued, emptyModel } from '$lib/session/reduce';
import type { Session } from '$lib/session/session.svelte';

/** Just what the message box reads of a session. */
function fake(queue: { id?: string; kind: string; text: string }[], busy = true) {
	let model = emptyModel();
	for (const q of queue) model = addQueued(model, q.kind as 'follow_up', q.text, q.id);
	const prompt = vi.fn(async () => {});
	const session = {
		id: 's1',
		model: { ...model, runs: { lead: { busy } } },
		busy,
		commands: [{ name: 'cost', description: 'What it cost' }],
		files: [],
		prompt,
		queueMove: vi.fn(async () => {}),
		queueRemove: vi.fn(async () => {}),
		queueEdit: vi.fn(async () => {}),
		queueSendNow: vi.fn(async () => {}),
		loadCommands: async () => {},
		loadFiles: async () => {}
	} as unknown as Session;
	return { session, prompt };
}

afterEach(() => {
	cleanup();
	sessionStorage.clear();
	toasts.items = [];
});

describe('the message box queue', () => {
	it('lists the follow-ups that wait for the agent, oldest first, with when each is delivered', () => {
		render(Composer, {
			session: fake([
				{ id: 'a', kind: 'follow_up', text: 'then run the tests' },
				{ id: 'b', kind: 'steer', text: 'use the cache' }
			]).session,
			canControl: true
		});
		const list = screen.getByRole('list', { name: 'Queued messages' });
		const rows = within(list).getAllByRole('listitem');
		expect(rows.map((r) => r.textContent?.replace(/\s+/g, ' ').trim())).toEqual([
			'then run the tests',
			'use the cache next step'
		]);
	});

	it('sends the queue commands for the buttons of a follow-up, and gives a steer none', async () => {
		const { session } = fake([
			{ id: 'a', kind: 'follow_up', text: 'one' },
			{ id: 'b', kind: 'follow_up', text: 'two' },
			{ id: 's', kind: 'steer', text: 'now' }
		]);
		render(Composer, { session, canControl: true });
		await fireEvent.click(screen.getByRole('button', { name: 'Move up: two' }));
		expect(session.queueMove).toHaveBeenCalledWith('b', 0);
		await fireEvent.click(screen.getByRole('button', { name: 'Send now: one' }));
		expect(session.queueSendNow).toHaveBeenCalledWith('a');
		await fireEvent.click(screen.getByRole('button', { name: 'Remove: two' }));
		expect(session.queueRemove).toHaveBeenCalledWith('b');
		await fireEvent.click(screen.getByRole('button', { name: 'Edit: one' }));
		const edit = screen.getByRole('textbox', { name: 'Edit queued message' });
		await fireEvent.input(edit, { target: { value: 'uno' } });
		await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
		expect(session.queueEdit).toHaveBeenCalledWith('a', 'uno');
		expect(screen.queryByRole('button', { name: /: now$/ })).toBeNull();
	});

	it('shows no controls to a view link', () => {
		render(Composer, {
			session: fake([{ id: 'a', kind: 'follow_up', text: 'one' }]).session,
			canControl: false
		});
		expect(screen.queryByRole('button', { name: /^Remove/ })).toBeNull();
	});

	it('shows no list when nothing waits', () => {
		render(Composer, { session: fake([]).session, canControl: true });
		expect(screen.queryByRole('list', { name: 'Queued messages' })).toBeNull();
	});
});

describe('a lone /word that is no command', () => {
	it('stays in the box and is not sent to the model', async () => {
		const { session, prompt } = fake([], false);
		render(Composer, { session, canControl: true });
		const box = screen.getByRole('combobox', { name: 'Message' }) as HTMLTextAreaElement;
		await fireEvent.input(box, { target: { value: '/trust' } });
		// Escape closes the command menu, so that Enter sends the line instead of picking from it.
		await fireEvent.keyDown(box, { key: 'Escape' });
		await fireEvent.submit(box.closest('form') as HTMLFormElement);
		await vi.waitFor(() => expect(toasts.items).toHaveLength(1));
		expect(toasts.items[0].text).toContain('/trust');
		expect(toasts.items[0].text).toContain('full access');
		expect(prompt).not.toHaveBeenCalled();
		expect(box.value).toBe('/trust');
	});

	it('still sends an ordinary message', async () => {
		const { session, prompt } = fake([], false);
		render(Composer, { session, canControl: true });
		const box = screen.getByRole('combobox', { name: 'Message' }) as HTMLTextAreaElement;
		await fireEvent.input(box, { target: { value: 'look at /trust' } });
		await fireEvent.submit(box.closest('form') as HTMLFormElement);
		await vi.waitFor(() => expect(prompt).toHaveBeenCalledWith('look at /trust', []));
	});
});

describe('an unsent draft', () => {
	it('comes back when the page is loaded again, and is gone once it is sent', async () => {
		const { session, prompt } = fake([], false);
		const first = render(Composer, { session, canControl: true });
		const box = screen.getByRole('combobox', { name: 'Message' }) as HTMLTextAreaElement;
		await fireEvent.input(box, { target: { value: 'half a thought' } });
		first.unmount();
		render(Composer, { session, canControl: true });
		const again = screen.getByRole('combobox', { name: 'Message' }) as HTMLTextAreaElement;
		expect(again.value).toBe('half a thought');
		await fireEvent.submit(again.closest('form') as HTMLFormElement);
		await vi.waitFor(() => expect(prompt).toHaveBeenCalled());
		await vi.waitFor(() => expect(sessionStorage.getItem('azazel-draft:s1')).toBeNull());
	});

	it('belongs to its session', () => {
		sessionStorage.setItem('azazel-draft:other', 'not here');
		render(Composer, { session: fake([], false).session, canControl: true });
		expect((screen.getByRole('combobox', { name: 'Message' }) as HTMLTextAreaElement).value).toBe(
			''
		);
	});
});
