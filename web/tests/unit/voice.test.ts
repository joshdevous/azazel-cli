import { describe, expect, it, vi } from 'vitest';
import { Voice, wavOf } from '$lib/voice.svelte';

const blob = new Blob(['x']);
function make(transcribe: (b: Blob) => Promise<string>) {
	const got: string[] = [];
	const v = new Voice({ start: async () => ({ stop: async () => blob }), transcribe }, (t) =>
		got.push(t)
	);
	return { v, got };
}

describe('Voice', () => {
	it('records, transcribes and hands the text over once', async () => {
		const { v, got } = make(async () => ' hello ');
		await v.toggle();
		expect(v.state).toBe('recording');
		await v.toggle();
		expect(v.state).toBe('idle');
		expect(got).toEqual(['hello']);
	});
	it('keeps the recording when transcription fails and retries it', async () => {
		const send = vi.fn().mockRejectedValueOnce(new Error('busy')).mockResolvedValueOnce('ok');
		const { v, got } = make(send);
		await v.toggle();
		await v.toggle();
		expect(v.state).toBe('failed');
		expect(v.error).toBe('busy');
		await v.toggle();
		expect(send).toHaveBeenCalledTimes(2);
		expect(send.mock.calls[1][0]).toBe(blob);
		expect(got).toEqual(['ok']);
	});
	it('fails when the microphone is refused', async () => {
		const v = new Voice(
			{ start: async () => Promise.reject(new Error('denied')), transcribe: async () => '' },
			() => {}
		);
		await v.toggle();
		expect(v.state).toBe('failed');
	});
});

describe('wavOf', () => {
	it('writes a 16-bit mono header', () => {
		const w = wavOf(new Float32Array([0, 1]), 16000);
		expect(String.fromCharCode(...w.slice(0, 4))).toBe('RIFF');
		expect(w.length).toBe(48);
		expect(new DataView(w.buffer).getInt16(46, true)).toBe(32767);
	});
});
