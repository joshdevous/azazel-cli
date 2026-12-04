<script lang="ts">
	import { PinInput as InputOTPPrimitive } from 'bits-ui';
	import { cn } from '$lib/utils.js';

	let {
		ref = $bindable(null),
		value = $bindable(''),
		inputRef = $bindable(null),
		class: className,
		...restProps
	}: InputOTPPrimitive.RootProps = $props();
</script>

<!-- The real field lies over the cells, transparent. bits-ui sets it in `monospace` inline; the
     page's mono face replaces that, as the cells use it. -->
<InputOTPPrimitive.Root
	bind:ref
	bind:value
	bind:inputRef
	data-slot="input-otp"
	class={cn('flex items-center font-mono has-disabled:opacity-50 [&_input]:font-mono!', className)}
	{...restProps}
/>
