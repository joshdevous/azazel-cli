// Tool output can run to tens of thousands of lines. The page shows the start and the end of it and
// keeps the rest one click away: the cost of a long output is the DOM it makes, not the text.

export type Clipped = { head: string; tail: string; hiddenLines: number; hiddenChars: number };

const breaks = (s: string) => s.split('\n').length - 1;

/** The first `head` and last `tail` lines of `text`, and no more than `maxChars` characters in all. */
export function clip(text: string, { head = 80, tail = 240, maxChars = 32_000 } = {}): Clipped {
	const lines = text.split('\n');
	const byLines = lines.length > head + tail;
	if (!byLines && text.length <= maxChars)
		return { head: text, tail: '', hiddenLines: 0, hiddenChars: 0 };
	let h = byLines ? lines.slice(0, head).join('\n') : text;
	let t = byLines ? lines.slice(lines.length - tail).join('\n') : text;
	// The end of an output (the error, the summary) matters more than its start.
	const headMax = Math.floor(maxChars / 4);
	if (h.length > headMax) h = h.slice(0, headMax);
	if (t.length > maxChars - headMax) t = t.slice(t.length - (maxChars - headMax));
	const hiddenChars = text.length - h.length - t.length;
	return {
		head: h,
		tail: t,
		hiddenLines: Math.max(0, breaks(text) - breaks(h) - breaks(t) - 1),
		hiddenChars
	};
}
