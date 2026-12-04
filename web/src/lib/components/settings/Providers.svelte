<script lang="ts">
	// The model providers of the computer: which are signed in, and signing in or out from here.
	// A key goes to the computer and is never read back; a browser sign-in ends with a code or an
	// address pasted here. Both need a control device with full access.
	import { onMount } from 'svelte';
	import { app } from '$lib/app.svelte';
	import { api, type ProviderRow } from '$lib/api';
	import { toasts } from '$lib/toasts.svelte';
	import Sheet from '$lib/components/Sheet.svelte';
	import * as AlertDialog from '$lib/components/ui/alert-dialog';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Loaded } from './load.svelte';
	import { beginSignIn, finishSignIn, saveKey, signOut, status, type SignIn } from './providers';
	import Unavailable from './Unavailable.svelte';
	import Section from './Section.svelte';
	import Row from './Row.svelte';
	import Note from './Note.svelte';
	import ExternalLink from '@lucide/svelte/icons/external-link';

	const allowed = $derived(app.canControl && app.fullAccess);
	const rows = new Loaded<ProviderRow[]>(() => api.providers());
	// Without full access the server only refuses: it is not asked.
	onMount(() => {
		if (allowed) void rows.load();
	});

	/** The provider the sheet is for; kept while the sheet closes, so its title does not change. */
	let target = $state<ProviderRow | null>(null);
	let open = $state(false);
	let key = $state('');
	let code = $state('');
	let begun = $state<SignIn | null>(null);
	let busy = $state(false);
	let error = $state('');
	let leaving = $state<ProviderRow | null>(null);

	const said = (e: unknown) => (e instanceof Error ? e.message : String(e));
	function show(p: ProviderRow) {
		target = p;
		key = code = error = '';
		begun = null;
		open = true;
	}
	/** What was typed is forgotten with the sheet. */
	function close() {
		open = false;
		key = code = error = '';
		begun = null;
	}
	async function run(what: () => Promise<void>, done: string) {
		if (busy) return;
		busy = true;
		error = '';
		try {
			await what();
			close();
			toasts.push(done, 'success', 2500);
			void rows.load(true);
		} catch (e) {
			error = said(e);
		} finally {
			// A key that was sent is not kept in the field, whether or not it was taken.
			key = '';
			busy = false;
		}
	}
	const keep = (p: ProviderRow) =>
		run(() => saveKey(p.id, key), `${p.name}: the key is saved on the computer.`);
	const finish = (p: ProviderRow, s: SignIn) =>
		run(() => finishSignIn(s, code), `${p.name}: signed in.`);
	async function begin(p: ProviderRow) {
		if (busy) return;
		busy = true;
		error = '';
		try {
			begun = await beginSignIn(p.id);
		} catch (e) {
			error = said(e);
		} finally {
			busy = false;
		}
	}
	async function leave(p: ProviderRow) {
		leaving = null;
		try {
			await signOut(p.id);
			toasts.push(`${p.name}: signed out.`, 'success', 2500);
		} catch (e) {
			toasts.push(said(e), 'error');
		}
		void rows.load(true);
	}
</script>

<Section title="Providers" foot="Signing in from a remote page needs full access.">
	{#if !allowed}
		<Note data-unavailable>
			{app.canControl
				? 'Providers are set up at the computer (azazel login). This page can do it once full access is turned on there ([remote] full_access).'
				: 'Providers: not available from this device.'}
		</Note>
	{:else if rows.state !== 'ready'}
		<Unavailable of={rows} what="providers" />
	{:else}
		<ul aria-label="Providers">
			{#each rows.data ?? [] as p (p.id)}
				<li class="border-b last:border-b-0" data-provider={p.id}>
					<Row label={p.name} hint={status(p)} orientation="responsive" class="border-b-0">
						<div class="flex shrink-0 flex-wrap items-center gap-2">
							{#if p.signed_in}
								<Button
									variant="outline"
									size="sm"
									aria-label="Replace the key or sign-in of {p.name}"
									onclick={() => show(p)}>Replace key</Button
								>
								<Button
									variant="outline"
									size="sm"
									aria-label="Sign out of {p.name}"
									onclick={() => (leaving = p)}>Sign out</Button
								>
							{:else}
								<Button
									variant="outline"
									size="sm"
									aria-label="Sign in to {p.name}"
									onclick={() => show(p)}>Sign in</Button
								>
							{/if}
						</div>
					</Row>
				</li>
			{:else}
				<li><Note>This computer lists no provider that takes a key or a sign-in.</Note></li>
			{/each}
		</ul>
	{/if}
</Section>

<Sheet {open} title="Sign in to {target?.name ?? ''}" onclose={close} data-provider-sheet>
	{#if target}
		{@const p = target}
		<div class="flex flex-col gap-5 pt-1">
			<Section
				title="Paste an API key"
				foot="Kept on the computer. A saved key is never shown back."
			>
				<Row label="API key" for="provider-key" orientation="vertical">
					<form
						class="flex min-w-0 gap-2"
						onsubmit={(e) => {
							e.preventDefault();
							void keep(p);
						}}
					>
						<!-- Not a password of this page: no manager should offer to keep or fill it. -->
						<Input
							id="provider-key"
							type="password"
							class="h-(--control-sm) min-w-0 flex-1 font-mono text-xs md:text-xs"
							bind:value={key}
							autocomplete="off"
							autocapitalize="off"
							spellcheck="false"
							data-1p-ignore
							data-lpignore="true"
						/>
						<Button type="submit" variant="outline" size="sm" disabled={busy || !key.trim()}
							>Save key</Button
						>
					</form>
				</Row>
			</Section>

			<Section
				title="Sign in with the browser"
				foot="A sign-in stays open for 10 minutes. A provider that shows a device code is signed in with azazel login on the computer."
			>
				<Row
					label="Open the sign-in page"
					hint="Sign in there, on any device, then come back with what it ends at"
					orientation="responsive"
				>
					{#if begun}
						<Button
							variant="outline"
							size="sm"
							class="shrink-0"
							href={begun.url}
							target="_blank"
							rel="noopener noreferrer"
							data-provider-link>Open <ExternalLink /></Button
						>
					{:else}
						<Button
							variant="outline"
							size="sm"
							class="shrink-0"
							disabled={busy}
							onclick={() => begin(p)}>Get a link</Button
						>
					{/if}
				</Row>
				{#if begun}
					{@const s = begun}
					<Row
						label="Paste the code or the address"
						hint="The code the page shows, or the address you land on"
						for="provider-code"
						orientation="vertical"
					>
						<form
							class="flex min-w-0 gap-2"
							onsubmit={(e) => {
								e.preventDefault();
								void finish(p, s);
							}}
						>
							<Input
								id="provider-code"
								class="h-(--control-sm) min-w-0 flex-1 font-mono text-xs md:text-xs"
								bind:value={code}
								autocomplete="off"
								autocapitalize="off"
								spellcheck="false"
							/>
							<Button type="submit" variant="outline" size="sm" disabled={busy || !code.trim()}
								>Finish</Button
							>
						</form>
					</Row>
				{/if}
			</Section>
			{#if error}
				<p class="px-3 text-(length:--text-label) leading-[1.125rem] text-destructive" role="alert">
					{error}
				</p>
			{/if}
		</div>
	{/if}
</Sheet>

<AlertDialog.Root open={leaving !== null} onOpenChange={(v) => !v && (leaving = null)}>
	<AlertDialog.Content>
		<AlertDialog.Header>
			<AlertDialog.Title>Sign out of {leaving?.name}?</AlertDialog.Title>
			<AlertDialog.Description>
				The computer forgets its stored key or sign-in. Every session on it stops using this
				provider, unless a key comes from the environment.
			</AlertDialog.Description>
		</AlertDialog.Header>
		<AlertDialog.Footer>
			<AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
			<Button variant="destructive" onclick={() => leaving && leave(leaving)}>Sign out</Button>
		</AlertDialog.Footer>
	</AlertDialog.Content>
</AlertDialog.Root>
