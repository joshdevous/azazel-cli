<script lang="ts">
	// A tool call that waits for a yes or a no: what it is, what it would change, and the answers.
	// Allow once comes first and Deny last; a denial may say what to do instead.
	import { onDestroy } from 'svelte';
	import type { OpenRequest } from '$lib/session/reduce';
	import type { Decision } from '$lib/protocol';
	import { previewDiff, prettyInput, summarize } from '$lib/tools';
	import { viewport } from '$lib/media.svelte';
	import { cn } from '$lib/utils';
	import Prompt from './Prompt.svelte';
	import DiffView from './DiffView.svelte';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Spinner } from '$lib/components/ui/spinner';
	import { Badge } from '$lib/components/ui/badge';
	import * as Alert from '$lib/components/ui/alert';
	import * as CodeBlock from '$lib/components/ui/code-block';

	type Approval = Extract<OpenRequest, { kind: 'approval' }>;
	let {
		request,
		canControl,
		onanswer,
		position = 1,
		total = 1,
		onstep
	}: {
		request: Approval;
		canControl: boolean;
		onanswer: (decision: Decision, feedback?: string) => Promise<void>;
		position?: number;
		total?: number;
		onstep?: (by: -1 | 1) => void;
	} = $props();

	const f = $derived(request.frame);
	const diff = $derived(previewDiff(f.tool, f.input));
	const command = $derived.by(() => {
		const c = (f.input as { command?: unknown } | null)?.command;
		return f.tool === 'shell' && typeof c === 'string' ? c : null;
	});
	const writes = $derived(f.tool === 'write' || f.tool === 'edit');
	const title = $derived(
		canControl
			? command !== null
				? 'Run this command?'
				: writes
					? 'Write this file?'
					: `Allow ${f.tool}?`
			: command !== null
				? 'Azazel wants to run a command'
				: writes
					? 'Azazel wants to write a file'
					: `Azazel wants to use ${f.tool}`
	);
	const from = $derived(f.job ? `script ${f.job}` : f.agent !== 'lead' ? f.agent : undefined);
	let feedback = $state('');
	let busy = $state(false);
	/** The answer that was pressed: it spins while the others are disabled. */
	let chosen = $state<string | null>(null);
	let error = $state<string | null>(null);
	let holding = $state(false);
	let holdTimer: ReturnType<typeof setTimeout> | null = null;
	const HOLD_MS = 1200;

	const ACCESS: Record<string, string> = {
		read: 'Reads',
		write: 'Writes',
		exec: 'Runs',
		net: 'Network'
	};
	// A finger gets the taller buttons, each on a line of its own on a phone.
	const size = $derived(viewport.coarse ? 'lg' : 'default');

	async function answer(d: Decision, fb?: string) {
		if (busy) return;
		busy = true;
		chosen = d;
		error = null;
		try {
			await onanswer(d, fb);
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
			busy = false;
			chosen = null;
		}
	}
	const deny = () => answer('deny', feedback.trim() || undefined);

	// Destructive calls need a deliberate press: hold for 1.2 s. Space and Enter do not shortcut it.
	function holdStart() {
		if (busy) return;
		holding = true;
		holdTimer = setTimeout(() => {
			holding = false;
			void answer('allow');
		}, HOLD_MS);
	}
	function holdEnd() {
		holding = false;
		if (holdTimer) clearTimeout(holdTimer);
		holdTimer = null;
	}
	// The answer closed the request: the reader goes on in the composer, unless another one is open.
	onDestroy(() => {
		holdEnd();
		if (chosen === null) return;
		setTimeout(() => {
			if (!document.querySelector('[data-request]'))
				document.querySelector<HTMLElement>('[role=combobox][aria-label=Message]')?.focus();
		}, 100);
	});
</script>

<Prompt
	{title}
	{from}
	{position}
	{total}
	{onstep}
	danger={!!f.destructive || !!f.secret}
	data-request="approval"
>
	{#snippet badge()}
		{#if !canControl}
			<Badge variant="secondary" class="self-center">View only</Badge>
		{:else if f.destructive}
			<Badge variant="destructive" class="self-center">Destroys work</Badge>
		{:else if f.secret}
			<Badge variant="destructive" class="self-center">Secret file</Badge>
		{:else if command === null && !writes}
			<Badge variant="outline" class="self-center">{ACCESS[f.access] ?? f.access}</Badge>
		{/if}
	{/snippet}

	{#if diff}
		<DiffView {diff} max={14} />
	{:else if command !== null}
		<pre
			class="scroll-thin max-h-40 shrink-0 overflow-y-auto rounded-lg border bg-sunken px-3 py-2.5 font-mono text-(length:--text-label) leading-[1.6] break-words whitespace-pre-wrap">{command}</pre>
	{:else}
		<pre
			class="shrink-0 rounded-lg border bg-sunken px-3 py-2.5 font-mono text-(length:--text-label) leading-[1.6] break-all whitespace-pre-wrap">{f
				.subjects?.length
				? f.subjects.join('\n')
				: summarize(f.tool, f.input)}</pre>
		<CodeBlock.Root size="sm" class="shrink-0">
			<CodeBlock.Content code={prettyInput(f.input, 900)} class="scroll-thin max-h-40" />
		</CodeBlock.Root>
	{/if}

	{#if f.note}<p class="text-warning">{f.note}</p>{/if}
	{#if f.secret && canControl}
		<p class="text-muted-foreground">
			This file holds secrets. Allowing lets Azazel read or change it, so there is no “Always allow”
			here.
		</p>
	{/if}
	{#if f.rule && canControl}
		<p class="text-(length:--text-label) text-muted-foreground" data-approval-rule>
			{f.secret ? 'Always allow this session' : 'Always allow this session and Always allow'} will allow:
			<span class="font-mono break-all text-foreground">{f.rule}</span>
		</p>
	{/if}
	{#if error}
		<Alert.Root variant="destructive" role="alert">
			<Alert.Description>{error}</Alert.Description>
		</Alert.Root>
	{/if}
	{#if !canControl}
		<p class="flex items-center gap-2.5 text-muted-foreground">
			<Spinner aria-hidden="true" />Waiting for someone with a control link
		</p>
	{/if}

	{#snippet actions()}
		{#if canControl}
			<!-- The answers on one row (a column on a phone), and under them, as the boards draw it, the
			     field to deny with a message: as tall as the buttons, its text 16px under 768px. -->
			<div class="flex flex-col gap-3">
				<div class="flex flex-wrap gap-1.5 max-sm:flex-col">
					{#if f.destructive}
						<Button
							{size}
							class="relative touch-none overflow-hidden bg-destructive px-3.5 font-semibold text-background select-none hover:bg-destructive/90"
							disabled={busy && chosen !== 'allow'}
							aria-busy={chosen === 'allow'}
							data-holding={holding ? '' : undefined}
							onpointerdown={holdStart}
							onpointerup={holdEnd}
							onpointerleave={holdEnd}
							onpointercancel={holdEnd}
							oncontextmenu={(e) => e.preventDefault()}
							onkeydown={(e) => {
								if ((e.key === ' ' || e.key === 'Enter') && !e.repeat) holdStart();
							}}
							onkeyup={holdEnd}
							onblur={holdEnd}
						>
							<!-- Held: the wash fills the button from the left, then the call is allowed. -->
							<span
								class="pointer-events-none absolute inset-0 origin-left bg-background/35 transition-transform ease-linear {holding
									? 'scale-x-100'
									: 'scale-x-0'}"
								style="transition-duration: {holding ? HOLD_MS : 120}ms"
								aria-hidden="true"
							></span>
							<span class="relative flex items-center gap-1.5"
								>{#if chosen === 'allow'}<Spinner />{/if}{holding
									? 'Keep holding…'
									: 'Hold to allow'}</span
							>
						</Button>
					{:else}
						<Button
							{size}
							class={cn(
								'px-3.5 font-semibold',
								f.secret && 'bg-destructive text-background hover:bg-destructive/90'
							)}
							disabled={busy && chosen !== 'allow'}
							aria-busy={chosen === 'allow'}
							onclick={() => answer('allow')}
							>{#if chosen === 'allow'}<Spinner />{/if}Allow once</Button
						>
					{/if}
					{#if f.rule}
						<Button
							{size}
							variant="outline"
							class="px-3.5"
							disabled={busy && chosen !== 'session'}
							aria-busy={chosen === 'session'}
							onclick={() => answer('session')}
							>{#if chosen === 'session'}<Spinner />{/if}Always allow this session</Button
						>
						{#if !f.secret}
							<Button
								{size}
								variant="outline"
								class="px-3.5"
								disabled={busy && chosen !== 'always'}
								aria-busy={chosen === 'always'}
								onclick={() => answer('always')}
								>{#if chosen === 'always'}<Spinner />{/if}Always allow</Button
							>
						{/if}
					{/if}
					<Button
						{size}
						variant="outline"
						class="px-3.5"
						disabled={busy && chosen !== 'deny'}
						aria-busy={chosen === 'deny'}
						onclick={deny}
						>{#if chosen === 'deny'}<Spinner />{/if}Deny</Button
					>
				</div>
				<Input
					bind:value={feedback}
					class={cn('px-3 max-md:text-[1rem]', viewport.coarse && 'h-(--control-touch)')}
					aria-label="Deny with a message"
					placeholder="Deny and tell Azazel what to do instead"
					autocomplete="off"
					disabled={busy}
					onkeydown={(e) => {
						if (e.key === 'Enter' && !e.isComposing && feedback.trim()) void deny();
					}}
				/>
			</div>
		{/if}
	{/snippet}
</Prompt>
