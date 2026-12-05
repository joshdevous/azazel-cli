<script lang="ts">
	// Starts a background session in a folder: one the server offers, one inside it, or (when bypass
	// is allowed on the computer) any folder typed in. A folder nobody trusted waits for the person
	// at the computer that runs `azazel remote` to allow it; on `azazel serve` the page asks instead.
	// On `azazel serve` with connected PCs, Where picks this server or a PC that is online, and the
	// folders are then the ones that PC shares.
	import { untrack } from 'svelte';
	import Segmented from '$lib/components/Segmented.svelte';
	import { Button } from '$lib/components/ui/button';
	import { Badge } from '$lib/components/ui/badge';
	import { Input } from '$lib/components/ui/input';
	import { newId } from '$lib/ids';
	import { Textarea } from '$lib/components/ui/textarea';
	import * as Field from '$lib/components/ui/field';
	import * as Alert from '$lib/components/ui/alert';
	import * as RadioGroup from '$lib/components/ui/radio-group';
	import { goto } from '$app/navigation';
	import { api } from '$lib/api';
	import { startSession } from '$lib/trust.svelte';
	import TrustDialog from './TrustDialog.svelte';
	import { app } from '$lib/app.svelte';
	import { newChat } from '$lib/newchat.svelte';
	import { resume } from '$lib/resume.svelte';
	import { sessions } from '$lib/sessions.svelte';
	import { basename } from '$lib/format';
	import { machines } from '$lib/machines.svelte';
	import { allowLabel, choosable, osLabel, whyNot } from '$lib/machines';
	import { MODES, type Folder, type Folders } from '$lib/protocol';
	import Sheet from './Sheet.svelte';
	import Folder_ from '@lucide/svelte/icons/folder';
	import FolderGit from '@lucide/svelte/icons/folder-git-2';
	import ChevronRight from '@lucide/svelte/icons/chevron-right';
	import ArrowUp from '@lucide/svelte/icons/arrow-up';
	import ShieldAlert from '@lucide/svelte/icons/shield-alert';
	import Check from '@lucide/svelte/icons/check';
	import Server from '@lucide/svelte/icons/server';
	import Monitor from '@lucide/svelte/icons/monitor';

	/** Where the session's files and commands are: '' is this server, else a PC's id. */
	let where = $state('');
	// Connected PCs are part of `azazel serve`, for a browser with full access.
	const pcs = $derived(app.accounts && app.fullAccess && app.canControl);
	const pc = $derived(where ? (machines.rows.find((m) => m.id === where) ?? null) : null);
	let listing = $state<Folders | null>(null);
	let loading = $state(false);
	let error = $state<string | null>(null);
	let cwd = $state('');
	let prompt = $state('');
	let mode = $state<string>('');
	let busy = $state(false);
	// The same request sent again (a retry, a double tap) starts nothing new.
	let requestId = $state('');

	const chosen = $derived(listing?.folders.find((f) => f.path === cwd.trim()) ?? null);
	// On `azazel serve` (an account) the page asks instead, so nothing waits for the computer.
	const asks = $derived(
		!where &&
			!app.accounts &&
			!listing?.anywhere &&
			(chosen ? !chosen.trusted : cwd.trim() !== '' && !known(cwd.trim()))
	);
	const modes = $derived(MODES.filter((m) => m !== 'bypass' || app.me?.allow_bypass));

	// Folders seen in any listing, so that one picked from inside a folder keeps its trust.
	let seen = $state<Folder[]>([]);
	function known(path: string) {
		return seen.find((f) => f.path === path)?.trusted ?? false;
	}

	/** Which listing is current: an answer for a place no longer picked is dropped. */
	let turn = 0;
	async function load(under?: string) {
		const mine = ++turn;
		const at = where;
		loading = true;
		error = null;
		try {
			const got = at ? await api.machineFolders(at) : await api.folders(under);
			if (mine !== turn) return;
			listing = got;
			seen = [
				...seen.filter((f) => !listing!.folders.some((g) => g.path === f.path)),
				...listing.folders
			];
		} catch (e) {
			if (mine !== turn) return;
			listing = null;
			error = e instanceof Error ? e.message : String(e);
		} finally {
			if (mine === turn) loading = false;
		}
	}

	/** Picks this server or a PC: its folders replace the others, and the folder is chosen again. */
	function pick(id: string) {
		if (id === where) return;
		where = id;
		cwd = '';
		listing = null;
		void load();
	}

	// The PCs, read when the sheet opens and every few seconds while it is open: one that comes online
	// becomes choosable, one that goes away is no longer.
	$effect(() => {
		if (!newChat.open || !pcs) return;
		void machines.load();
		const timer = setInterval(() => {
			if (document.visibilityState === 'visible') void machines.load();
		}, 5000);
		return () => clearInterval(timer);
	});

	$effect(() => {
		if (!newChat.open) return;
		where = newChat.machine ?? '';
		listing = null;
		cwd = newChat.cwd ?? '';
		prompt = '';
		mode = '';
		busy = false;
		error = null;
		seen = [];
		requestId = newId();
		// `load` reads `where`: picking a place must not open the sheet afresh.
		untrack(() => void load());
	});

	async function start() {
		const folder = cwd.trim();
		if (!folder || busy) return;
		busy = true;
		error = null;
		try {
			const id = await startSession({
				cwd: folder,
				prompt: prompt.trim() || undefined,
				mode: mode || undefined,
				request_id: requestId,
				machine: where || undefined
			});
			// "Not now": nothing started, and the next try is a new request.
			if (id === null) {
				requestId = newId();
				return;
			}
			newChat.close();
			void sessions.refresh();
			await goto(`/s/${encodeURIComponent(id)}`);
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
			// A refusal is final for this request; asking again is a new one.
			requestId = newId();
		} finally {
			busy = false;
		}
	}

	// A PC lists the folders it shares, not what is inside them.
	function canOpen(f: Folder) {
		return !where && (f.kind !== 'project' || !!listing?.anywhere);
	}
	const startable = $derived(!where || (pc !== null && choosable(pc)));
</script>

<Sheet
	open={newChat.open}
	title="New chat"
	subtitle={pc
		? `It runs on this server, with its files and commands on ${pc.name}`
		: 'It runs on the computer, in the background'}
	onclose={() => newChat.close()}
>
	<form
		id="new-chat"
		onsubmit={(e) => {
			e.preventDefault();
			void start();
		}}
	>
		<Field.Group class="gap-4">
			{#if pcs && machines.rows.length}
				<Field.Field>
					<Field.Label id="new-chat-where">Where</Field.Label>
					<RadioGroup.Root
						aria-labelledby="new-chat-where"
						value={where || 'server'}
						onValueChange={(v) => pick(v === 'server' ? '' : v)}
						class="grid-cols-1 gap-1.5 sm:grid-cols-2"
						data-where
					>
						{@render place(
							'server',
							'This server',
							app.accounts ? 'Its workspaces and projects' : 'Its folders',
							false,
							null
						)}
						{#each machines.rows as m (m.id)}
							{@const why = whyNot(m)}
							{@render place(
								m.id,
								m.name,
								why ?? `${osLabel(m.os)} · ${allowLabel(m.allow)}`,
								why !== null && m.id !== where,
								m.online
							)}
						{/each}
					</RadioGroup.Root>
				</Field.Field>
			{/if}
			<Field.Field>
				<Field.Label for="new-chat-folder">{pc ? `Folder on ${pc.name}` : 'Folder'}</Field.Label>
				<Input
					id="new-chat-folder"
					class="font-mono text-xs md:text-xs"
					placeholder={listing?.anywhere && !where ? '~/projects/app' : 'Pick a folder below'}
					autocomplete="off"
					spellcheck="false"
					bind:value={cwd}
				/>
				<!-- The folders to pick from: one bordered list, with the way up and back at its edges. -->
				<div class="overflow-hidden rounded-lg border" data-folders>
					{#if listing?.at}
						<div class="flex items-center gap-1 border-b p-1">
							<Button
								variant="ghost"
								size="icon-sm"
								aria-label="Up"
								onclick={() => load(listing?.parent ?? undefined)}><ArrowUp /></Button
							>
							<span class="min-w-0 flex-1 truncate font-mono text-xs text-muted-foreground"
								>{listing.at}</span
							>
							<Button variant="ghost" size="sm" onclick={() => (cwd = listing?.at ?? '')}
								>Use this folder</Button
							>
						</div>
					{/if}
					<ul
						class="scroll-thin grid max-h-64 grid-cols-1 gap-0.5 overflow-y-auto p-1"
						aria-label="Folders"
					>
						{#each listing?.folders ?? [] as f (f.path)}
							<li class="flex items-center gap-0.5">
								<Button
									variant="ghost"
									class="min-w-0 flex-1 justify-start font-normal aria-[current=true]:bg-selected"
									aria-current={f.path === cwd.trim() ? 'true' : undefined}
									disabled={!f.startable}
									onclick={() => (cwd = f.path)}
								>
									{#if f.kind === 'project'}
										<FolderGit class="text-muted-foreground" />
									{:else}
										<Folder_ class="text-muted-foreground" />
									{/if}
									<span class="min-w-0 flex-1 truncate text-left font-mono text-xs" data-row-text
										>{listing?.at ? basename(f.path) : f.name}</span
									>
									{#if !f.trusted}<Badge variant="outline">untrusted</Badge>{/if}
									{#if f.path === cwd.trim()}<Check class="text-success" />{/if}
								</Button>
								{#if canOpen(f)}
									<Button
										variant="ghost"
										size="icon-sm"
										class="shrink-0"
										aria-label="Open {f.name}"
										onclick={() => load(f.path)}><ChevronRight /></Button
									>
								{:else if (listing?.folders ?? []).some(canOpen)}
									<!-- The place of the button, kept so that the badges of every row end on one line. -->
									<span class="size-(--control-sm) shrink-0" aria-hidden="true"></span>
								{/if}
							</li>
						{:else}
							<li class="px-2 py-4 text-sm text-muted-foreground">
								{loading
									? 'Looking for folders…'
									: pc
										? `${pc.name} shares no folder. Add some to [connect] folders on it.`
										: listing?.at
											? 'No folders in here.'
											: 'No folders yet. Add some to `[remote] folders` on the computer, or start a session there once.'}
							</li>
						{/each}
					</ul>
					{#if listing?.at}
						<div class="border-t p-1">
							<Button
								variant="ghost"
								size="sm"
								class="w-full justify-start font-normal text-muted-foreground"
								onclick={() => load()}>Back to the start</Button
							>
						</div>
					{/if}
				</div>
			</Field.Field>

			<Field.Field>
				<Field.Label for="new-chat-prompt">First message</Field.Label>
				<Textarea
					id="new-chat-prompt"
					placeholder="Optional: the session waits for you without one"
					bind:value={prompt}
				/>
			</Field.Field>

			<Field.Field>
				<Field.Label id="new-chat-mode">Permission mode</Field.Label>
				<Segmented
					labelledby="new-chat-mode"
					bind:value={mode}
					options={[
						{ value: '', label: 'default' },
						...modes.map((m) => ({
							value: m,
							label: m,
							class: m === 'bypass' ? 'text-destructive data-[state=on]:text-destructive' : ''
						}))
					]}
				/>
			</Field.Field>

			{#if asks}
				<Alert.Root>
					<ShieldAlert class="text-warning" />
					<Alert.Description>
						This folder is not trusted. The session starts once someone at the computer allows it in
						the azazel terminal there.
					</Alert.Description>
				</Alert.Root>
			{/if}
			{#if error}
				<Alert.Root variant="destructive" role="alert">
					<Alert.Description>{error}</Alert.Description>
				</Alert.Root>
			{/if}
		</Field.Group>
	</form>
	{#snippet footer()}
		{#if resume.available}
			<Button
				variant="ghost"
				class="font-normal text-muted-foreground sm:mr-auto"
				onclick={() => {
					newChat.close();
					resume.show();
				}}>Continue an earlier session…</Button
			>
		{/if}
		<Button
			type="submit"
			form="new-chat"
			class="sm:min-w-36"
			disabled={!cwd.trim() || busy || !startable}
		>
			{busy ? (asks ? 'Waiting for the computer to allow it…' : 'Starting…') : 'Start'}
		</Button>
	{/snippet}
</Sheet>
<!-- One place to work: this server or a PC. A PC that is offline or shares nothing is shown with the
     reason, and cannot be picked. -->
{#snippet place(
	value: string,
	name: string,
	hint: string,
	disabled: boolean,
	online: boolean | null
)}
	<Field.Label for="new-chat-where-{value}" class="min-w-0">
		<Field.Field orientation="horizontal" class="min-h-11 min-w-0 gap-2.5" data-where-place={value}>
			<RadioGroup.Item {value} id="new-chat-where-{value}" {disabled} />
			<Field.Content class="min-w-0">
				<Field.Title class="flex w-full min-w-0 items-center gap-1.5">
					{#if online === null}
						<Server class="size-3.5 shrink-0 text-muted-foreground" aria-hidden="true" />
					{:else}
						<Monitor class="size-3.5 shrink-0 text-muted-foreground" aria-hidden="true" />
					{/if}
					<span class="min-w-0 truncate">{name}</span>
					{#if online !== null}
						<span
							class="size-1.5 shrink-0 rounded-full {online ? 'bg-primary' : 'bg-label'}"
							aria-hidden="true"
						></span>
					{/if}
				</Field.Title>
				<Field.Description class="truncate text-xs">{hint}</Field.Description>
			</Field.Content>
		</Field.Field>
	</Field.Label>
{/snippet}

<!-- Here because this component is on the page whenever a session can be started or resumed. -->
<TrustDialog />
