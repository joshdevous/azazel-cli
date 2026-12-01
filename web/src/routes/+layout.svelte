<script lang="ts">
	// The frame of the app, as sin-api's admin shell: Sidebar.Provider, the sidebar (a rail of icons
	// when folded, a sheet on a phone) and the inset with the page; and what floats over it
	// (settings, search, pairing, toasts).
	import '@fontsource-variable/geist';
	import '@fontsource-variable/geist-mono';
	import '../app.css';
	import { onMount, type Snippet } from 'svelte';
	import { navigating, page } from '$app/state';
	import { goto } from '$app/navigation';
	import { loginUrl } from '$lib/login';
	import { loadBar } from '$lib/load-bar.svelte';
	import { app } from '$lib/app.svelte';
	import { ui } from '$lib/ui.svelte';
	import { viewport } from '$lib/media.svelte';
	import { watchKeyboard } from '$lib/keyboard.svelte';
	import { version } from '$app/environment';
	import { isStaleChunk, reloadHeld, reloadIfBuildChanged, reloadOnce } from '$lib/recover';
	import ErrorFallback from '$lib/components/ErrorFallback.svelte';
	import { toasts } from '$lib/toasts.svelte';
	import { aboveToasts, toastArea } from '$lib/toast-area.svelte';
	import { newChat } from '$lib/newchat.svelte';
	import { isMac, shortcutFor } from '$lib/shortcuts';
	import Brand from '$lib/components/Brand.svelte';
	import AppSidebar from '$lib/components/Sidebar.svelte';
	import * as Sidebar from '$lib/components/ui/sidebar';
	import { Spinner } from '$lib/components/ui/spinner';
	import SearchPalette from '$lib/components/SearchPalette.svelte';
	import SettingsWindow from '$lib/components/settings/SettingsWindow.svelte';
	import PairDevice from '$lib/components/PairDevice.svelte';
	import NewChat from '$lib/components/NewChat.svelte';
	import ResumePicker from '$lib/components/ResumePicker.svelte';
	import { resume } from '$lib/resume.svelte';
	import InstallSheet from '$lib/components/InstallSheet.svelte';
	import Welcome from '$lib/components/Welcome.svelte';
	import { Toaster } from '$lib/components/ui/sonner';
	import ShieldAlert from '@lucide/svelte/icons/shield-alert';

	let { children }: { children: Snippet } = $props();
	let mac = false;

	onMount(() => {
		mac = isMac(navigator.platform);
		app.applyTheme();
		app.guard();
		ui.init();
		viewport.init();
		const stopKeyboard = watchKeyboard();
		void app.init();
		// A tab left open across an upgrade asks for files that are gone: load the page again, once.
		// Only when the server serves another build and a reload may be tried; otherwise the import is
		// left to reject (no preventDefault), and the fallback says so.
		// A navigation that failed is repeated as a page load of its target; reloading the current
		// address would land the user on the page they were leaving.
		const again = () =>
			void reloadIfBuildChanged(version, {
				reload: () => {
					const to = navigating.to?.url;
					if (to) location.assign(to.href);
					else location.reload();
				}
			});
		const stale = again;
		const rejected = (e: PromiseRejectionEvent) => {
			if (isStaleChunk(e.reason)) again();
		};
		addEventListener('vite:preloadError', stale);
		addEventListener('unhandledrejection', rejected);
		const onHash = () => {
			if (location.hash.startsWith('#pair=')) void app.init();
		};
		addEventListener('hashchange', onHash);
		return () => {
			removeEventListener('hashchange', onHash);
			removeEventListener('vite:preloadError', stale);
			removeEventListener('unhandledrejection', rejected);
			stopKeyboard();
		};
	});

	// The server came back as another version: reload once nobody is writing a message or answering
	// a request (the draft is kept either way, but a sheet that vanishes under a tap is no way to find out).
	$effect(() => {
		if (app.reloadWanted && !reloadHeld(ui.composing, ui.session?.model.requests.length ?? 0))
			reloadOnce();
	});

	// Signed out on any page but the sign-in page (Back after signing out): go there, or the page would
	// say "Connecting…" for good.
	$effect(() => {
		if (app.auth === 'login' && page.url.pathname !== '/login')
			void goto(loginUrl(page.url.pathname + page.url.search), { replaceState: true }).catch(
				() => {}
			);
	});

	$effect(() => loadBar.set(navigating.to !== null));

	function onkeydown(e: KeyboardEvent) {
		if (app.auth !== 'ok') return;
		const sc = shortcutFor(e, mac);
		if (!sc) return;
		if (sc.id === 'stop') {
			// Escape belongs first to whatever is open: a menu, a dialog, the `/` list.
			if (
				e.defaultPrevented ||
				document.querySelector('[role=dialog], [role=alertdialog], [role=menu], dialog:modal')
			)
				return;
			const s = ui.session;
			if (!s?.busy || !app.canControl) return;
			e.preventDefault();
			s.abort().catch((err) => toasts.push(String(err?.message ?? err), 'error'));
			return;
		}
		// Find is the transcript's own: it decides whether the browser's find stays.
		if (sc.id === 'find') return;
		e.preventDefault();
		if (sc.id === 'new-chat') {
			if (newChat.available) newChat.show();
		} else if (sc.id === 'search') {
			ui.settings = null;
			ui.search = !ui.search;
		} else if (sc.id === 'settings') {
			if (ui.settings !== null) ui.settings = null;
			else ui.openSettings(viewport.wide ? 'general' : '');
		} else if (sc.id === 'sidebar') ui.toggleSidebar();
		else if (sc.id === 'shortcuts') ui.openSettings('shortcuts');
	}
</script>

<svelte:head><title>azazel</title></svelte:head>
<svelte:window {onkeydown} />

<svelte:boundary
	onerror={(e) => {
		console.error(e);
		if (isStaleChunk(e)) void reloadIfBuildChanged(version);
	}}
>
	{#if loadBar.visible}
		<div
			class="pointer-events-none fixed inset-x-0 top-[env(safe-area-inset-top)] z-50 h-0.5 overflow-hidden"
			role="progressbar"
			aria-label="Loading"
			data-load-bar
		>
			<div class="load-bar h-full w-full bg-brand"></div>
		</div>
	{/if}
	{#if page.url.pathname === '/login'}
		{@render children()}
	{:else if app.auth === 'ok'}
		<Sidebar.Provider
			open={!ui.collapsed}
			onOpenChange={(open) => ui.setCollapsed(!open)}
			class="h-[calc(var(--shell-h)-var(--keyboard-inset,0px))] min-h-0"
		>
			<AppSidebar />
			<Sidebar.Inset
				class="h-[calc(var(--shell-h)-var(--keyboard-inset,0px))] min-w-0 overflow-hidden"
			>
				{#if app.fullAccess}
					<div
						class="flex shrink-0 items-center justify-center gap-2 border-b bg-destructive/10 px-4 py-1.5 pt-[max(0.375rem,env(safe-area-inset-top))] text-center text-xs font-medium"
						role="note"
						aria-label="Full access warning"
						data-full-access
						{@attach aboveToasts}
					>
						<ShieldAlert class="size-4 shrink-0 text-destructive" />
						<span>Full access: this browser can do anything on this computer</span>
					</div>
				{/if}
				<div class="flex min-h-0 min-w-0 flex-1 flex-col">
					{#key page.params.id}{@render children()}{/key}
				</div>
			</Sidebar.Inset>
		</Sidebar.Provider>

		<SearchPalette />
		<SettingsWindow />
		<PairDevice open={ui.pairing} onclose={() => (ui.pairing = false)} />
		{#if newChat.available}<NewChat />{/if}
		{#if resume.available}<ResumePicker />{/if}
		<InstallSheet />
	{:else if app.auth === 'checking' || app.auth === 'pairing' || app.auth === 'login'}
		<div class="grid h-(--shell-h) place-items-center bg-background p-6">
			<div class="flex flex-col items-center gap-4 text-sm text-muted-foreground" role="status">
				<Brand size={32} word={false} />
				<span class="flex items-center gap-2"
					><Spinner />{app.auth === 'pairing' ? 'Pairing this device…' : 'Connecting…'}</span
				>
			</div>
		</div>
	{:else}
		<Welcome
			mode={app.auth === 'needs-link' ? 'needs-link' : 'error'}
			error={app.error}
			onretry={() => app.init()}
		/>
	{/if}

	<!-- At the top of the chat's column, under the banner and the header (src/lib/toast-area.svelte.ts):
     at the bottom right a toast lay on the composer's Send button, at the very top on the header. -->
	<Toaster
		position={viewport.wide ? 'top-right' : 'top-center'}
		offset={{ top: toastArea.top + 16, right: toastArea.right + 16 }}
		mobileOffset={{ top: toastArea.top + 16 }}
		closeButton
	/>

	{#snippet failed(error)}
		<ErrorFallback {error} />
	{/snippet}
</svelte:boundary>
