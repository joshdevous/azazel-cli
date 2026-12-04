<script lang="ts">
	// A group of settings: a quiet label, then its rows in one bordered box, then an optional line
	// about the group. `card={false}` leaves the box out for content that draws its own.
	import type { Snippet } from 'svelte';
	import { cn } from '$lib/utils';

	let {
		title,
		id,
		action,
		below,
		foot,
		footer,
		card = true,
		level = 3,
		children,
		class: className,
		...rest
	}: {
		title: string;
		id?: string;
		/** A control or a tag at the end of the label's line. */
		action?: Snippet;
		/** What stands under the box: a button that acts on the whole group. */
		below?: Snippet;
		/** A line about the group, under the box. */
		foot?: string;
		footer?: Snippet;
		card?: boolean;
		/** The heading's level: 4 under a heading of the pane's own. */
		level?: 3 | 4;
		children: Snippet;
		class?: string;
		'aria-label'?: string;
		[k: `data-${string}`]: string | boolean | undefined;
	} = $props();

	const NOTE = 'px-3 text-(length:--text-label) leading-[1.125rem] text-muted-foreground';
</script>

<section class={cn('flex min-w-0 shrink-0 flex-col gap-2', className)} {...rest}>
	<div class="flex min-h-[1.125rem] items-center justify-between gap-3 px-3">
		<svelte:element
			this={`h${level}`}
			{id}
			class="text-(length:--text-label) leading-[1.125rem] font-normal text-label"
		>
			{title}
		</svelte:element>
		{@render action?.()}
	</div>
	{#if card}
		<div class="@container min-w-0 rounded-box border" data-settings-group>
			{@render children()}
		</div>
	{:else}
		{@render children()}
	{/if}
	{@render below?.()}
	{#if footer}
		<div class={NOTE}>{@render footer()}</div>
	{:else if foot}
		<p class={NOTE}>{foot}</p>
	{/if}
</section>
