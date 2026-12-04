<script lang="ts">
	// The first screen of a device that is not paired yet, was signed out, or cannot reach the server:
	// the one command that makes a link, and a field to paste one. One card in the middle of the
	// window, as the Getting-In boards draw it.
	import GateCard from './GateCard.svelte';
	import { pairSecret } from '$lib/api';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Kbd } from '$lib/components/ui/kbd';
	import { Spinner } from '$lib/components/ui/spinner';
	import * as Alert from '$lib/components/ui/alert';
	import RotateCw from '@lucide/svelte/icons/rotate-cw';
	import Copy from '@lucide/svelte/icons/copy';
	import Check from '@lucide/svelte/icons/check';

	let {
		mode,
		error,
		left = false,
		onretry
	}: {
		mode: 'needs-link' | 'error';
		error: string | null;
		/** This device was signed in a moment ago, in this tab or another. */
		left?: boolean;
		onretry: () => void;
	} = $props();

	const COMMAND = 'azazel remote';
	let copied = $state(false);
	let pasted = $state('');
	let pasteError = $state<string | null>(null);

	async function copy() {
		try {
			await navigator.clipboard.writeText(COMMAND);
			copied = true;
			setTimeout(() => (copied = false), 1600);
		} catch {
			// The command stays selectable.
		}
	}

	// A link pasted from the terminal: this page opened with its `#pair=` secret.
	function link(e: SubmitEvent) {
		e.preventDefault();
		let url: URL | null = null;
		try {
			url = new URL(pasted.trim(), location.href);
		} catch {
			url = null;
		}
		if (!url || !/^https?:$/.test(url.protocol) || !pairSecret(url.hash)) {
			pasteError = 'That is not a link from azazel remote: it ends in #pair= and a code.';
			return;
		}
		pasteError = null;
		// Only the hash differs: the layout pairs on `hashchange`, without loading the page again.
		const here = location.origin + location.pathname + location.search;
		if (url.origin + url.pathname + url.search === here) location.hash = url.hash;
		else location.assign(url.href);
	}

	const title = $derived(
		mode === 'error'
			? 'Cannot reach azazel'
			: error
				? 'That link did not work'
				: left
					? 'This device is signed out'
					: 'Link this device'
	);
</script>

<GateCard data-welcome={mode}>
	<h1 class="text-page font-semibold">{title}</h1>
	{#if mode === 'error'}
		<p class="text-base text-muted-foreground" role="alert">{error}</p>
		<p class="text-base text-muted-foreground">
			Your sessions keep running on the computer. Check that it is on and that <code
				class="font-mono text-sm text-foreground">azazel remote</code
			> is still running there.
		</p>
		<Button class="self-start font-semibold" onclick={onretry}><RotateCw />Try again</Button>
	{:else}
		{#if error}
			<Alert.Root variant="destructive" role="alert" class="border-0 bg-destructive/10 px-3">
				<Alert.Description>{error.charAt(0).toUpperCase() + error.slice(1)}</Alert.Description>
			</Alert.Root>
		{/if}
		<p class="text-base text-muted-foreground">
			{#if left}
				Your sessions are still running on the computer. To get back in, run this command there and
				open the new link.
			{:else}
				On the computer that runs azazel, run this command. Then scan the code it shows, or open the
				link it prints.
			{/if}
		</p>
		<div
			class="flex h-(--control) items-center gap-2 rounded-lg border bg-sunken pr-1 pl-3"
			data-command
		>
			<code class="min-w-0 flex-1 truncate font-mono text-sm select-all">{COMMAND}</code>
			<Button
				variant="ghost"
				size="icon-sm"
				class="size-7"
				aria-label={copied ? 'Copied' : 'Copy the command'}
				onclick={copy}
			>
				{#if copied}<Check class="text-success" />{:else}<Copy />{/if}
			</Button>
		</div>
		<form class="flex flex-col gap-1.5" onsubmit={link}>
			<div class="flex gap-1.5">
				<Input
					aria-label="Paste a link"
					placeholder="Or paste a link"
					autocomplete="off"
					autocapitalize="none"
					spellcheck={false}
					aria-invalid={pasteError ? true : undefined}
					aria-describedby={pasteError ? 'paste-error' : undefined}
					class="flex-1 pointer-coarse:max-md:h-(--control-touch)"
					bind:value={pasted}
				/>
				<Button
					type="submit"
					class="font-semibold pointer-coarse:max-md:h-(--control-touch)"
					disabled={!pasted.trim()}>Link</Button
				>
			</div>
			{#if pasteError}
				<p id="paste-error" class="text-sm text-destructive" role="alert">{pasteError}</p>
			{/if}
		</form>
		<div class="flex items-center gap-2.5 text-base text-muted-foreground" role="status">
			<Spinner class="size-3.5" />
			<span>Waiting for a link</span>
		</div>
		<p class="text-sm text-muted-foreground">
			A link works once, for fifteen minutes. Press <Kbd>l</Kbd> in the terminal for another.
		</p>
	{/if}
</GateCard>
