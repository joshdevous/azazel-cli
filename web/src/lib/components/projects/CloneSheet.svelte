<script lang="ts">
	// "Clone from GitHub": signs GitHub in first when it is not, then lists the account's
	// repositories (narrowed by owner and by words) and clones the one picked into the workspaces.
	// A name typed as owner/repo that the list does not hold can be cloned too.
	import { untrack } from 'svelte';
	import { api, type GitHubState, type ProjectRow, type RepoRow } from '$lib/api';
	import { filterRepos, owners, validRepo } from '$lib/projects';
	import { viewport } from '$lib/media.svelte';
	import Sheet from '$lib/components/Sheet.svelte';
	import GitHubToken from './GitHubToken.svelte';
	import { Button } from '$lib/components/ui/button';
	import { Badge } from '$lib/components/ui/badge';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import * as InputGroup from '$lib/components/ui/input-group';
	import * as NativeSelect from '$lib/components/ui/native-select';
	import * as Alert from '$lib/components/ui/alert';
	import Search from '@lucide/svelte/icons/search';
	import Lock from '@lucide/svelte/icons/lock';
	import Check from '@lucide/svelte/icons/check';

	let {
		open,
		cloned,
		onclose,
		ondone
	}: {
		open: boolean;
		/** The `owner/repo` names already in the workspaces. */
		cloned: ReadonlySet<string>;
		onclose: () => void;
		ondone: (project: ProjectRow) => void;
	} = $props();

	let github = $state<GitHubState | null>(null);
	let repos = $state.raw<RepoRow[] | null>(null);
	let error = $state('');
	let query = $state('');
	let owner = $state('');
	let picked = $state('');
	let busy = $state(false);

	async function load() {
		error = '';
		try {
			github = await api.github();
			if (github.signed_in) await loadRepos();
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		}
	}
	async function loadRepos() {
		repos = null;
		try {
			repos = await api.githubRepos();
		} catch (e) {
			repos = [];
			error = e instanceof Error ? e.message : String(e);
		}
	}
	$effect(() => {
		if (!open) return;
		untrack(() => {
			github = null;
			repos = null;
			query = owner = picked = error = '';
			busy = false;
			void load();
		});
	});

	const shown = $derived(filterRepos(repos ?? [], query, owner));
	const ownerList = $derived(owners(repos ?? [], github?.login));
	const typed = $derived(query.trim());
	// A name typed in full that the list does not show can be cloned as it is.
	const typedRepo = $derived(
		validRepo(typed) &&
			!(repos ?? []).some((r) => r.full_name.toLowerCase() === typed.toLowerCase())
			? typed
			: ''
	);
	const target = $derived(picked || typedRepo);
	const row = $derived(viewport.coarse ? 'min-h-(--control-touch)' : 'min-h-(--control)');

	async function clone() {
		if (!target || busy) return;
		busy = true;
		error = '';
		try {
			ondone(await api.cloneProject(target));
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		} finally {
			busy = false;
		}
	}
</script>

<Sheet
	{open}
	title="Clone from GitHub"
	subtitle={github?.signed_in && github.login
		? `Signed in to GitHub as ${github.login}`
		: 'Into the workspaces folder on the server'}
	onclose={busy ? undefined : onclose}
	dismissible={!busy}
	data-clone-sheet
>
	{#if github === null && !error}
		<div class="flex flex-col gap-2 pt-1" aria-busy="true" aria-label="Asking GitHub">
			<Skeleton class="h-9 w-full" />
			<Skeleton class="h-24 w-full" />
		</div>
	{:else if github && !github.signed_in}
		<div class="flex flex-col gap-4 pt-1">
			<p class="text-sm text-muted-foreground">
				Sign GitHub in on the server first. Cloning, pushing and pull requests then use this
				account.
			</p>
			<GitHubToken
				onsignedin={(s) => {
					github = s;
					void loadRepos();
				}}
			/>
		</div>
	{:else if github}
		<div class="flex flex-col gap-3 pt-1">
			<div class="flex gap-2 max-sm:flex-col">
				<InputGroup.Root class="min-w-0 sm:flex-1 pointer-coarse:h-(--control-touch)">
					<InputGroup.Addon><Search /></InputGroup.Addon>
					<InputGroup.Input
						type="search"
						aria-label="Search repositories, or type owner/repo"
						placeholder="Search, or type owner/repo"
						autocomplete="off"
						autocapitalize="off"
						spellcheck="false"
						bind:value={query}
					/>
				</InputGroup.Root>
				{#if ownerList.length > 1}
					<NativeSelect.Root
						bind:value={owner}
						aria-label="Owner"
						class="sm:w-40 max-sm:w-full pointer-coarse:[&_select]:h-(--control-touch)"
					>
						<NativeSelect.Option value="">All owners</NativeSelect.Option>
						{#each ownerList as o (o)}
							<NativeSelect.Option value={o}>{o}</NativeSelect.Option>
						{/each}
					</NativeSelect.Root>
				{/if}
			</div>
			<ul
				class="scroll-thin flex max-h-72 flex-col gap-0.5 overflow-y-auto rounded-lg border p-1"
				aria-label="Repositories"
				data-repos
			>
				{#if repos === null}
					{#each [0, 1, 2] as i (i)}<li><Skeleton class="h-9 w-full" /></li>{/each}
				{:else}
					{#if typedRepo}
						<li>
							<button
								type="button"
								class="flex w-full items-center gap-2 rounded-md px-2.5 text-left text-sm hover:bg-accent {row} aria-pressed:bg-selected"
								aria-pressed={picked === '' ? 'true' : 'false'}
								onclick={() => (picked = '')}
							>
								<span class="min-w-0 flex-1 truncate"
									>Clone <span class="font-mono">{typedRepo}</span></span
								>
							</button>
						</li>
					{/if}
					{#each shown as r (r.full_name)}
						{@const done = cloned.has(r.full_name)}
						<li>
							<button
								type="button"
								class="flex w-full items-center gap-2 rounded-md px-2.5 py-1.5 text-left hover:bg-accent disabled:opacity-60 {row} aria-pressed:bg-selected"
								aria-pressed={picked === r.full_name ? 'true' : 'false'}
								disabled={done}
								onclick={() => (picked = picked === r.full_name ? '' : r.full_name)}
							>
								<span class="flex min-w-0 flex-1 flex-col">
									<span class="truncate font-mono text-(length:--text-label)">{r.full_name}</span>
									{#if r.description}<span class="truncate text-xs text-muted-foreground"
											>{r.description}</span
										>{/if}
								</span>
								{#if r.private}<Lock
										class="size-3.5 shrink-0 text-muted-foreground"
										aria-label="Private"
									/>{/if}
								{#if done}<Badge variant="outline">Cloned</Badge>
								{:else if picked === r.full_name}<Check class="size-4 shrink-0 text-success" />{/if}
							</button>
						</li>
					{:else}
						{#if !typedRepo}
							<li class="px-2.5 py-4 text-sm text-muted-foreground">
								{repos.length
									? 'No repository matches. Type the whole name as owner/repo to clone another.'
									: 'This account has no repositories. Type a name as owner/repo to clone one.'}
							</li>
						{/if}
					{/each}
				{/if}
			</ul>
		</div>
	{/if}
	{#if error}
		<Alert.Root variant="destructive" role="alert" class="mt-3">
			<Alert.Description>{error}</Alert.Description>
		</Alert.Root>
	{/if}
	{#snippet footer()}
		{#if github?.signed_in}
			<Button
				size={viewport.coarse ? 'lg' : 'default'}
				class="sm:min-w-36"
				disabled={!target || busy}
				onclick={clone}>{busy ? 'Cloning…' : target ? `Clone ${target}` : 'Clone'}</Button
			>
		{/if}
	{/snippet}
</Sheet>
