<script lang="ts">
	// Account security of `azazel serve`: the password, two-step sign-in, the signed-in sessions and
	// the recent sign-in attempts. The rows are the settings pattern (Section, Row); each task that
	// takes a form opens in a Sheet, as the Desktop-Security board draws it.
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { api, ApiError, type AccountSession, type SignInRecord } from '$lib/api';
	import { app } from '$lib/app.svelte';
	import { ago, browserName } from '$lib/format';
	import { toasts } from '$lib/toasts.svelte';
	import Section from '$lib/components/settings/Section.svelte';
	import Row from '$lib/components/settings/Row.svelte';
	import Tag from '$lib/components/settings/Tag.svelte';
	import Sheet from '$lib/components/Sheet.svelte';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import * as Field from '$lib/components/ui/field';
	import * as Alert from '$lib/components/ui/alert';
	import * as AlertDialog from '$lib/components/ui/alert-dialog';
	import { Spinner } from '$lib/components/ui/spinner';
	import ArrowLeft from '@lucide/svelte/icons/arrow-left';

	let user = $state('');
	let sessions = $state<AccountSession[]>([]);
	let history = $state<SignInRecord[]>([]);
	let loadError = $state<string | null>(null);
	let confirmAll = $state(false);

	// Change the password: a sheet with the three fields.
	let changing = $state(false);
	let old = $state('');
	let fresh = $state('');
	let again = $state('');
	let problem = $state<string | null>(null);
	let saving = $state(false);

	// Two-step sign-in: off, being set up (password, then the secret, then the recovery codes), or on.
	let totpOn = $state(false);
	let starting = $state(false);
	let setup = $state<{ secret: string; uri: string; qr: boolean[][] } | null>(null);
	let recovery = $state<string[]>([]);
	let turningOff = $state(false);
	let totpCode = $state('');
	let totpPassword = $state('');
	let totpStopCode = $state('');
	let totpProblem = $state<string | null>(null);
	let totpBusy = $state(false);
	let copied = $state<'secret' | 'codes' | null>(null);

	// The server draws the code's modules; one path makes the whole image, so no library is loaded.
	const qrPath = (m: boolean[][]) =>
		m.flatMap((row, y) => row.map((d, x) => (d ? `M${x + 4},${y + 4}h1v1h-1z` : ''))).join('');

	async function totpAct(work: () => Promise<void>) {
		if (totpBusy) return;
		totpProblem = null;
		totpBusy = true;
		try {
			await work();
		} catch (e) {
			totpProblem = e instanceof ApiError ? e.message : String(e);
		} finally {
			totpBusy = false;
		}
	}
	const startTotp = (e: SubmitEvent) => {
		e.preventDefault();
		return totpAct(async () => {
			setup = await api.totpStart(totpPassword);
			totpPassword = '';
			totpCode = '';
		});
	};
	const confirmTotp = (e: SubmitEvent) => {
		e.preventDefault();
		return totpAct(async () => {
			recovery = (await api.totpConfirm(totpCode.trim())).recovery;
			totpOn = true;
			totpCode = '';
		});
	};
	const stopTotp = (e: SubmitEvent) => {
		e.preventDefault();
		return totpAct(async () => {
			await api.totpStop(totpPassword, totpStopCode.trim());
			totpPassword = totpStopCode = '';
			totpOn = turningOff = false;
			toasts.push('Two-step sign-in is off.', 'success');
		});
	};
	/** Closes the setup sheet; a secret that was not confirmed is not in force. */
	function closeSetup() {
		starting = false;
		setup = null;
		recovery = [];
		totpPassword = totpCode = '';
		totpProblem = null;
		copied = null;
	}
	function closeStop() {
		turningOff = false;
		totpPassword = totpStopCode = '';
		totpProblem = null;
	}

	async function copy(what: 'secret' | 'codes', text: string) {
		try {
			await navigator.clipboard.writeText(text);
			copied = what;
		} catch {
			// The text stays selectable.
		}
	}
	function download() {
		const blob = new Blob([`azazel recovery codes for ${user}\n\n${recovery.join('\n')}\n`], {
			type: 'text/plain'
		});
		const a = document.createElement('a');
		a.href = URL.createObjectURL(blob);
		a.download = 'azazel-recovery-codes.txt';
		a.click();
		setTimeout(() => URL.revokeObjectURL(a.href), 1000);
	}

	async function load() {
		try {
			const r = await api.accountSessions();
			sessions = r.sessions;
			history = r.history;
			loadError = null;
		} catch (e) {
			loadError = e instanceof Error ? e.message : String(e);
		}
	}
	onMount(() => {
		// A server without accounts has no security page.
		if (!app.accounts) return void goto('/', { replaceState: true });
		api.account().then(
			(a) => ((user = a.user), (totpOn = a.totp)),
			() => {}
		);
		void load();
	});

	function closeChange() {
		changing = false;
		old = fresh = again = '';
		problem = null;
	}
	async function change(e: SubmitEvent) {
		e.preventDefault();
		problem = null;
		if (fresh !== again) {
			problem = 'The two new passwords differ.';
			return;
		}
		saving = true;
		try {
			await api.changePassword(old, fresh);
			closeChange();
			toasts.push('Password changed. Every other session is signed out.', 'success');
			await load();
		} catch (e) {
			problem = e instanceof ApiError ? e.message : String(e);
		} finally {
			saving = false;
		}
	}

	async function revoke(s: AccountSession) {
		try {
			await api.revokeSession(s.id);
		} catch (e) {
			if (!(e instanceof ApiError && e.status === 404))
				return void toasts.push(e instanceof Error ? e.message : String(e), 'error');
		}
		if (s.current) await app.signedOut();
		else await load();
	}

	async function revokeAll() {
		confirmAll = false;
		try {
			await api.revokeAllSessions();
		} catch (e) {
			return void toasts.push(e instanceof Error ? e.message : String(e), 'error');
		}
		await app.signedOut();
	}

	const when = (t: string) =>
		new Date(t).toLocaleString([], { dateStyle: 'medium', timeStyle: 'short' });
	const LABEL = 'font-medium';
</script>

<svelte:head><title>Security · azazel</title></svelte:head>

<div class="min-h-0 flex-1 overflow-y-auto px-4 py-4 md:px-6 md:py-5" data-security>
	<div class="mx-auto flex w-full max-w-3xl flex-col gap-5">
		<div class="-ml-2 flex h-(--control) items-center gap-1.5">
			<Button variant="ghost" size="icon" aria-label="Back to sessions" onclick={() => goto('/')}
				><ArrowLeft /></Button
			>
			<h1 class="text-title font-semibold">Security</h1>
			{#if user}<span class="ml-1 truncate text-sm text-muted-foreground">{user}</span>{/if}
		</div>

		<Section title="Sign-in">
			<Row label="Password" hint="Changing it signs out every other session">
				<Button variant="outline" size="sm" class="shrink-0" onclick={() => (changing = true)}
					>Change password</Button
				>
			</Row>
			<Row
				label="Two-step sign-in"
				hint="A 6-digit code from your authenticator app"
				data-totp={totpOn ? 'on' : 'off'}
			>
				<span class="flex shrink-0 items-center gap-1.5 text-sm text-muted-foreground">
					<span
						aria-hidden="true"
						class="size-1.5 rounded-full {totpOn ? 'bg-success' : 'bg-label'}"
					></span>{totpOn ? 'On' : 'Off'}
				</span>
				{#if totpOn}
					<Button variant="outline" size="sm" class="shrink-0" onclick={() => (turningOff = true)}
						>Turn off…</Button
					>
				{:else}
					<Button variant="outline" size="sm" class="shrink-0" onclick={() => (starting = true)}
						>Turn on…</Button
					>
				{/if}
			</Row>
			{#if totpOn}
				<Row
					label="Recovery codes"
					hint="Each signs in once without the app. Turning two-step sign-in off and on again makes new ones and cancels the old."
				/>
			{/if}
		</Section>

		<Section title="Signed-in sessions">
			{#if loadError}
				<div class="p-3">
					<Alert.Root variant="destructive" role="alert"
						><Alert.Description>{loadError}</Alert.Description></Alert.Root
					>
				</div>
			{/if}
			<ul aria-label="Signed-in sessions">
				{#each sessions as s (s.id)}
					<li class="border-b last:border-b-0" data-session={s.id}>
						<Row
							label={browserName(s.agent)}
							hint="{s.current
								? 'Active now'
								: `Last used ${ago(s.last_used)}`} · {s.address} · until {when(s.expires)}"
							class="border-b-0"
						>
							{#snippet badges()}
								{#if s.current}<Tag>This browser</Tag>{/if}
							{/snippet}
							<Button variant="outline" size="sm" class="shrink-0" onclick={() => revoke(s)}
								>Sign out</Button
							>
						</Row>
					</li>
				{/each}
			</ul>
			{#snippet below()}
				<Button
					variant="outline"
					size="sm"
					class="self-start border-destructive/40 text-destructive hover:text-destructive"
					onclick={() => (confirmAll = true)}>Sign everyone out…</Button
				>
			{/snippet}
		</Section>

		{#if history.length}
			<Section title="Recent sign-ins">
				<ul aria-label="Recent sign-ins">
					{#each history as h, i (i)}
						<li class="border-b last:border-b-0">
							<Row
								label={browserName(h.agent)}
								hint="{when(h.at)} · {h.address}{h.ok || !h.why ? '' : ` · ${h.why}`}"
								class="border-b-0"
							>
								<span
									class="flex shrink-0 items-center gap-1.5 text-sm {h.ok
										? 'text-muted-foreground'
										: 'text-destructive'}"
								>
									<span
										aria-hidden="true"
										class="size-1.5 rounded-full {h.ok ? 'bg-success' : 'bg-destructive'}"
									></span>{h.ok ? 'Signed in' : 'Failed'}
								</span>
							</Row>
						</li>
					{/each}
				</ul>
			</Section>
		{/if}
	</div>
</div>

<Sheet open={changing} title="Change password" onclose={closeChange} class="sm:max-w-100">
	<form id="change-password" onsubmit={change} class="flex flex-col gap-4">
		<p class="text-base text-muted-foreground">
			Every other session is signed out; this one stays.
		</p>
		<Field.Field class="gap-1.5">
			<Field.Label for="pw-old" class={LABEL}>Current password</Field.Label>
			<Input
				id="pw-old"
				type="password"
				autocomplete="current-password"
				required
				bind:value={old}
			/>
		</Field.Field>
		<Field.Field class="gap-1.5">
			<Field.Label for="pw-new" class={LABEL}>New password</Field.Label>
			<Input id="pw-new" type="password" autocomplete="new-password" required bind:value={fresh} />
		</Field.Field>
		<Field.Field class="gap-1.5">
			<Field.Label for="pw-again" class={LABEL}>New password again</Field.Label>
			<Input
				id="pw-again"
				type="password"
				autocomplete="new-password"
				required
				bind:value={again}
			/>
		</Field.Field>
		{#if problem}
			<Alert.Root variant="destructive" role="alert" class="border-0 bg-destructive/10 px-3"
				><Alert.Description>{problem}</Alert.Description></Alert.Root
			>
		{/if}
	</form>
	{#snippet footer()}
		<Button variant="outline" onclick={closeChange}>Cancel</Button>
		<Button type="submit" form="change-password" class="font-semibold" disabled={saving}
			>{#if saving}<Spinner />{/if}Change password</Button
		>
	{/snippet}
</Sheet>

<!-- Setting two-step sign-in up: the password first, then the three numbered steps. The codes are
     shown once, so the sheet stays until "I saved them". -->
<Sheet
	open={starting}
	title="Set up two-step sign-in"
	dismissible={!recovery.length}
	onclose={closeSetup}
	class="sm:max-w-100"
	data-totp-setup
>
	{#if !setup}
		<form id="totp-start" onsubmit={startTotp} class="flex flex-col gap-4">
			<p class="text-base text-muted-foreground">
				Signing in will ask for a code from an authenticator app as well as the password. Type your
				password to start.
			</p>
			<Field.Field class="gap-1.5">
				<Field.Label for="totp-start-pw" class={LABEL}>Password</Field.Label>
				<Input
					id="totp-start-pw"
					type="password"
					autocomplete="current-password"
					required
					bind:value={totpPassword}
				/>
			</Field.Field>
			{#if totpProblem}
				<Alert.Root variant="destructive" role="alert" class="border-0 bg-destructive/10 px-3"
					><Alert.Description>{totpProblem}</Alert.Description></Alert.Root
				>
			{/if}
		</form>
	{:else}
		<div class="flex flex-col gap-4">
			<section class="flex flex-col gap-2.5" aria-labelledby="totp-step-1">
				<h3 id="totp-step-1" class={LABEL}>1. Scan this with your authenticator app</h3>
				<div class="flex items-center gap-3.5">
					<!-- Black on white in every theme, or a camera cannot read it. -->
					<svg
						viewBox="0 0 {setup.qr.length + 8} {setup.qr.length + 8}"
						class="size-28 shrink-0 rounded-lg bg-white"
						role="img"
						aria-label="QR code for your authenticator app"
						shape-rendering="crispEdges"
					>
						<path d={qrPath(setup.qr)} fill="#000" />
					</svg>
					<div class="flex min-w-0 flex-col gap-1.5">
						<span class="text-sm text-muted-foreground">Or type this secret</span>
						<code class="font-mono text-sm break-all select-all" data-totp-secret
							>{setup.secret}</code
						>
						<Button
							variant="outline"
							size="sm"
							class="self-start"
							disabled={!!recovery.length}
							onclick={() => copy('secret', setup!.secret)}
							>{copied === 'secret' ? 'Copied' : 'Copy'}</Button
						>
					</div>
				</div>
			</section>
			<form class="flex flex-col gap-2.5" onsubmit={confirmTotp}>
				<label for="totp-code" class={LABEL}>2. Type the code it shows</label>
				<div class="flex gap-1.5">
					<Input
						id="totp-code"
						inputmode="numeric"
						autocomplete="one-time-code"
						maxlength={6}
						placeholder="6 digits"
						class="flex-1 font-mono"
						required
						disabled={!!recovery.length}
						bind:value={totpCode}
					/>
					<Button type="submit" class="font-semibold" disabled={totpBusy || !!recovery.length}
						>Confirm</Button
					>
				</div>
				{#if totpProblem}
					<Alert.Root variant="destructive" role="alert" class="border-0 bg-destructive/10 px-3"
						><Alert.Description>{totpProblem}</Alert.Description></Alert.Root
					>
				{/if}
			</form>
			<section class="flex flex-col gap-2.5" aria-labelledby="totp-step-3">
				<h3 id="totp-step-3" class={LABEL}>3. Save your recovery codes</h3>
				{#if recovery.length}
					<ul
						aria-label="Recovery codes"
						class="grid grid-cols-2 gap-x-4 gap-y-1.5 rounded-lg border bg-sunken px-4 py-3.5 font-mono text-sm"
					>
						{#each recovery as c (c)}<li>{c}</li>{/each}
					</ul>
					<p class="text-sm text-warning">You won't see these again. Each code works one time.</p>
				{:else}
					<p class="rounded-lg border bg-sunken p-3 text-sm text-muted-foreground">
						They are shown here once the code is confirmed.
					</p>
				{/if}
			</section>
		</div>
	{/if}
	{#snippet footer()}
		{#if !setup}
			<Button variant="outline" onclick={closeSetup}>Cancel</Button>
			<Button type="submit" form="totp-start" class="font-semibold" disabled={totpBusy}
				>{#if totpBusy}<Spinner />{/if}Continue</Button
			>
		{:else if recovery.length}
			<Button variant="outline" onclick={() => copy('codes', recovery.join('\n'))}
				>{copied === 'codes' ? 'Copied' : 'Copy'}</Button
			>
			<Button variant="outline" onclick={download}>Download</Button>
			<Button class="font-semibold sm:ml-auto" onclick={closeSetup}>I saved them</Button>
		{:else}
			<Button variant="outline" onclick={closeSetup}>Cancel</Button>
		{/if}
	{/snippet}
</Sheet>

<Sheet
	open={turningOff}
	title="Turn off two-step sign-in"
	onclose={closeStop}
	class="sm:max-w-100"
	data-totp-stop
>
	<form id="totp-stop" onsubmit={stopTotp} class="flex flex-col gap-4">
		<p class="text-base text-muted-foreground">
			Your account will only be protected by its password.
		</p>
		<Field.Field class="gap-1.5">
			<Field.Label for="totp-pw" class={LABEL}>Password</Field.Label>
			<Input
				id="totp-pw"
				type="password"
				autocomplete="current-password"
				required
				bind:value={totpPassword}
			/>
		</Field.Field>
		<Field.Field class="gap-1.5">
			<Field.Label for="totp-stop-code" class={LABEL}>Current code, or a recovery code</Field.Label>
			<Input
				id="totp-stop-code"
				autocomplete="one-time-code"
				autocapitalize="none"
				spellcheck={false}
				class="font-mono"
				required
				bind:value={totpStopCode}
			/>
		</Field.Field>
		{#if totpProblem}
			<Alert.Root variant="destructive" role="alert" class="border-0 bg-destructive/10 px-3"
				><Alert.Description>{totpProblem}</Alert.Description></Alert.Root
			>
		{/if}
	</form>
	{#snippet footer()}
		<Button variant="outline" onclick={closeStop}>Cancel</Button>
		<Button type="submit" form="totp-stop" variant="destructive" disabled={totpBusy}
			>{#if totpBusy}<Spinner />{/if}Turn off</Button
		>
	{/snippet}
</Sheet>

<AlertDialog.Root open={confirmAll} onOpenChange={(v) => !v && (confirmAll = false)}>
	<AlertDialog.Content>
		<AlertDialog.Header>
			<AlertDialog.Title>Sign everyone out?</AlertDialog.Title>
			<AlertDialog.Description>
				Every session ends, this one too. You will sign in again with your password.
			</AlertDialog.Description>
		</AlertDialog.Header>
		<AlertDialog.Footer>
			<AlertDialog.Cancel>Cancel</AlertDialog.Cancel>
			<Button variant="destructive" onclick={revokeAll}>Sign everyone out</Button>
		</AlertDialog.Footer>
	</AlertDialog.Content>
</AlertDialog.Root>
