<script lang="ts">
	import { page } from '$app/state';
	import { getSession } from '$lib/context';
	import { app } from '$lib/app.svelte';
	import { ui } from '$lib/ui.svelte';
	import { toasts } from '$lib/toasts.svelte';
	import { entryFor } from '$lib/session/tree';
	import type { Item } from '$lib/session/reduce';
	import AgentBar from '$lib/components/AgentBar.svelte';
	import Transcript from '$lib/components/Transcript.svelte';
	import Composer from '$lib/components/Composer.svelte';
	import RewindSheet from '$lib/components/RewindSheet.svelte';
	import ApprovalSheet from '$lib/components/ApprovalSheet.svelte';
	import { isSilent } from '$lib/failure';
	import { onMount } from 'svelte';
	import QuestionSheet from '$lib/components/QuestionSheet.svelte';

	const session = getSession();
	// A turn that has produced nothing for a while: say so, once, in plain words.
	let now = $state(Date.now());
	onMount(() => {
		const t = setInterval(() => (now = Date.now()), 15_000);
		return () => clearInterval(t);
	});
	// When the current turn began (the page's own clock): a stale last frame says nothing of it.
	let busySince = $state(0);
	$effect(() => {
		if (session.busy) busySince = Date.now();
	});
	const silent = $derived(
		isSilent({
			busy: session.busy,
			open: session.status === 'open',
			toolRunning: session.model.items.some(
				(i) => i.kind === 'tool' && (i.status === 'running' || i.status === 'pending')
			),
			busySince,
			waiting: session.model.requests.length > 0,
			lastFrameAt: session.lastFrameAt,
			now
		})
	);
	const lead = $derived(session.model.items.filter((i) => i.agent === 'lead'));
	// The bar of agents stands over the chat once the lead has started one.
	const team = $derived(session.model.roster.some((m) => m.id !== 'lead'));
	// Requests are answered in the order they arrived; the rest wait behind the first.
	const request = $derived(session.model.requests[0]);
	const more = $derived(session.model.requests.length - 1);
	// What a screen reader hears when the state changes: a request that waits, a run that starts or ends.
	const status = $derived(
		request
			? request.kind === 'approval'
				? 'Waiting for your approval'
				: 'The agent has a question for you'
			: session.busy
				? 'Working'
				: 'Idle'
	);

	/** What a message's buttons ask for. The entry of the session file is looked up first. */
	async function act(action: 'retry' | 'fork' | 'rewind' | 'edit', item: Item) {
		try {
			if (action === 'retry') return void (await session.retry());
			const entry = entryFor(await session.tree(), lead, item);
			const text = item.kind === 'user' ? item.text : '';
			if (action === 'edit') {
				ui.edit = { text, entryId: entry };
				return;
			}
			if (!entry) {
				toasts.push('That message is not in the session file yet. Try again in a moment.', 'warn');
				return;
			}
			if (action === 'fork') {
				await session.fork(entry);
				toasts.push('Forked: this session continues in a copy, from that message.', 'success');
			} else ui.rewind = { entryId: entry, text };
		} catch (e) {
			toasts.push(e instanceof Error ? e.message : String(e), 'error');
		}
	}
</script>

{#if team}<AgentBar {session} current="lead" canControl={app.canControl} />{/if}

<Transcript
	items={lead}
	busy={session.busy}
	jumpTo={page.url.searchParams.get('entry')}
	ready={!!session.attached}
	canLoadEarlier={session.model.history.more}
	loadingEarlier={session.loadingEarlier}
	onEarlier={() => session.loadEarlier().catch(() => {})}
	onaction={app.canControl ? act : undefined}
/>

{#if silent}
	<p class="px-4 py-2 text-xs text-muted-foreground" role="status" data-silent>
		Nothing has happened for {Math.round((now - session.lastFrameAt) / 60_000)} minutes. The agent may
		be stuck.{app.canControl ? ' You can stop it from the composer.' : ''}
	</p>
{/if}

<p class="sr-only" role="status" aria-live="polite" data-live-status>{status}</p>

{#if request}
	{#key request.id}
		{#if request.kind === 'approval'}
			<ApprovalSheet
				{request}
				canControl={app.canControl}
				onanswer={(d, fb) => session.approve(request.id, d, fb)}
			/>
		{:else}
			<QuestionSheet
				{request}
				canControl={app.canControl}
				onanswer={(v) => session.answer(request.id, v)}
			/>
		{/if}
	{/key}
	{#if more > 0}<p class="sr-only" role="status">
			{more} more request{more > 1 ? 's' : ''} waiting
		</p>{/if}
{/if}

<Composer {session} canControl={app.canControl} />
<RewindSheet {session} />
