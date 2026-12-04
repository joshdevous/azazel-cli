<script lang="ts">
	// What this browser keeps for itself: the theme, the text size, what Enter does,
	// whether thinking is shown, and notifications.
	import Segmented from '$lib/components/Segmented.svelte';
	import { Switch } from '$lib/components/ui/switch';
	import * as NativeSelect from '$lib/components/ui/native-select';
	import * as RadioGroup from '$lib/components/ui/radio-group';
	import * as Field from '$lib/components/ui/field';
	import { app, THEMES, type EnterKey, type TextSize, type ThemeChoice } from '$lib/app.svelte';
	import { mapTheme, preview, type Preview } from '$lib/theme';
	import { toasts } from '$lib/toasts.svelte';
	import { onMount } from 'svelte';
	import { disablePush, enablePush, pushState, pushSupported } from '$lib/push';
	import { installKind, installSteps, isStandalone } from '$lib/install';
	import Sheet from '$lib/components/Sheet.svelte';
	import { Button } from '$lib/components/ui/button';
	import Section from './Section.svelte';
	import Row from './Row.svelte';

	const SIZES: [TextSize, string][] = [
		['small', 'Small'],
		['default', 'Default'],
		['large', 'Large']
	];
	const ENTER: [EnterKey, string][] = [
		['auto', 'Sends with a keyboard, new line on touch'],
		['send', 'Always sends'],
		['newline', 'Always makes a new line']
	];
	const canNotify = typeof Notification !== 'undefined';
	const fellBack = $derived(app.mapped?.fellBack.length ?? 0);
	// Each theme card draws the page small, in that theme's own colours.
	// "Match terminal" is drawn as the terminal's theme once a session has reported it.
	const terminal = $derived(app.terminal ? mapTheme(app.terminal) : null);
	const pictures = $derived<Record<ThemeChoice, Preview>>({
		terminal: preview(false, terminal),
		dark: preview(false),
		light: preview(true)
	});

	// null: this server sends no push (or the browser cannot receive it).
	let pushed = $state<boolean | null>(null);
	// An installed page has nothing left to install.
	let installable = $state(false);
	let installing = $state(false);
	let steps = $state<string[]>([]);
	onMount(async () => {
		installable = !isStandalone();
		steps = installSteps(installKind(navigator.userAgent, navigator.maxTouchPoints));
		if (pushSupported()) pushed = await pushState();
	});
	async function pushToggle(on: boolean) {
		try {
			if (on) {
				if (!(await enablePush()))
					return void toasts.push('The browser blocks notifications for this page.', 'warn');
				pushed = true;
			} else {
				await disablePush();
				pushed = false;
			}
		} catch {
			toasts.push('Could not change push notifications on this device.', 'warn');
		}
	}

	async function notify(on: boolean) {
		if (!(await app.setNotify(on)) && on)
			toasts.push(
				canNotify
					? 'The browser blocks notifications for this page. Allow them in its site settings.'
					: 'This browser has no notifications.',
				'warn'
			);
	}
</script>

<Section title="Theme" id="set-theme" card={false}>
	<RadioGroup.Root
		aria-labelledby="set-theme"
		class="sm:grid-cols-3"
		value={app.theme}
		onValueChange={(v) => app.setTheme(v as (typeof THEMES)[number]['value'])}
	>
		{#each THEMES as t (t.value)}
			{@const c = pictures[t.value]}
			<Field.Label for="set-theme-{t.value}" data-theme-card={t.value}>
				<!-- The page in small: the sidebar with a chosen row, two lines of a reply, the message box. -->
				<span
					class="m-2.5 mb-0 flex h-16 self-stretch overflow-hidden rounded-md border"
					style="background: {c.background}; border-color: {c.border}"
					aria-hidden="true"
					data-theme-preview
				>
					<span
						class="flex w-1/4 flex-col gap-1 border-r p-1.5"
						style="background: {c.sidebar}; border-color: {c.border}"
					>
						<span class="h-1.5 rounded-full" style="background: {c['sidebar-accent']}"></span>
						<span class="h-1 w-2/3 rounded-full" style="background: {c['muted-foreground']}"></span>
						<span class="h-1 w-1/2 rounded-full" style="background: {c['muted-foreground']}"></span>
					</span>
					<span class="flex min-w-0 flex-1 flex-col gap-1 p-1.5">
						<span class="h-1 w-3/4 rounded-full" style="background: {c.foreground}"></span>
						<span class="h-1 w-1/2 rounded-full" style="background: {c['muted-foreground']}"></span>
						<span
							class="mt-auto flex h-4 items-center justify-end rounded-sm border px-1"
							style="background: {c.card}; border-color: {c.border}"
						>
							<span class="size-2 rounded-full" style="background: {c.primary}" data-preview-accent
							></span>
						</span>
					</span>
				</span>
				<Field.Field orientation="horizontal">
					<RadioGroup.Item value={t.value} id="set-theme-{t.value}" />
					<Field.Content>
						<Field.Title>{t.label}</Field.Title>
						<Field.Description class="text-xs">{t.hint}</Field.Description>
					</Field.Content>
				</Field.Field>
			</Field.Label>
		{/each}
	</RadioGroup.Root>
	{#snippet footer()}
		{#if app.theme === 'terminal'}
			<span data-terminal-theme>
				{#if app.terminal}
					Following <span class="font-mono text-foreground"
						>{app.terminal.name || 'the terminal'}</span
					>{app.terminal.light ? ' (light)' : ''}.
					{#if fellBack}
						{fellBack} colour{fellBack === 1 ? '' : 's'} kept the built-in value: the terminal's
						{fellBack === 1 ? 'was' : 'were'} too faint to read here.
					{/if}
				{:else}
					The terminal's theme arrives when a session is open. Until then this is the dark theme.
				{/if}
			</span>
		{:else}
			Kept in this browser.
		{/if}
	{/snippet}
</Section>

<Section title="Look">
	<Row label="Text size" hint="Scales the whole page" id="set-size" orientation="responsive">
		<Segmented
			class="w-56 shrink-0"
			labelledby="set-size"
			value={app.textSize}
			onchange={(v) => app.setTextSize(v)}
			options={SIZES.map(([value, label]) => ({ value, label }))}
		/>
	</Row>
	<Row
		label="Thinking"
		hint="Follow terminal uses the terminal's tui.show_thinking setting"
		id="set-thinking"
		orientation="responsive"
	>
		<Segmented
			class="w-72 max-w-full shrink-0"
			labelledby="set-thinking"
			value={app.thinking}
			onchange={(v) => app.setThinking(v)}
			options={[
				{ value: 'follow', label: 'Follow terminal' },
				{ value: 'show', label: 'Show' },
				{ value: 'hide', label: 'Hide' }
			]}
		/>
	</Row>
</Section>

<Section title="Message box">
	<Row label="Enter" for="set-enter" orientation="responsive">
		<NativeSelect.Root
			id="set-enter"
			size="sm"
			value={app.enter}
			onchange={(e) => app.setEnter(e.currentTarget.value as EnterKey)}
		>
			{#each ENTER as [v, label] (v)}
				<NativeSelect.Option value={v}>{label}</NativeSelect.Option>
			{/each}
		</NativeSelect.Root>
	</Row>
</Section>

<Section title="Alerts">
	<Row
		label="Notifications"
		hint="In this browser, when a session needs you and this page is in the background"
		id="set-notify"
	>
		<Switch
			aria-labelledby="set-notify"
			checked={app.notify}
			disabled={!canNotify}
			onCheckedChange={(v) => notify(v)}
		/>
	</Row>
	{#if pushed !== null}
		<Row
			label="Push notifications"
			hint="Reach this device when the page is closed. Only says a session needs you or has finished, never the content"
			id="set-push"
		>
			<Switch aria-labelledby="set-push" checked={pushed} onCheckedChange={(v) => pushToggle(v)} />
		</Row>
	{/if}
</Section>

{#if installable}
	<Section title="App">
		<Row label="Install as an app" hint="Adds azazel to this device">
			<Button variant="outline" size="sm" class="shrink-0" onclick={() => (installing = true)}
				>Install</Button
			>
		</Row>
	</Section>
{/if}

<Sheet
	open={installing}
	title="Keep azazel on your home screen"
	onclose={() => (installing = false)}
	data-install-steps
>
	<p class="mb-3 text-sm text-muted-foreground">
		It opens like an app, in its own window, and a locked phone picks the session up where it was.
	</p>
	<ol class="grid list-decimal gap-1.5 pl-5 text-sm marker:text-muted-foreground">
		{#each steps as step (step)}<li>{step}</li>{/each}
	</ol>
	{#snippet footer()}
		<Button onclick={() => (installing = false)}>Got it</Button>
	{/snippet}
</Sheet>
