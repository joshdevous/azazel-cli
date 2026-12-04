<script lang="ts">
	// What the session used: the context window over a table of its numbers, the provider's usage
	// windows and the agent's plan. Sections are parted by a rule that runs to the edges of the pane;
	// every meter is a Progress filled in the accent.
	import type { Session } from '$lib/session/session.svelte';
	import { cost, resetsIn, tokens } from '$lib/format';
	import { Progress } from '$lib/components/ui/progress';
	import CircleCheck from '@lucide/svelte/icons/circle-check';
	import CircleDot from '@lucide/svelte/icons/circle-dot';
	import Circle from '@lucide/svelte/icons/circle';

	let { session }: { session: Session } = $props();
	const st = $derived(session.state);
	const pct = $derived(
		st && st.context_window ? Math.min(100, (st.context_tokens / st.context_window) * 100) : 0
	);
	const todo = $derived(st?.todo ?? []);
	const done = $derived(todo.filter((t) => t.status === 'done').length);
	// The fill of a meter: the accent, amber when it runs high, red when it is nearly full or refused.
	const FILL = {
		ok: '[&>[data-slot=progress-indicator]]:bg-primary',
		high: '[&>[data-slot=progress-indicator]]:bg-warning',
		full: '[&>[data-slot=progress-indicator]]:bg-destructive'
	};
	const fill = (p: number, bad = false) =>
		bad || p > 85 ? FILL.full : p > 65 ? FILL.high : FILL.ok;
	// The pane pads its content by 1rem: a section's rule reaches past that, to the pane's edges.
	const group = '-mx-4 grid gap-3 border-b px-4 py-4 first:pt-0 last:border-b-0 last:pb-0';
	const head = 'flex items-baseline justify-between gap-3';
	const label = 'min-w-0 truncate text-(length:--text-label) text-label';
	const count = 'num shrink-0 text-xs text-muted-foreground';
	const bar = 'h-1.5 rounded-[3px]';
</script>

<section aria-label="Usage" class="grid" data-usage>
	{#if st}
		<div class={group}>
			<div class={head}>
				<h3 class={label}>Context</h3>
				<span class={count}
					><span class="text-foreground">{tokens(st.context_tokens)}</span> / {tokens(
						st.context_window
					)}</span
				>
			</div>
			<Progress
				value={Math.round(pct)}
				max={100}
				aria-label="Context window used"
				class="{bar} {fill(pct)}"
			/>
			<!-- The numbers are what the reader came for: one to a row, each on the right edge. -->
			<dl class="overflow-hidden rounded-[0.625rem] border">
				{#each [['Input', tokens(st.usage.input ?? 0)], ['Output', tokens(st.usage.output ?? 0)], ['Read from cache', tokens(st.usage.cache_read ?? 0)], ['Requests', String(st.requests)], ['Session cost', cost(st.usage.cost_usd)]] as [k, v] (k)}
					<div class="flex h-9 items-center justify-between gap-3 border-b px-3 last:border-b-0">
						<dt class="min-w-0 truncate text-base">{k}</dt>
						<dd class="num shrink-0 text-(length:--text-label)">{v}</dd>
					</div>
				{/each}
			</dl>
		</div>
	{/if}

	{#each session.usage as a (a.provider + a.account)}
		<div class={group}>
			<div class={head}>
				<h3 class={label}>{a.provider} · {a.account}</h3>
			</div>
			{#each a.windows as w (w.name + (w.scope ?? ''))}
				{@const used = w.used * 100}
				<div class="grid gap-1.5">
					<div class="flex items-baseline justify-between gap-3">
						<span class="min-w-0 truncate text-base">{w.name}{w.scope ? ` · ${w.scope}` : ''}</span>
						<span class={count}>{Math.round(used)}% used</span>
					</div>
					<Progress
						value={Math.round(used)}
						max={100}
						aria-label="{w.name}{w.scope ? ` · ${w.scope}` : ''} used"
						class="{bar} {fill(used, w.status === 'rejected')}"
					/>
					{#if w.resets_at}
						<p class="num text-xs text-muted-foreground">Resets in {resetsIn(w.resets_at)}</p>
					{/if}
				</div>
			{/each}
		</div>
	{/each}

	{#if todo.length}
		<div class={group}>
			<div class={head}>
				<h3 class={label}>Build plan</h3>
				<span class={count}>{done} / {todo.length}</span>
			</div>
			<ol class="grid gap-2">
				{#each todo as t (t.text)}
					<li class="flex gap-2.5 text-base leading-5">
						<!-- The icon's box is as tall as the first line, so the two share a centre. -->
						<span class="grid h-5 shrink-0 place-items-center" aria-hidden="true">
							{#if t.status === 'done'}
								<CircleCheck class="size-4 text-success" />
							{:else if t.status === 'in_progress'}
								<CircleDot class="size-4 text-primary-text" />
							{:else}
								<Circle class="size-4 text-muted-foreground" />
							{/if}
						</span>
						<span
							class={t.status === 'done'
								? 'text-muted-foreground line-through'
								: t.status === 'in_progress'
									? 'font-medium'
									: 'text-muted-foreground'}>{t.text}</span
						>
						<span class="sr-only">{t.status.replace('_', ' ')}</span>
					</li>
				{/each}
			</ol>
		</div>
	{/if}
</section>
