<script lang="ts">
	// The wordmark of the design handover (azazel-wordmark.svg, azazel-mark.svg): the ember mark and
	// "Azazel" in outlined Space Grotesk, so no third face is loaded. The word takes the text colour.
	// `size` is the side of the mark; the word is drawn to scale beside it.
	let { size = 22, word = true }: { size?: number; word?: boolean } = $props();
	// The mark is 28 units of a drawing 32 high and, with the word, 105 wide.
	const unit = $derived(size / 28);
</script>

<svg
	viewBox={word ? '0 0 105 32' : '0 2 28 28'}
	width={word ? 105 * unit : size}
	height={word ? 32 * unit : size}
	class="block shrink-0"
	role="img"
	aria-label="Azazel"
	data-brand={word ? 'wordmark' : 'mark'}
>
	<rect y="2" width="28" height="28" rx="8" fill="var(--primary)" />
	<path
		d="M7.6 21.7 14 9.6l6.4 12.1M12.1 18.5h3.8"
		fill="none"
		stroke="var(--primary-foreground)"
		stroke-width="2.5"
		stroke-linecap="round"
		stroke-linejoin="round"
	/>
	{#if word}
		<path
			fill="currentColor"
			d="M38.44 23.5 42.66 8.1H47.26L51.49 23.5H48.76L47.83 19.98H42.09L41.17 23.5ZM42.71 17.56H47.22L45.15 9.75H44.78ZM52.91 23.5V20.46L59.12 15.05V14.72H53.13V12.63H61.85V15.67L55.64 21.08V21.41H62.02V23.5ZM67.92 23.81Q66.77 23.81 65.85 23.4Q64.92 22.99 64.39 22.22Q63.85 21.45 63.85 20.33Q63.85 19.23 64.39 18.48Q64.92 17.74 65.87 17.35Q66.82 16.97 68.03 16.97H71.17V16.31Q71.17 15.45 70.64 14.91Q70.12 14.37 68.99 14.37Q67.89 14.37 67.33 14.89Q66.77 15.4 66.6 16.22L64.26 15.45Q64.53 14.59 65.11 13.89Q65.69 13.18 66.66 12.75Q67.63 12.32 69.04 12.32Q71.17 12.32 72.39 13.39Q73.61 14.46 73.61 16.48V20.75Q73.61 21.41 74.23 21.41H75.15V23.5H73.37Q72.58 23.5 72.07 23.1Q71.57 22.71 71.57 22.03V21.98H71.19Q71.06 22.29 70.73 22.73Q70.4 23.17 69.73 23.49Q69.06 23.81 67.92 23.81ZM68.33 21.74Q69.59 21.74 70.38 21.02Q71.17 20.31 71.17 19.1V18.88H68.18Q67.37 18.88 66.86 19.23Q66.35 19.58 66.35 20.27Q66.35 20.93 66.88 21.33Q67.41 21.74 68.33 21.74ZM76.63 23.5V20.46L82.83 15.05V14.72H76.85V12.63H85.56V15.67L79.35 21.08V21.41H85.73V23.5ZM93.23 23.81Q91.61 23.81 90.36 23.12Q89.12 22.42 88.43 21.16Q87.73 19.89 87.73 18.2V17.93Q87.73 16.22 88.42 14.96Q89.1 13.71 90.33 13.02Q91.56 12.32 93.17 12.32Q94.75 12.32 95.94 13.02Q97.13 13.71 97.79 14.96Q98.45 16.22 98.45 17.89V18.79H90.29Q90.33 20.07 91.19 20.84Q92.05 21.61 93.3 21.61Q94.53 21.61 95.13 21.07Q95.72 20.53 96.03 19.85L98.12 20.93Q97.81 21.52 97.23 22.19Q96.64 22.86 95.68 23.34Q94.71 23.81 93.23 23.81ZM90.31 16.88H95.87Q95.79 15.8 95.05 15.16Q94.31 14.52 93.15 14.52Q91.94 14.52 91.21 15.16Q90.48 15.8 90.31 16.88ZM100.84 23.5V8.1H103.37V23.5Z"
		/>
	{/if}
</svg>
