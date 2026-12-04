<script lang="ts">
	// What this session cost, model by model, and what the accounts have left: each window a row
	// with the share used and when it resets.
	import { onMount } from 'svelte';
	import { hostRpc } from '$lib/host';
	import { ui } from '$lib/ui.svelte';
	import type { AccountUsage, CostReport } from '$lib/protocol';
	import { cost as usd, resetsIn, tokens } from '$lib/format';
	import * as Table from '$lib/components/ui/table';
	import { Loaded } from './load.svelte';
	import Unavailable from './Unavailable.svelte';
	import Meter from './Meter.svelte';
	import Section from './Section.svelte';
	import Row from './Row.svelte';
	import Note from './Note.svelte';

	const usage = new Loaded<AccountUsage[]>(() => hostRpc<AccountUsage[]>({ type: 'get_usage' }));
	const cost = new Loaded<CostReport>(() => hostRpc<CostReport>({ type: 'get_cost' }));
	onMount(() => {
		void usage.load();
		void cost.load();
	});
	const c = $derived(cost.data);
	const u = $derived(c?.usage);
	const figures = $derived<[string, string][]>(
		c
			? [
					['Cost', usd(u?.cost_usd)],
					['Input', tokens(u?.input ?? 0)],
					['Output', tokens(u?.output ?? 0)],
					['Cache hits', c.cache_hit_rate == null ? '—' : `${Math.round(c.cache_hit_rate)}%`]
				]
			: []
	);
	const FIGURE = 'num shrink-0 font-mono text-(length:--text-label) text-secondary-foreground';
</script>

<Section
	title={ui.session ? 'This session' : 'Session cost'}
	foot={c
		? `${tokens(u?.cache_read ?? 0)} read from cache, ${tokens(u?.cache_write ?? 0)} written to it · ${c.requests} ${c.requests === 1 ? 'request' : 'requests'}.${c.note ? ` ${c.note}` : ''}`
		: undefined}
>
	{#if cost.state !== 'ready' || !c}
		<Unavailable of={cost} what="the session cost" />
	{:else}
		<div data-cost>
			{#each figures as [k, v] (k)}
				<Row label={k}><span class={FIGURE}>{v}</span></Row>
			{/each}
			{#if c.total_cost_usd != null}
				<Row label="Total with agents" data-total-cost>
					<span class={FIGURE}>{usd(c.total_cost_usd)}</span>
				</Row>
			{/if}
		</div>
	{/if}
</Section>

{#if c?.models?.length}
	<Section title="Per model, this session">
		<Table.Root class="text-(length:--text-label)">
			<Table.Header>
				<Table.Row class="hover:bg-transparent">
					<Table.Head class="h-9 pl-4 font-normal text-muted-foreground">Model</Table.Head>
					<Table.Head class="h-9 text-right font-normal text-muted-foreground">Input</Table.Head>
					<Table.Head class="h-9 text-right font-normal text-muted-foreground">Requests</Table.Head>
					<Table.Head class="h-9 text-right font-normal text-muted-foreground">Cached</Table.Head>
					<Table.Head class="h-9 pr-3 text-right font-normal text-muted-foreground"
						>Hit rate</Table.Head
					>
				</Table.Row>
			</Table.Header>
			<Table.Body>
				{#each c.models as m (m.model)}
					<Table.Row class="h-11 hover:bg-transparent">
						<Table.Cell class="max-w-56 truncate pl-4 font-mono">{m.model}</Table.Cell>
						<Table.Cell class="num text-right">{tokens(m.input)}</Table.Cell>
						<Table.Cell class="num text-right">{m.requests}</Table.Cell>
						<Table.Cell class="num text-right">{tokens(m.cache_read)}</Table.Cell>
						<Table.Cell class="num pr-3 text-right font-medium"
							>{m.hit_rate == null ? '—' : `${Math.round(m.hit_rate)}%`}</Table.Cell
						>
					</Table.Row>
				{/each}
			</Table.Body>
		</Table.Root>
	</Section>
{/if}

{#if usage.state !== 'ready'}
	<Section title="Provider limits">
		<Unavailable of={usage} what="account usage" />
	</Section>
{:else if !usage.data?.length}
	<Section title="Provider limits">
		<Note>No account reports its limits. Accounts with a subscription show their windows here.</Note
		>
	</Section>
{:else}
	{#each usage.data as a (a.provider + a.account)}
		<Section
			title="{a.provider} · {a.account}"
			aria-label="{a.provider} {a.account}"
			data-account={a.provider}
		>
			{#each a.windows as w (w.name + (w.scope ?? ''))}
				<Meter
					label="{w.name}{w.scope ? ` · ${w.scope}` : ''}"
					value={w.used * 100}
					note={w.resets_at ? `Resets in ${resetsIn(w.resets_at)}` : ''}
					bad={w.status === 'rejected'}
				/>
			{/each}
			{#if a.blocked_until}
				<Note role="status" class="text-destructive"
					>Blocked for another {resetsIn(a.blocked_until)}.</Note
				>
			{/if}
		</Section>
	{/each}
{/if}
