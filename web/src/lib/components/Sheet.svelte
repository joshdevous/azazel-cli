<script lang="ts">
	// A titled surface for one task, made of the stock parts. On a wide screen it is a Dialog; on a
	// phone a Drawer from the bottom that is swiped down to close. The close button is always at the
	// top right; a step back is at the top left.
	import type { Snippet } from 'svelte';
	import * as Dialog from '$lib/components/ui/dialog';
	import * as Drawer from '$lib/components/ui/drawer';
	import { Button } from '$lib/components/ui/button';
	import { viewport } from '$lib/media.svelte';
	import X from '@lucide/svelte/icons/x';
	import ChevronLeft from '@lucide/svelte/icons/chevron-left';
	import { cn } from '$lib/utils';

	let {
		open,
		title,
		subtitle,
		dismissible = true,
		onclose,
		onback,
		children,
		footer,
		actions,
		class: className,
		...rest
	}: {
		open: boolean;
		title: string;
		subtitle?: string;
		dismissible?: boolean;
		onclose?: () => void;
		/** Shows a back button on the left: the sheet is a step into something. */
		onback?: () => void;
		children: Snippet;
		/** Buttons, laid out by the footer: stacked on a phone, in a row at the right otherwise. */
		footer?: Snippet;
		/** Buttons left of the close button. */
		actions?: Snippet;
		class?: string;
		[k: `data-${string}`]: string | boolean | undefined;
	} = $props();

	const closable = $derived(dismissible && !!onclose);
	// A phone's finger gets the 44px control, and the title's line grows with it so their middles meet.
	const touch = $derived(viewport.coarse && !viewport.wide);
	const headButton = $derived(touch ? 'icon-lg' : 'icon-sm');
	const headLine = $derived(touch ? 'leading-(--control-touch)' : 'leading-(--control-sm)');
	function change(v: boolean) {
		if (!v && closable) onclose?.();
	}
</script>

<!-- One row: the title's line is as tall as the buttons beside it, so their centres are the same. -->
{#snippet head(kind: 'dialog' | 'drawer')}
	<div class="flex shrink-0 items-start gap-2 px-4 pt-4 pb-3" data-slot="sheet-head">
		{#if onback}
			<Button variant="ghost" size={headButton} class="-ml-1.5" aria-label="Back" onclick={onback}>
				<ChevronLeft />
			</Button>
		{/if}
		<div class="min-w-0 flex-1">
			{#if kind === 'dialog'}
				<Dialog.Title class="truncate leading-(--control-sm)">{title}</Dialog.Title>
				{#if subtitle}<Dialog.Description class="truncate text-xs">{subtitle}</Dialog.Description
					>{/if}
			{:else}
				<Drawer.Title class="truncate {headLine}">{title}</Drawer.Title>
				{#if subtitle}<Drawer.Description class="truncate text-xs">{subtitle}</Drawer.Description
					>{/if}
			{/if}
		</div>
		{#if actions}{@render actions()}{/if}
		{#if closable}
			<Button
				variant="ghost"
				size={headButton}
				class="-mr-1.5"
				aria-label="Close"
				onclick={onclose}
			>
				<X />
			</Button>
		{/if}
	</div>
{/snippet}

{#snippet body(edge = false)}
	<div
		class="scroll-thin min-h-0 flex-1 overflow-y-auto overscroll-contain px-4 {edge
			? 'pb-[max(1rem,var(--safe-bottom))]'
			: 'pb-4'}"
		data-slot="sheet-body"
	>
		{@render children()}
	</div>
{/snippet}

{#if viewport.wide}
	<Dialog.Root {open} onOpenChange={change}>
		<Dialog.Content
			showCloseButton={false}
			interactOutsideBehavior={closable ? 'close' : 'ignore'}
			escapeKeydownBehavior={closable ? 'close' : 'ignore'}
			class={cn(
				'flex max-h-[min(calc(var(--shell-h)*0.82),48rem)] flex-col gap-0 overflow-hidden p-0 sm:max-w-lg',
				className
			)}
			{...rest}
		>
			{@render head('dialog')}
			{@render body()}
			{#if footer}
				<Dialog.Footer class="mx-0 mb-0 shrink-0">{@render footer()}</Dialog.Footer>
			{/if}
		</Dialog.Content>
	</Dialog.Root>
{:else}
	<Drawer.Root {open} onOpenChange={change} dismissible={closable} shouldScaleBackground={false}>
		<Drawer.Content
			class={cn('data-[vaul-drawer-direction=bottom]:max-h-[calc(var(--shell-h)*0.90)]', className)}
			{...rest}
		>
			{@render head('drawer')}
			{@render body(!footer)}
			{#if footer}
				<!-- A row from `sm`, as the footer of the Dialog: a window zoomed to 200% is that wide and
				     short, and stacked buttons took a quarter of its height. -->
				<Drawer.Footer
					class="shrink-0 flex-col-reverse border-t bg-muted/50 pb-[max(1rem,env(safe-area-inset-bottom))] sm:flex-row sm:justify-end"
					>{@render footer()}</Drawer.Footer
				>
			{/if}
		</Drawer.Content>
	</Drawer.Root>
{/if}
