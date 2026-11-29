<script lang="ts">
	// A route that failed to load (a file of an upgraded server is gone, a load threw): the same
	// fallback as a render error, so no state of the page is a blank one. A path that is no page
	// of this app says so and leads back to the sessions.
	import { page } from '$app/state';
	import ErrorFallback from '$lib/components/ErrorFallback.svelte';
</script>

{#if page.status === 404}
	<ErrorFallback
		title="That page does not exist."
		message="The address may be mistyped, or the session it named is gone."
		error={new Error(page.error?.message ?? 'Not found')}
		home
	/>
{:else}
	<ErrorFallback error={new Error(page.error?.message ?? 'The page could not be loaded.')} />
{/if}
