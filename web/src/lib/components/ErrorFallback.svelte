<script lang="ts">
	// What the page shows when something in it threw while drawing, or loading a file of its own
	// failed (a server that was upgraded under an open tab). Reloading is safe: the transcript and
	// an unsent message come back.
	import GateCard from './GateCard.svelte';
	import { Button } from '$lib/components/ui/button';
	import * as Collapsible from '$lib/components/ui/collapsible';
	import RotateCw from '@lucide/svelte/icons/rotate-cw';
	import ChevronRight from '@lucide/svelte/icons/chevron-right';
	import { onMount } from 'svelte';

	let {
		error,
		title = 'Something went wrong.',
		message = 'Your sessions are still running on the computer. Reloading brings you back to them, with a message you had typed and not sent.',
		home = false
	}: { error: unknown; title?: string; message?: string; home?: boolean } = $props();
	let heading = $state<HTMLElement | null>(null);
	// A screen reader announces it through role=alert; the focus moves in so a keyboard starts at the card.
	onMount(() => heading?.focus());
	const detail = $derived(
		error instanceof Error ? `${error.name}: ${error.message}` : String(error ?? 'Unknown error')
	);
</script>

<GateCard role="alert" data-error-fallback>
	<h1 bind:this={heading} tabindex="-1" class="text-page font-semibold outline-none">{title}</h1>
	<p class="text-base text-muted-foreground">{message}</p>
	<div class="flex flex-wrap gap-1.5">
		<Button class="font-semibold" onclick={() => location.reload()}><RotateCw />Reload</Button>
		{#if home}<Button variant="outline" href="/">Go to your sessions</Button>{/if}
	</div>
	<Collapsible.Root>
		<Collapsible.Trigger>
			{#snippet child({ props })}
				<Button {...props} variant="ghost" size="xs" class="group -ml-2 text-muted-foreground">
					<ChevronRight
						class="transition-transform duration-(--duration-fast) group-data-[state=open]:rotate-90"
					/>
					Details
				</Button>
			{/snippet}
		</Collapsible.Trigger>
		<Collapsible.Content>
			<pre
				class="scroll-thin mt-2 max-h-40 overflow-auto rounded-lg border bg-sunken p-3 font-mono text-xs break-words whitespace-pre-wrap"
				data-error-detail>{detail}</pre>
		</Collapsible.Content>
	</Collapsible.Root>
</GateCard>
