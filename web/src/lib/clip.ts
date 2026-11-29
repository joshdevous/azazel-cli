// Tool output can run to tens of thousands of lines. The page shows the start and the end of it and
// keeps the rest one click away: the cost of a long output is the DOM it makes, not the text.

export type Clipped = { head: string; tail: string; hiddenLines: number; hiddenChars: number };

const isHigh = (c: number) => c >= 0xd800 && c <= 0xdbff;
const isLow = (c: number) => c >= 0xdc00 && c <= 0xdfff;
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
	if (h.length > headMax) {
		// Not between the two halves of a surrogate pair.
		const cut = isHigh(h.charCodeAt(headMax - 1)) ? headMax - 1 : headMax;
		h = h.slice(0, cut);
	}
	const tailMax = maxChars - headMax;
	if (t.length > tailMax) {
		const from = t.length - tailMax;
		t = t.slice(isLow(t.charCodeAt(from)) ? from + 1 : from);
	}
	// Lines the button stands for: those wholly between the two parts. The line the head stops in
	// and the one the tail starts in are partly shown; a head that ends on a line break leaves the
	// next line whole.
	const between = text.slice(h.length, text.length - t.length);
	return {
		head: h,
		tail: t,
		hiddenLines: Math.max(0, breaks(between) - (h.endsWith('\n') ? 0 : 1)),
		hiddenChars: between.length
	};
}
