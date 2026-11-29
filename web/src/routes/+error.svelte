<script lang="ts">
	// A route that failed to load (a file of an upgraded server is gone, a load threw): the same
	// fallback as a render error, so no state of the page is a blank one.
	import { page } from '$app/state';
	import ErrorFallback from '$lib/components/ErrorFallback.svelte';
</script>

<ErrorFallback error={new Error(page.error?.message ?? 'The page could not be loaded.')} />
