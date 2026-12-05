<script lang="ts">
	// The settings window: a Dialog holding vertical Tabs, the list of panes on the left and the open
	// pane beside it. On a phone it fills the screen and the list is its first page.
	import { tick, type Component } from 'svelte';
	import { viewport } from '$lib/media.svelte';
	import * as Dialog from '$lib/components/ui/dialog';
	import * as Tabs from '$lib/components/ui/tabs';
	import * as InputGroup from '$lib/components/ui/input-group';
	import { Button } from '$lib/components/ui/button';
	import { app } from '$lib/app.svelte';
	import { panesFor, show, shown, type SettingsPane } from './panes';
	import { find } from './search.svelte';
	import General from './General.svelte';
	import Models from './Models.svelte';
	import Providers from './Providers.svelte';
	import Permissions from './Permissions.svelte';
	import UsagePane from './UsagePane.svelte';
	import ContextPane from './ContextPane.svelte';
	import AllSettings from './AllSettings.svelte';
	import Devices from './Devices.svelte';
	import Shortcuts from './Shortcuts.svelte';
	import Machines from './Machines.svelte';
	import About from './About.svelte';
	import X from '@lucide/svelte/icons/x';
	import ChevronLeft from '@lucide/svelte/icons/chevron-left';
	import ChevronRight from '@lucide/svelte/icons/chevron-right';
	import Search from '@lucide/svelte/icons/search';

	const VIEW: Record<SettingsPane, Component> = {
		general: General,
		models: Models,
		providers: Providers,
		permissions: Permissions,
		devices: Devices,
		shortcuts: Shortcuts,
		usage: UsagePane,
		context: ContextPane,
		machines: Machines,
		about: About,
		all: AllSettings
	};

	let body = $state<HTMLElement | null>(null);
	// Machines is a pane of `azazel serve` only.
	const paneList = $derived(panesFor(app.accounts));

	const open = $derived(shown() !== null);
	// Wide: a pane is always open. A phone: '' is the list.
	const pane = $derived.by<SettingsPane | ''>(() => {
		const s = shown();
		return s === null ? '' : s === '' && viewport.wide ? 'general' : s;
	});
	const title = $derived(paneList.find(([id]) => id === pane)?.[1] ?? 'Settings');
	const View = $derived(pane ? VIEW[pane] : null);
	const showList = $derived(viewport.wide || pane === '');
	// A phone's finger gets the 44px control in the window's heads.
	const touch = $derived(viewport.coarse && !viewport.wide);

	$effect(() => {
		void pane;
		body?.scrollTo({ top: 0 });
	});
	// What was searched for is forgotten with the window.
	$effect(() => {
		if (!open) find.query = '';
	});

	async function back() {
		const from = pane;
		show('');
		await tick();
		document.getElementById(`set-tab-${from}`)?.focus();
	}
	/** Searching looks through every setting, so it shows that pane. */
	function search(text: string) {
		find.query = text;
		if (text.trim() && pane !== 'all') show('all');
	}
</script>

<Dialog.Root {open} onOpenChange={(v) => !v && show(null)}>
	<Dialog.Content
		showCloseButton={false}
		data-settings
		class="flex h-[calc(var(--shell-h)-var(--keyboard-inset,0px))] max-w-none gap-0 overflow-hidden rounded-none p-0 ring-0 sm:max-w-none md:h-[min(38.75rem,calc(var(--shell-h)-4rem))] md:max-w-[min(57.5rem,calc(100%-3rem))] md:rounded-dialog md:ring-1"
		onOpenAutoFocus={(e) => {
			// The pane that is open, not the search field: a key pressed next belongs to the window.
			const tab = document.getElementById(`set-tab-${pane}`);
			if (!tab) return;
			e.preventDefault();
			tab.focus();
		}}
	>
		<Dialog.Description class="sr-only">Settings of this page and of azazel</Dialog.Description>
		<!-- With the pane beside the list, moving through the list shows each pane; on a phone a tab
		     opens its page only when it is pressed. -->
		<Tabs.Root
			orientation="vertical"
			activationMode={viewport.wide ? 'automatic' : 'manual'}
			bind:value={() => pane, (v) => show(v as SettingsPane)}
			class="h-full min-h-0 w-full gap-0"
		>
			{#if showList}
				<div class="flex min-h-0 shrink-0 flex-col bg-sidebar max-md:w-full md:w-52 md:border-r">
					{#if viewport.wide}
						<Dialog.Title class="sr-only">Settings</Dialog.Title>
					{:else}
						<div
							class="flex h-[calc(3.5rem+var(--notch))] shrink-0 items-center justify-between px-4 pt-(--notch)"
						>
							<Dialog.Title class={touch ? 'leading-(--control-touch)' : 'leading-(--control-sm)'}
								>Settings</Dialog.Title
							>
							<Button
								variant="ghost"
								size={touch ? 'icon-lg' : 'icon-sm'}
								class="-mr-1.5"
								aria-label="Close settings"
								onclick={() => show(null)}><X /></Button
							>
						</div>
					{/if}
					<div
						class="scroll-thin min-h-0 flex-1 overflow-y-auto overscroll-contain px-2 pb-[max(0.5rem,var(--safe-bottom))] md:py-2.5"
					>
						{#if viewport.wide}
							<InputGroup.Root class="mb-1.5">
								<InputGroup.Addon><Search /></InputGroup.Addon>
								<InputGroup.Input
									type="search"
									value={find.query}
									oninput={(e) => search(e.currentTarget.value)}
									placeholder="Search"
									aria-label="Search settings"
									autocomplete="off"
									spellcheck={false}
								/>
							</InputGroup.Root>
						{/if}
						<Tabs.List
							aria-label="Settings"
							class="w-full items-stretch justify-start gap-px rounded-none bg-transparent p-0"
						>
							{#each paneList as [id, label] (id)}
								<Tabs.Trigger
									value={id}
									id="set-tab-{id}"
									class="h-11 flex-none gap-2 rounded-lg px-2.5 text-base font-normal data-active:font-medium md:h-[1.875rem] {id ===
									'all'
										? 'mt-2'
										: ''}"
								>
									<span class="min-w-0 flex-1 truncate text-left" data-row-text>{label}</span>
									{#if !viewport.wide}<ChevronRight class="opacity-60" />{/if}
								</Tabs.Trigger>
							{/each}
						</Tabs.List>
					</div>
				</div>
			{:else}
				<Dialog.Title class="sr-only">Settings</Dialog.Title>
			{/if}
			{#if pane && View}
				<div class="relative flex min-h-0 min-w-0 flex-1 flex-col">
					{#if viewport.wide}
						<Button
							variant="ghost"
							size="icon-sm"
							class="absolute top-4 right-4 z-10 text-muted-foreground"
							aria-label="Close settings"
							onclick={() => show(null)}><X /></Button
						>
					{:else}
						<div
							class="flex h-[calc(3.5rem+var(--notch))] shrink-0 items-center gap-2 border-b px-4 pt-(--notch)"
						>
							<Button
								variant="ghost"
								size={touch ? 'icon-lg' : 'icon-sm'}
								class="-ml-1.5"
								aria-label="All settings panes"
								onclick={back}><ChevronLeft /></Button
							>
							<h2
								id="settings-title"
								class="min-w-0 flex-1 truncate text-title font-semibold {touch
									? 'leading-(--control-touch)'
									: 'leading-(--control-sm)'}"
							>
								{title}
							</h2>
							<Button
								variant="ghost"
								size={touch ? 'icon-lg' : 'icon-sm'}
								class="-mr-1.5"
								aria-label="Close settings"
								onclick={() => show(null)}><X /></Button
							>
						</div>
					{/if}
					<Tabs.Content
						bind:ref={body}
						value={pane}
						class="scroll-thin flex min-h-0 flex-1 flex-col gap-5 overflow-y-auto overscroll-contain p-4 pb-[max(1rem,var(--safe-bottom))] md:px-6 md:py-[1.375rem]"
						data-pane={pane}
					>
						{#if viewport.wide}
							<h2
								id="settings-title"
								class="shrink-0 truncate pr-10 text-title leading-[1.3125rem] font-semibold"
							>
								{title}
							</h2>
						{/if}
						{#key pane}<View />{/key}
					</Tabs.Content>
				</div>
			{/if}
		</Tabs.Root>
	</Dialog.Content>
</Dialog.Root>
