import { describe, expect, it } from 'vitest';
import { prettyInput, previewDiff, summarize, toolLabel } from './tools';

describe('tool calls with partial or invalid input', () => {
	it('prettyInput accepts an input that has not arrived yet', () => {
		expect(prettyInput(undefined)).toBe('');
		expect(prettyInput('not json')).toBe('not json');
		expect(prettyInput({ a: 1 })).toContain('"a": 1');
	});
	it('previewDiff skips edits that are not objects', () => {
		const d = previewDiff('edit', { path: 'a.txt', edits: [null, 'x', { old: 'a' }] });
		expect(d).toContain('-a');
	});
	it('previewDiff and summarize tolerate wrong types', () => {
		expect(previewDiff('write', { content: 5 })).toBeUndefined();
		expect(previewDiff('edit', { edits: 'oops' })).toBeUndefined();
		expect(summarize('task', { agents: 'x' })).toBe('');
		expect(summarize('shell', 'raw string')).toBe('');
		expect(toolLabel('edit', undefined).path).toBe(false);
	});
});
