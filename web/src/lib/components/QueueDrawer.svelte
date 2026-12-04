<script lang="ts">
	// The messages waiting for the agent, above the message box. Only follow-ups can be changed;
	// a steer is taken at the agent's next step.
	import { tick } from 'svelte';
	import Tip from './Tip.svelte';
	import type { Session } from '$lib/session/session.svelte';
	import { toasts } from '$lib/toasts.svelte';
	import { Textarea } from '$lib/components/ui/textarea';
	import * as Item from '$lib/components/ui/item';
	import Clock from '@lucide/svelte/icons/clock';
	import ArrowUp from '@lucide/svelte/icons/arrow-up';
	import ArrowDown from '@lucide/svelte/icons/arrow-down';
	import Pencil from '@lucide/svelte/icons/pencil';
	import Check from '@lucide/svelte/icons/check';
	import X from '@lucide/svelte/icons/x';
	import Trash2 from '@lucide/svelte/icons/trash-2';
	import Zap from '@lucide/svelte/icons/zap';

	let {
		session,
		canControl,
		open = true
	}: {
		session: Session;
		canControl: boolean;
		/** The composer's "N queued" button folds the list away. */
		open?: boolean;
	} = $props();

	const queued = $derived(session.model.queue);
	// `to` of a move counts the follow-ups only.
	const waiting = $derived(queued.filter((q) => q.kind !== 'steer'));
	let editing = $state<string | null>(null);
	let draft = $state('');
	let group = $state<HTMLElement | null>(null);
	// Ids the page made up for a message the host has not named have no controls.
	const named = (id: string) => id !== '' && !/^q\d+$/.test(id);

	async function run(job: Promise<unknown>) {
		try {
			await job;
			return true;
		} catch (e) {
			toasts.push(e instanceof Error ? e.message : String(e), 'error');
			return false;
		}
	}
	/** Puts the focus on a button of a row once the page has drawn it. */
	async function focusRow(id: string, label: string) {
		await tick();
		const row = [...(group?.querySelectorAll('[data-queued]') ?? [])].find(
			(r) => r.getAttribute('data-queued') === id
		);
		const target = row?.querySelector<HTMLElement>(`[data-act="${label}"]`);
		if (target) return target.focus();
		document.querySelector<HTMLElement>('[aria-label="Message"]')?.focus();
	}
	function edit(id: string, text: string) {
		editing = id;
		draft = text;
	}
	async function save(id: string) {
		const text = draft.trim();
		if (!text) return;
		// The agent may have taken the message up while it was edited: the draft stays then.
		if (!queued.some((q) => q.id === id)) {
			toasts.push('That message was already taken up by the agent.', 'error');
			return;
		}
		if (await run(session.queueEdit(id, text))) {
			editing = null;
			await focusRow(id, 'edit');
		}
	}
	async function cancel(id: string) {
		editing = null;
		await focusRow(id, 'edit');
	}
	async function remove(id: string) {
		const at = queued.findIndex((q) => q.id === id);
		const neighbour = (queued[at + 1] ?? queued[at - 1])?.id;
		await run(session.queueRemove(id));
		if (neighbour) await focusRow(neighbour, 'edit');
		else document.querySelector<HTMLElement>('[aria-label="Message"]')?.focus();
	}
	function onKey(e: KeyboardEvent, id: string) {
		if (e.key === 'Escape') {
			e.stopPropagation();
			void cancel(id);
		} else if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
			e.preventDefault();
			void save(id);
		}
	}
</script>

{#if queued.length && open}
	<Item.Group class="mb-2 gap-1" aria-label="Queued messages" data-queue bind:ref={group}>
		{#each queued as q (q.id)}
			{@const at = waiting.findIndex((w) => w.id === q.id)}
			{@const own = canControl && q.kind === 'follow_up' && named(q.id)}
			{@const what = q.text.length > 40 ? `${q.text.slice(0, 40)}…` : q.text}
			<Item.Root variant="outline" size="xs" class="flex-nowrap" role="listitem" data-queued={q.id}>
				<Item.Media variant="icon" class="text-muted-foreground"><Clock /></Item.Media>
				<Item.Content class="min-w-0">
					{#if editing === q.id}
						<Textarea
							bind:value={draft}
							aria-label="Edit queued message"
							class="min-h-8 py-1"
							onkeydown={(e) => onKey(e, q.id)}
							{@attach (el) => el.focus()}
						/>
					{:else}
						<Item.Title class="block w-full truncate font-normal">{q.text}</Item.Title>
					{/if}
				</Item.Content>
				<Item.Actions class="shrink-0 gap-1 text-xs text-muted-foreground">
					{#if editing === q.id}
						<Tip
							text="Save"
							size="icon-xs"
							aria-label="Save"
							data-act="save"
							onclick={() => save(q.id)}><Check /></Tip
						>
						<Tip
							text="Cancel edit"
							size="icon-xs"
							aria-label="Cancel edit"
							data-act="cancel"
							onclick={() => cancel(q.id)}><X /></Tip
						>
					{:else if own}
						<Tip
							text="Move up"
							size="icon-xs"
							aria-label="Move up: {what}"
							data-act="up"
							disabled={at <= 0}
							onclick={() => run(session.queueMove(q.id, at - 1))}><ArrowUp /></Tip
						>
						<Tip
							text="Move down"
							size="icon-xs"
							aria-label="Move down: {what}"
							data-act="down"
							disabled={at >= waiting.length - 1}
							onclick={() => run(session.queueMove(q.id, at + 1))}><ArrowDown /></Tip
						>
						<Tip
							text="Edit"
							size="icon-xs"
							aria-label="Edit: {what}"
							data-act="edit"
							onclick={() => edit(q.id, q.text)}><Pencil /></Tip
						>
						<Tip
							text="Send now"
							size="icon-xs"
							aria-label="Send now: {what}"
							data-act="send"
							onclick={() => run(session.queueSendNow(q.id))}><Zap /></Tip
						>
						<Tip
							text="Remove"
							size="icon-xs"
							aria-label="Remove: {what}"
							data-act="remove"
							onclick={() => remove(q.id)}><Trash2 /></Tip
						>
					{:else}
						<span>{q.kind === 'steer' ? 'next step' : 'when it is done'}</span>
					{/if}
				</Item.Actions>
			</Item.Root>
		{/each}
	</Item.Group>
{/if}
