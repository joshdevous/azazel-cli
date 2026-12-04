<script lang="ts">
	import { PinInput as InputOTPPrimitive } from 'bits-ui';
	import { cn } from '$lib/utils.js';

	let {
		ref = $bindable(null),
		cell,
		class: className,
		...restProps
	}: InputOTPPrimitive.CellProps = $props();
</script>

<!-- One digit: 48px tall, the foreground's line around the one that takes the next digit. -->
<InputOTPPrimitive.Cell
	{cell}
	bind:ref
	data-slot="input-otp-slot"
	class={cn(
		'relative flex h-12 min-w-0 items-center justify-center rounded-lg border border-input bg-sunken font-mono text-xl transition-colors aria-invalid:border-destructive data-active:border-foreground data-active:ring-3 data-active:ring-ring/30',
		className
	)}
	{...restProps}
>
	{cell.char}
	{#if cell.hasFakeCaret}
		<div class="pointer-events-none absolute inset-0 flex items-center justify-center">
			<div class="h-5 w-px bg-foreground motion-safe:animate-pulse"></div>
		</div>
	{/if}
</InputOTPPrimitive.Cell>
