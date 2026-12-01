<script lang="ts">
	// The messages waiting for the agent, above the message box. Only follow-ups can be changed;
	// a steer is taken at the agent's next step.
	import type { Session } from '$lib/session/session.svelte';
	import { toasts } from '$lib/toasts.svelte';
	import { Button } from '$lib/components/ui/button';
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

	let { session, canControl }: { session: Session; canControl: boolean } = $props();

	const queued = $derived(session.model.queue);
	// `to` of a move counts the follow-ups only.
	const waiting = $derived(queued.filter((q) => q.kind !== 'steer'));
	let editing = $state<string | null>(null);
	let draft = $state('');

	async function run(job: Promise<unknown>) {
		try {
			await job;
		} catch (e) {
			toasts.push(e instanceof Error ? e.message : String(e), 'error');
		}
	}
	function edit(id: string, text: string) {
		editing = id;
		draft = text;
	}
	async function save(id: string) {
		const text = draft.trim();
		editing = null;
		if (text) await run(session.queueEdit(id, text));
	}
	function onKey(e: KeyboardEvent, id: string) {
		if (e.key === 'Escape') {
			e.stopPropagation();
			editing = null;
		} else if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
			e.preventDefault();
			void save(id);
		}
	}
</script>

{#if queued.length}
	<Item.Group class="mb-2 gap-1" aria-label="Queued messages" data-queue>
		{#each queued as q (q.id)}
			{@const at = waiting.findIndex((w) => w.id === q.id)}
			{@const own = canControl && q.kind !== 'steer'}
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
						<Button size="icon-xs" variant="ghost" aria-label="Save" onclick={() => save(q.id)}
							><Check /></Button
						>
						<Button
							size="icon-xs"
							variant="ghost"
							aria-label="Cancel edit"
							onclick={() => (editing = null)}><X /></Button
						>
					{:else if own}
						<Button
							size="icon-xs"
							variant="ghost"
							aria-label="Move up"
							disabled={at <= 0}
							onclick={() => run(session.queueMove(q.id, at - 1))}><ArrowUp /></Button
						>
						<Button
							size="icon-xs"
							variant="ghost"
							aria-label="Move down"
							disabled={at >= waiting.length - 1}
							onclick={() => run(session.queueMove(q.id, at + 1))}><ArrowDown /></Button
						>
						<Button
							size="icon-xs"
							variant="ghost"
							aria-label="Edit"
							onclick={() => edit(q.id, q.text)}><Pencil /></Button
						>
						<Button
							size="icon-xs"
							variant="ghost"
							aria-label="Send now"
							onclick={() => run(session.queueSendNow(q.id))}><Zap /></Button
						>
						<Button
							size="icon-xs"
							variant="ghost"
							aria-label="Remove"
							onclick={() => run(session.queueRemove(q.id))}><Trash2 /></Button
						>
					{:else}
						<span>{q.kind === 'steer' ? 'next step' : 'when it is done'}</span>
					{/if}
				</Item.Actions>
			</Item.Root>
		{/each}
	</Item.Group>
{/if}
