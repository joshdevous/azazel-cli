<script lang="ts">
	// Every key of the page, from the one registry: record a new one, see what it would collide with,
	// remove or reset it. The choice is kept on the server, so every browser has it.
	import { ACTIONS, comboOf, conflict, keyOf, type Action } from '$lib/actions';
	import { keys } from '$lib/keys.svelte';
	import { app } from '$lib/app.svelte';
	import { COMPOSER_KEYS, isMac, keysOf } from '$lib/shortcuts';
	import { toasts } from '$lib/toasts.svelte';
	import { Button } from '$lib/components/ui/button';
	import * as Kbd from '$lib/components/ui/kbd';
	import Section from './Section.svelte';
	import Row from './Row.svelte';
	import Note from './Note.svelte';

	const mac = isMac(typeof navigator === 'undefined' ? '' : navigator.platform);
	const join = (combo: string) => keysOf(combo, mac).join(mac ? '' : '+');
	// The nine session keys are one row; Find belongs to the chat.
	const fixed = (a: Action) => a.id === 'find' || a.id.startsWith('session-');
	const bindable = ACTIONS.filter((a) => !fixed(a));
	const jump = ACTIONS.find((a) => a.id === 'session-1')!;
	let recording = $state<string | null>(null);
	let pending = $state<{ id: string; combo: string; other: Action } | null>(null);
	let refused = $state<{ id: string; message: string } | null>(null);
	let said = $state('');

	const fail = (e: unknown) => toasts.push(e instanceof Error ? e.message : String(e), 'error');
	async function save(id: string, combo: string | null, other?: string) {
		const title = ACTIONS.find((a) => a.id === id)?.title ?? id;
		pending = refused = null;
		recording = null;
		try {
			await keys.patch(other ? { [other]: '', [id]: combo } : { [id]: combo });
			said = combo ? `${title}: ${join(combo)}` : `${title}: no key`;
		} catch (e) {
			fail(e);
		}
		document.querySelector<HTMLElement>(`[data-binding="${id}"] [data-change]`)?.focus();
	}
	function record(e: KeyboardEvent, id: string) {
		if (e.key === 'Tab' && !e.ctrlKey && !e.metaKey) return;
		e.preventDefault();
		e.stopPropagation();
		if (e.key === 'Escape') {
			recording = null;
			document.querySelector<HTMLElement>(`[data-binding="${id}"] [data-change]`)?.focus();
			return;
		}
		const combo = comboOf(e, mac);
		if (!combo) return;
		const other = conflict(id, combo, ACTIONS, keys.map);
		if (other && fixed(other)) {
			refused = { id, message: `${join(combo)} is kept for “${other.title}”.` };
			recording = null;
		} else if (other) {
			pending = { id, combo, other };
			recording = null;
		} else void save(id, combo);
	}
	const focus = (el: HTMLElement) => el.focus();
	const changed = $derived(Object.keys(keys.map));
	/** Puts every key back; the server takes twenty changes in one write. */
	async function restore() {
		try {
			const ids = [...changed];
			for (let i = 0; i < ids.length; i += 20)
				await keys.patch(Object.fromEntries(ids.slice(i, i + 20).map((id) => [id, null])));
			said = 'Every key is the default again.';
		} catch (e) {
			fail(e);
		}
	}
</script>

<Section title="Anywhere">
	{#each bindable as a (a.id)}
		{@const combo = keyOf(a, keys.map)}
		<Row label={a.title} orientation="responsive">
			<div class="flex shrink-0 flex-wrap items-center justify-end gap-2" data-binding={a.id}>
				{#if recording === a.id}
					<Button
						variant="outline"
						size="sm"
						{@attach focus}
						aria-label="Press the new key for {a.title}, or Escape to cancel"
						onkeydown={(e) => record(e, a.id)}
						onblur={() => (recording = null)}>Press a key…</Button
					>
				{:else}
					{#if combo}
						<Kbd.Group class="shrink-0">
							{#each keysOf(combo, mac) as k, i (i)}<Kbd.Root>{k}</Kbd.Root>{/each}
						</Kbd.Group>
					{:else}
						<span class="text-sm text-muted-foreground">No key</span>
					{/if}
					{#if app.canControl}
						<Button
							variant="outline"
							size="sm"
							data-change
							aria-label="Change the key of {a.title}"
							onclick={() => (recording = a.id)}>Change</Button
						>
						{#if combo}
							<Button
								variant="ghost"
								size="sm"
								aria-label="Remove the key of {a.title}"
								onclick={() => save(a.id, '')}>No key</Button
							>
						{/if}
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
			<Note role="alert" class="border-b text-destructive" data-conflict>
				{join(pending.combo)} is already “{pending.other.title}”.
				<Button
					variant="link"
					size="sm"
					onclick={() => save(a.id, pending!.combo, pending!.other.id)}
					>Use it here, and unbind the other</Button
				>
				<Button variant="ghost" size="sm" onclick={() => (pending = null)}>Cancel</Button>
			</Note>
		{:else if refused?.id === a.id}
			<Note role="alert" class="border-b text-destructive" data-conflict>
				{refused.message}
			</Note>
		{/if}
	{/each}
	<Row label="Jump to session 1–9" orientation="responsive">
		<div class="flex shrink-0 flex-wrap items-center justify-end gap-2" data-binding="session-jump">
			{#if keyOf(jump, keys.map)}
				<Kbd.Group class="shrink-0"
					><Kbd.Root>{mac ? '⌘' : 'Ctrl'}</Kbd.Root><Kbd.Root>1–9</Kbd.Root></Kbd.Group
				>
				{#if app.canControl}
					<Button
						variant="ghost"
						size="sm"
						aria-label="Remove the keys that jump to a session"
						onclick={() => save('session-jump', '')}>No key</Button
					>
				{/if}
			{:else}
				<span class="text-sm text-muted-foreground">No key</span>
				{#if app.canControl}
					<Button
						variant="outline"
						size="sm"
						aria-label="Reset the keys that jump to a session"
						onclick={() => save('session-jump', null)}>Reset</Button
					>
				{/if}
			{/if}
		</div>
	</Row>
	<Row label="Find in the chat">
		<Kbd.Group class="shrink-0"
			>{#each keysOf('mod+f', mac) as k, i (i)}<Kbd.Root>{k}</Kbd.Root>{/each}</Kbd.Group
		>
	</Row>
</Section>
<p class="sr-only" role="status" aria-live="polite">{said}</p>

<Section title="In the message box">
	{#each COMPOSER_KEYS as [combo, label] (combo)}
		<Row {label}>
			<Kbd.Group class="shrink-0"
				>{#each keysOf(combo, mac) as k, i (i)}<Kbd.Root>{k}</Kbd.Root>{/each}</Kbd.Group
			>
		</Row>
	{/each}
</Section>

{#if app.canControl}
	<Section title="Reset">
		<Row label="Restore default keys" hint="Change puts a new key on an action above">
			<Button
				variant="outline"
				size="sm"
				class="shrink-0"
				disabled={!changed.length}
				aria-label="Restore default keys"
				onclick={restore}>Reset</Button
			>
		</Row>
	</Section>
{/if}
