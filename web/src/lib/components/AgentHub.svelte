<script lang="ts">
	// The lead and the agents it started, as a tree read down its left edge: every one an Item that
	// links to its transcript, with a Stop button beside it while it works.
	import type { Session } from '$lib/session/session.svelte';
	import AgentStopDialog from './AgentStopDialog.svelte';
	import StateDot from './StateDot.svelte';
	import Tip from './Tip.svelte';
	import * as Item from '$lib/components/ui/item';
	import * as Empty from '$lib/components/ui/empty';
	import { Badge } from '$lib/components/ui/badge';
	import { cost, duration, tokens } from '$lib/format';
	import { viewport } from '$lib/media.svelte';
	import Square from '@lucide/svelte/icons/square';
	import { onMount } from 'svelte';
	import { treeOrder } from '$lib/session/reduce';

	let {
		session,
		canControl,
		active = null
	}: { session: Session; canControl: boolean; active?: string | null } = $props();

	const members = $derived(treeOrder(session.model.roster));
	const subs = $derived(members.filter((m) => m.id !== 'lead').length);
	const live = $derived(
		members.filter(
			(m) => m.state === 'running' || m.state === 'queued' || m.state === 'waiting for approval'
		).length
	);
	let confirming = $state<string | null>(null);

	// The roster reports elapsed time when it was sent. A running agent keeps counting from that
	// moment, so the number moves between frames instead of freezing.
	let now = $state(Date.now());
	onMount(() => {
		const t = setInterval(() => (now = Date.now()), 1000);
		return () => clearInterval(t);
	});
	const elapsed = (m: (typeof members)[number]) =>
		m.state === 'running' ? m.elapsed_ms + Math.max(0, now - session.model.rosterAt) : m.elapsed_ms;

	const stoppable = (s: string) =>
		s === 'running' || s === 'queued' || s === 'waiting for approval';
	const href = (id: string) =>
		id === 'lead'
			? `/s/${encodeURIComponent(session.id)}`
			: `/s/${encodeURIComponent(session.id)}/agents/${encodeURIComponent(id)}`;
</script>

<section aria-label="Agents" class="grid gap-1" data-agent-hub>
	{#if subs === 0}
		<Empty.Root class="items-start gap-1 p-0 text-left">
			<Empty.Title>Working alone</Empty.Title>
			<Empty.Description>
				When the lead hands work to sub-agents they appear here, live. Open one to read its work,
				message it or stop it.
			</Empty.Description>
		</Empty.Root>
	{:else}
		<div class="flex h-5 items-center justify-between gap-3 pb-1.5">
			<h3 class="text-(length:--text-label) text-label">
				Agents <span class="num ml-1 text-xs text-muted-foreground">{members.length}</span>
			</h3>
			{#if live}<Badge variant="secondary" class="num">{live} active</Badge>{/if}
		</div>
		<!-- One column no wider than the pane: a long name ends in an ellipsis, it does not widen the list. -->
		<ul class="-mx-2.5 grid grid-cols-1">
			{#each members as m (m.id)}
				<li
					class="flex min-h-10 items-center gap-1"
					style="padding-left: {Math.min(m.depth, 3) * 14}px"
					data-agent={m.id}
				>
					<Item.Root
						size="xs"
						class="min-w-0 flex-1 flex-nowrap items-start gap-2.5 py-1.5 hover:bg-accent aria-[current=page]:bg-selected"
					>
						{#snippet child({ props })}
							<a {...props} href={href(m.id)} aria-current={active === m.id ? 'page' : undefined}>
								<!-- A row of two or three lines, read from the top: the mark stands on the name's
								     line and is as tall as it, so the stock nudge down is not wanted. -->
								<Item.Media
									variant="icon"
									class="h-5 group-has-data-[slot=item-description]/item:translate-y-0"
									><StateDot state={m.state} /></Item.Media
								>
								<Item.Content class="min-w-0">
									<!-- The name has its line to itself but for the time: in a narrow pane a state
									     beside it left one letter of the name. The state leads the line below. -->
									<Item.Title class="w-full text-base leading-5">
										<span class="truncate">{m.id}</span>
										{#if elapsed(m) >= 1000}
											<span class="num ml-auto shrink-0 text-xs font-normal text-muted-foreground"
												>{duration(elapsed(m))}</span
											>
										{/if}
									</Item.Title>
									<Item.Description class="line-clamp-1 break-all"
										>{m.state} · {m.activity ||
											(m.id === 'lead'
												? 'Lead agent'
												: `Started by ${m.parent ?? 'lead'}`)}</Item.Description
									>
									{#if m.tokens > 0}
										<span class="num text-xs text-muted-foreground"
											>{tokens(m.tokens)} tok{m.cost_usd ? ` · ${cost(m.cost_usd)}` : ''}</span
										>
									{/if}
								</Item.Content>
							</a>
						{/snippet}
					</Item.Root>
					{#if canControl && m.id !== 'lead' && stoppable(m.state)}
						<Tip
							text="Stop {m.id}"
							side="left"
							size={viewport.coarse && !viewport.wide ? 'icon-lg' : 'icon-sm'}
							class="mr-0.5 shrink-0 text-muted-foreground hover:text-destructive"
							aria-label="Stop {m.id}"
							onclick={() => (confirming = m.id)}><Square class="size-3 fill-current" /></Tip
						>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
</section>

<AgentStopDialog {session} bind:id={confirming} />
