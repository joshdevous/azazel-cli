<script lang="ts">
	// The one card of a page in front of the app (link this device, sign in, the two-step code, a page
	// that stopped working): 400px wide in the middle of the window, 28px inside, 16px between its parts,
	// as the Getting-In boards draw it. The page scrolls when the card is taller than the window.
	import type { Snippet } from 'svelte';
	import Brand from './Brand.svelte';
	import * as Card from '$lib/components/ui/card';
	import { cn } from '$lib/utils';

	let {
		children,
		brand = true,
		class: className,
		...rest
	}: {
		children: Snippet;
		/** The pinwheel and the word at the top. */
		brand?: boolean;
		class?: string;
		role?: string;
		[k: `data-${string}`]: string | boolean | undefined;
	} = $props();
</script>

<div
	class="flex h-(--shell-h) overflow-y-auto bg-background p-4 pt-[max(1rem,env(safe-area-inset-top))] pb-[max(1rem,env(safe-area-inset-bottom))]"
>
	<Card.Root
		class={cn('m-auto w-full max-w-100 gap-4 rounded-dialog p-6 sm:p-7', className)}
		{...rest}
	>
		{#if brand}<div class="flex h-7 items-center"><Brand size={20} /></div>{/if}
		{@render children()}
	</Card.Root>
</div>
