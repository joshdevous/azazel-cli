<script lang="ts">
	// What the page shows when something in it threw while drawing, or loading a file of its own
	// failed (a server that was upgraded under an open tab). Reloading is safe: the transcript and
	// an unsent message come back.
	import Brand from './Brand.svelte';
	import { Button } from '$lib/components/ui/button';
	import * as Card from '$lib/components/ui/card';
	import * as Collapsible from '$lib/components/ui/collapsible';
	import RotateCw from '@lucide/svelte/icons/rotate-cw';
	import ChevronRight from '@lucide/svelte/icons/chevron-right';
	import { onMount } from 'svelte';

	let {
		error,
		title = 'Something went wrong.',
		message = 'Reloading the page is safe: the conversation comes back from the computer, and so does a message you had typed and not sent.',
		home = false
	}: { error: unknown; title?: string; message?: string; home?: boolean } = $props();
	let heading = $state<HTMLElement | null>(null);
	// A screen reader announces it through role=alert; the focus moves in so a keyboard starts at the card.
	onMount(() => heading?.focus());
	const detail = $derived(
		error instanceof Error ? `${error.name}: ${error.message}` : String(error ?? 'Unknown error')
	);
</script>

<div
	class="grid min-h-(--shell-h) place-items-center bg-background p-4 pt-[max(1rem,env(safe-area-inset-top))]"
>
	<Card.Root class="w-full max-w-md" role="alert" data-error-fallback>
		<Card.Header>
			<div class="mb-4"><Brand /></div>
			<Card.Title
				bind:ref={heading}
				tabindex={-1}
				role="heading"
				aria-level={1}
				class="text-lg outline-none">{title}</Card.Title
			>
			<Card.Description>{message}</Card.Description>
		</Card.Header>
		<Card.Content>
			<Collapsible.Root>
				<Collapsible.Trigger>
					{#snippet child({ props })}
						<Button {...props} variant="ghost" size="xs" class="group -ml-2">
							<ChevronRight
								class="transition-transform duration-(--duration-fast) group-data-[state=open]:rotate-90"
							/>
							Details
						</Button>
					{/snippet}
				</Collapsible.Trigger>
				<Collapsible.Content>
					<pre
						class="scroll-thin mt-2 max-h-40 overflow-auto rounded-md border bg-muted p-3 font-mono text-xs break-words whitespace-pre-wrap"
						data-error-detail>{detail}</pre>
				</Collapsible.Content>
			</Collapsible.Root>
		</Card.Content>
		<Card.Footer>
			<Button onclick={() => location.reload()}><RotateCw /> Reload</Button>
			{#if home}<Button variant="outline" href="/">Go to your sessions</Button>{/if}
		</Card.Footer>
	</Card.Root>
</div>
