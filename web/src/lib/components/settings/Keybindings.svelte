<script lang="ts">
	// Every action with its key: record a new one, see what it would collide with, put the default back.
	// The choice is kept on the server, so every browser has it.
	import { ACTIONS, comboOf, conflict, keyOf, type Action } from '$lib/actions';
	import { keys } from '$lib/keys.svelte';
	import { app } from '$lib/app.svelte';
	import { isMac, keysOf } from '$lib/shortcuts';
	import { toasts } from '$lib/toasts.svelte';
	import { Button } from '$lib/components/ui/button';
	import * as Kbd from '$lib/components/ui/kbd';
	import Section from './Section.svelte';
	import Row from './Row.svelte';

	const mac = isMac(typeof navigator === 'undefined' ? '' : navigator.platform);
	const bindable = ACTIONS.filter((a) => !a.id.startsWith('session-') && a.id !== 'find');
	let recording = $state<string | null>(null);
	let pending = $state<{ id: string; combo: string; other: Action } | null>(null);

	const fail = (e: unknown) => toasts.push(e instanceof Error ? e.message : String(e), 'error');
	async function save(id: string, combo: string | null) {
		pending = null;
		recording = null;
		await keys.set(id, combo).catch(fail);
	}
	function record(e: KeyboardEvent, id: string) {
		e.preventDefault();
		e.stopPropagation();
		if (e.key === 'Tab' && !e.ctrlKey && !e.metaKey) {
			recording = null;
			return;
		}
		const combo = comboOf(e, mac);
		if (!combo) return;
		const other = conflict(id, combo, ACTIONS, keys.map);
		if (other) {
			pending = { id, combo, other };
			recording = null;
		} else void save(id, combo);
	}
</script>

<Section title="Keybindings">
	{#each bindable as a (a.id)}
		{@const combo = keyOf(a, keys.map)}
		<Row label={a.title}>
			<div class="flex flex-wrap items-center justify-end gap-2" data-binding={a.id}>
				{#if recording === a.id}
					<Button
						variant="outline"
						size="sm"
						autofocus
						aria-label="Press the new key for {a.title}"
						onkeydown={(e) => record(e, a.id)}
						onblur={() => (recording = null)}>Press a key…</Button
					>
				{:else}
					{#if combo}
						<Kbd.Group class="shrink-0">
							{#each keysOf(combo, mac) as k (k)}<Kbd.Root>{k}</Kbd.Root>{/each}
						</Kbd.Group>
					{:else}
						<span class="text-sm text-muted-foreground">No key</span>
					{/if}
					{#if app.canControl}
						<Button
							variant="outline"
							size="sm"
							aria-label="Change the key of {a.title}"
							onclick={() => (recording = a.id)}>Change</Button
						>
						{#if a.id in keys.map}
							<Button
								variant="ghost"
								size="sm"
								aria-label="Reset the key of {a.title}"
								onclick={() => save(a.id, null)}>Reset</Button
							>
						{/if}
					{/if}
				{/if}
			</div>
		</Row>
		{#if pending?.id === a.id}
			<p class="px-1 pb-2 text-sm text-destructive" role="alert" data-conflict>
				{keysOf(pending.combo, mac).join(mac ? '' : '+')} is already “{pending.other.title}”.
				<Button variant="link" size="sm" onclick={() => save(a.id, pending!.combo)}
					>Use it here, and unbind the other</Button
				>
				<Button variant="ghost" size="sm" onclick={() => (pending = null)}>Cancel</Button>
			</p>
		{/if}
	{/each}
</Section>
