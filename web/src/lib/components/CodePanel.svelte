<script lang="ts">
	// The Code tab, read-only: Changes (the files the session touched, each with its diff) and Files
	// (one folder level at a time) with a viewer. Loaded when the tab is first opened. A file up to
	// WHOLE bytes opens whole in CodeMirror; a larger one is read one range (1 MiB) at a time, so a
	// 100 MB log never sits in the browser.
	import { onDestroy, untrack } from 'svelte';
	import type { Session } from '$lib/session/session.svelte';
	import type { ChangedFile, FileRange, TreeEntry } from '$lib/protocol';
	import Segmented from '$lib/components/Segmented.svelte';
	import DiffView from '$lib/components/DiffView.svelte';
	import GitPanel from '$lib/components/GitPanel.svelte';
	import { Button } from '$lib/components/ui/button';
	import { Badge } from '$lib/components/ui/badge';
	import Folder from '@lucide/svelte/icons/folder';
	import FileText from '@lucide/svelte/icons/file-text';
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';
	import ChevronLeft from '@lucide/svelte/icons/chevron-left';
	import ChevronRight from '@lucide/svelte/icons/chevron-right';
	import type { EditorView } from '@codemirror/view';

	let { session, active = true }: { session: Session; active?: boolean } = $props();

	const WHOLE = 4 * 1024 * 1024;
	const RANGE = 1024 * 1024;

	let view = $state<'changes' | 'history' | 'files'>('changes');
	let error = $state<string | null>(null);

	// Changes
	let git = $state(true);
	let files = $state.raw<ChangedFile[]>([]);
	let loadedChanges = $state(false);
	let openDiff = $state<string | null>(null);
	let patch = $state<string | null>(null);
	let patchError = $state(false);

	let changesSeq = 0;
	async function loadChanges() {
		const mine = ++changesSeq;
		try {
			const r = await session.sessionDiff();
			if (mine !== changesSeq) return;
			git = r.git;
			files = r.files;
			error = null;
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		} finally {
			loadedChanges = true;
		}
		const was = openDiff;
		if (was && files.some((f) => f.path === was)) await showDiff(was, true);
	}
	async function showDiff(path: string, keep = false) {
		if (!keep && openDiff === path) {
			openDiff = null;
			return;
		}
		openDiff = path;
		patch = null;
		patchError = false;
		try {
			const r = await session.sessionDiff(path);
			if (openDiff === path) patch = r.patch ?? '';
		} catch (e) {
			if (openDiff !== path) return;
			patchError = true;
			patch = e instanceof Error ? e.message : String(e);
		}
	}
	// Refreshes when a tool call that writes finishes, not by polling.
	$effect(() => {
		void session.writes;
		if (active) untrack(() => void loadChanges());
	});

	// Files
	let dir = $state('');
	let entries = $state.raw<TreeEntry[]>([]);
	let truncated = $state(false);
	let listed = $state(false);
	async function open(path: string) {
		try {
			const r = await session.listTree(path);
			dir = r.path;
			entries = r.entries;
			truncated = r.truncated;
			error = null;
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		} finally {
			listed = true;
		}
	}
	$effect(() => {
		if (view === 'files' && !listed && active) untrack(() => void open(''));
	});
	const join = (name: string) => (dir ? `${dir}/${name}` : name);
	const up = () => open(dir.split('/').slice(0, -1).join('/'));

	// The viewer
	let current = $state<{ path: string; range: FileRange } | null>(null);
	let note = $state<string | null>(null);
	let host = $state<HTMLElement | null>(null);
	let cm: EditorView | null = null;

	let wanted = '';
	async function show(path: string) {
		error = null;
		note = null;
		current = null;
		wanted = path;
		try {
			const first = await session.readFile(path, 0);
			if (wanted !== path) return;
			if (first.binary) {
				current = { path, range: first };
				note = 'This file is binary and is not shown.';
				return;
			}
			if (first.size <= WHOLE) {
				let text = first.text;
				let at = first.offset + first.len;
				while (at < first.size) {
					const next = await session.readFile(path, at);
					if (wanted !== path) return;
					if (next.len === 0) break;
					text += next.text;
					at = next.offset + next.len;
				}
				current = { path, range: { ...first, text, len: first.size } };
			} else current = { path, range: first };
		} catch (e) {
			if (wanted !== path) return;
			// The list is what is shown when a file did not open, so the message goes there.
			error = e instanceof Error ? e.message : String(e);
		}
	}
	async function step(by: number) {
		if (!current) return;
		const { path, range } = current;
		const at = by > 0 ? range.offset + range.len : Math.max(0, range.offset - RANGE);
		if (at >= range.size) return;
		try {
			const next = await session.readFile(path, at);
			if (current?.path !== path) return;
			current = { path, range: { ...next, lines: range.lines, sha256: range.sha256 } };
			note = null;
		} catch (e) {
			if (current?.path !== path) return;
			note = e instanceof Error ? e.message : String(e);
		}
	}
	$effect(() => {
		const c = current;
		const el = host;
		cm?.destroy();
		cm = null;
		if (!c || !el || c.range.binary) return;
		let gone = false;
		void import('$lib/code/cm').then(async ({ readOnlyView }) => {
			const v = await readOnlyView(el, c.range.text, c.path);
			if (gone) v.destroy();
			else cm = v;
		});
		return () => (gone = true);
	});
	onDestroy(() => cm?.destroy());

	const size = (n?: number) =>
		n === undefined
			? ''
			: n < 1024
				? `${n} B`
				: n < 1048576
					? `${(n / 1024).toFixed(1)} KB`
					: `${(n / 1048576).toFixed(1)} MB`;
	const paged = $derived(current !== null && current.range.size > WHOLE && !current.range.binary);
</script>

<div data-code class="flex h-full min-h-0 flex-col" aria-label="Code">
	{#if current}
		<div class="flex shrink-0 items-center gap-2 border-b px-3 py-2">
			<Button
				variant="ghost"
				size="icon-sm"
				aria-label="Back to the list"
				onclick={() => (current = null)}><ArrowLeft /></Button
			>
			<span class="min-w-0 flex-1 truncate font-mono text-xs" title={current.path}
				>{current.path}</span
			>
			{#if current.range.invalid_utf8}<Badge variant="outline">Not UTF-8</Badge>{/if}
		</div>
		{#if paged}
			<div
				class="flex shrink-0 items-center gap-2 border-b px-3 py-1.5 text-xs text-muted-foreground"
			>
				<Button
					variant="ghost"
					size="icon-sm"
					aria-label="Previous range"
					disabled={current.range.offset === 0}
					onclick={() => step(-1)}><ChevronLeft /></Button
				>
				<span class="flex-1 text-center tabular-nums" data-range
					>{size(current.range.offset)} to {size(current.range.offset + current.range.len)} of {size(
						current.range.size
					)}</span
				>
				<Button
					variant="ghost"
					size="icon-sm"
					aria-label="Next range"
					disabled={current.range.offset + current.range.len >= current.range.size}
					onclick={() => step(1)}><ChevronRight /></Button
				>
			</div>
		{/if}
		{#if note}
			<p class="p-4 text-sm text-muted-foreground" role="status">{note}</p>
		{:else}
			<div bind:this={host} data-viewer class="min-h-0 flex-1 overflow-hidden font-mono"></div>
		{/if}
	{:else}
		<div class="flex h-14 shrink-0 items-center border-b px-3">
			<Segmented
				label="Code view"
				bind:value={view}
				options={[
					{ value: 'changes', label: 'Changes' },
					{ value: 'history', label: 'History' },
					{ value: 'files', label: 'Files' }
				]}
			/>
		</div>
		<div class="scroll-thin min-h-0 flex-1 overflow-y-auto overscroll-contain p-2">
			{#if error}<p class="p-2 text-sm text-destructive" role="alert">{error}</p>{/if}
			{#if view === 'history'}
				<GitPanel {session} mode="history" {active} />
			{:else if view === 'changes' && git && loadedChanges}
				<GitPanel {session} mode="changes" {active} onopen={show} />
			{:else if view === 'changes'}
				{#if !loadedChanges}
					<p class="p-2 text-sm text-muted-foreground">Looking for changes…</p>
				{:else if !git}
					<p class="p-2 text-sm text-muted-foreground">
						This folder is not a git repository, so there are no diffs. These are the files the
						session wrote:
					</p>
					<ul>
						{#each session.written as w (w)}
							<li>
								<button
									type="button"
									class="w-full truncate rounded-md px-2 py-1.5 text-left font-mono text-xs hover:bg-accent"
									onclick={() => show(w)}>{w}</button
								>
							</li>
						{/each}
					</ul>
				{:else if files.length === 0}
					<p class="p-2 text-sm text-muted-foreground">Nothing has changed yet.</p>
				{/if}
				<ul class="flex flex-col gap-1">
					{#each files as f (f.path)}
						<li>
							<button
								type="button"
								class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent"
								aria-expanded={openDiff === f.path}
								onclick={() => showDiff(f.path)}
							>
								<Badge variant="outline" class="font-mono">{f.status}</Badge>
								<span class="min-w-0 flex-1 truncate font-mono text-xs" title={f.path}
									>{f.path}</span
								>
								<span class="shrink-0 text-xs tabular-nums text-muted-foreground"
									>+{f.added} −{f.removed}</span
								>
							</button>
							{#if openDiff === f.path}
								<div class="my-1" data-code-diff>
									{#if patch === null}<p class="p-2 text-xs text-muted-foreground">Loading…</p>
									{:else if patchError}<p class="p-2 text-xs text-destructive" role="alert">
											{patch}
										</p>
									{:else if patch}<DiffView diff={patch} file={f.path} />
									{:else}<p class="p-2 text-xs text-muted-foreground">No patch to show.</p>{/if}
									<Button variant="outline" size="sm" class="mt-1" onclick={() => show(f.path)}
										>Open the file</Button
									>
								</div>
							{/if}
						</li>
					{/each}
				</ul>
			{:else}
				{#if dir}
					<Button
						variant="ghost"
						size="sm"
						class="mb-1 w-full justify-start font-mono text-xs"
						onclick={up}><ArrowLeft /> {dir}</Button
					>
				{/if}
				<ul class="flex flex-col">
					{#each entries as e (e.name)}
						<li>
							<button
								type="button"
								class="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-sm hover:bg-accent disabled:opacity-50"
								disabled={e.kind === 'symlink' || e.kind === 'other'}
								onclick={() => (e.kind === 'dir' ? open(join(e.name)) : show(join(e.name)))}
							>
								{#if e.kind === 'dir'}<Folder class="size-4 shrink-0" />{:else}<FileText
										class="size-4 shrink-0"
									/>{/if}
								<span class="min-w-0 flex-1 truncate"
									>{e.name}{e.kind === 'symlink' ? ' (link)' : ''}</span
								>
								<span class="shrink-0 text-xs tabular-nums text-muted-foreground"
									>{size(e.size ?? undefined)}</span
								>
							</button>
						</li>
					{/each}
				</ul>
				{#if truncated}<p class="p-2 text-xs text-muted-foreground">
						Only the first 1000 entries are shown.
					</p>{/if}
			{/if}
		</div>
	{/if}
</div>
