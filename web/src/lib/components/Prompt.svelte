<script lang="ts">
	// The card a waiting request is drawn in, at every width: above the message box at a desk, in
	// its place on a phone. Not a dialog: the transcript stays readable while you decide. Nothing in
	// it is focused but its title, so that a key pressed a moment too late answers nothing.
	import type { Snippet } from 'svelte';
	import { Button } from '$lib/components/ui/button';
	import { viewport } from '$lib/media.svelte';
	import { cn } from '$lib/utils';
	import ChevronLeft from '@lucide/svelte/icons/chevron-left';
	import ChevronRight from '@lucide/svelte/icons/chevron-right';

	let {
		title,
		from,
		position = 1,
		total = 1,
		onstep,
		danger = false,
		focusKey,
		badge,
		children,
		actions,
		class: className,
		...rest
	}: {
		title: string;
		/** The agent or the script that asks, when it is not the lead. */
		from?: string;
		/** Which of the waiting requests this is, from 1. */
		position?: number;
		total?: number;
		/** Shows the request before (-1) or after (+1) this one. */
		onstep?: (by: -1 | 1) => void;
		/** The call would destroy work or touches a secret: the card says so with its border. */
		danger?: boolean;
		/** When it changes the title takes the focus again (the next question of several). */
		focusKey?: unknown;
		/** Beside the title: a Badge, or which question of several this is. */
		badge?: Snippet;
		children: Snippet;
		/** The answers, under what is asked. */
		actions?: Snippet;
		class?: string;
		[k: `data-${string}`]: string | boolean | undefined;
	} = $props();

	let head = $state<HTMLElement | null>(null);
	// The card is not a modal, so nothing takes the focus for it: do it, or a keyboard and a screen
	// reader user would not know it is there.
	$effect(() => {
		void focusKey;
		head?.focus({ preventScroll: true });
	});
	const step = $derived(viewport.coarse ? 'icon-lg' : 'icon-sm');
</script>

<section
	aria-label="Azazel is waiting for you"
	class={cn(
		'flex max-h-[calc(var(--shell-h)*0.7)] w-full flex-col gap-3 rounded-menu border border-input bg-card p-3.5 text-sm leading-normal duration-(--duration-base) ease-(--ease-out) animate-in fade-in-0 slide-in-from-bottom-2 md:max-h-[calc(var(--shell-h)*0.56)]',
		danger && 'border-destructive/50',
		className
	)}
	{...rest}
>
	{#if from || total > 1}
		<div
			class="-mt-1 -mr-1.5 flex min-h-(--control-sm) shrink-0 items-center gap-1 text-(length:--text-label) text-muted-foreground"
			data-prompt-stack
		>
			<span class="min-w-0 flex-1 truncate">
				{#if from}From <span class="font-semibold text-foreground">{from}</span>{/if}
				{#if from && total > 1}<span aria-hidden="true">·</span>{/if}
				{#if total > 1}{position} of {total} waiting{/if}
			</span>
			{#if total > 1}
				<Button
					variant="ghost"
					size={step}
					aria-label="Previous prompt"
					disabled={position <= 1}
					onclick={() => onstep?.(-1)}><ChevronLeft /></Button
				>
				<Button
					variant="ghost"
					size={step}
					aria-label="Next prompt"
					disabled={position >= total}
					onclick={() => onstep?.(1)}><ChevronRight /></Button
				>
			{/if}
		</div>
	{/if}
	<div class="flex shrink-0 items-baseline gap-2">
		<h2
			bind:this={head}
			tabindex="-1"
			class="min-w-0 flex-1 font-semibold break-words whitespace-pre-wrap outline-none"
			data-prompt-title
		>
			{title}
		</h2>
		{#if badge}{@render badge()}{/if}
	</div>
	<!-- The margin and the padding cancel out: they leave room for the focus ring of what scrolls. -->
	<div
		class="scroll-thin -m-1 flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto overscroll-contain p-1"
	>
		{@render children()}
	</div>
	{#if actions}
		<div class="shrink-0">{@render actions()}</div>
	{/if}
</section>
