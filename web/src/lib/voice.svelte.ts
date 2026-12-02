// Voice input: record with MediaRecorder, turn the recording into a 16 kHz mono WAV (what the
// server's transcriber takes) and send it to `POST /api/transcribe`. A failed transcription keeps
// the recording so the person can try again; the text is never sent as a prompt from here.

export type VoiceState = 'idle' | 'recording' | 'transcribing' | 'failed';

/** Longest recording; the server refuses more than its own `[voice] max_secs`. */
export const MAX_MS = 120_000;

/** 16-bit PCM WAV of mono samples in -1..1. */
export function wavOf(samples: Float32Array, rate: number): Uint8Array {
	const out = new Uint8Array(44 + samples.length * 2);
	const v = new DataView(out.buffer);
	const tag = (at: number, s: string) =>
		[...s].forEach((c, i) => v.setUint8(at + i, c.charCodeAt(0)));
	tag(0, 'RIFF');
	v.setUint32(4, 36 + samples.length * 2, true);
	tag(8, 'WAVEfmt ');
	v.setUint32(16, 16, true);
	v.setUint16(20, 1, true);
	v.setUint16(22, 1, true);
	v.setUint32(24, rate, true);
	v.setUint32(28, rate * 2, true);
	v.setUint16(32, 2, true);
	v.setUint16(34, 16, true);
	tag(36, 'data');
	v.setUint32(40, samples.length * 2, true);
	samples.forEach((s, i) =>
		v.setInt16(44 + i * 2, Math.round(Math.max(-1, Math.min(1, s)) * 32767), true)
	);
	return out;
}

/** What the recorder needs from the browser; tests pass fakes. */
export interface Deps {
	start(): Promise<{ stop(): Promise<Blob> }>;
	transcribe(audio: Blob): Promise<string>;
}

/** The state machine behind the mic button. */
export class Voice {
	state = $state<VoiceState>('idle');
	error = $state('');
	private take: { stop(): Promise<Blob> } | null = null;
	private kept: Blob | null = null;
	private timer: ReturnType<typeof setTimeout> | undefined;

	constructor(
		private deps: Deps,
		private onText: (text: string) => void
	) {}

	/** Starts recording, or stops it and transcribes. A failed run is retried with its recording. */
	async toggle() {
		if (this.state === 'recording') return this.finish();
		if (this.state === 'transcribing') return;
		if (this.state === 'failed' && this.kept) return this.send(this.kept);
		this.error = '';
		try {
			this.take = await this.deps.start();
		} catch (e) {
			this.fail(e, 'The microphone could not be used.');
			return;
		}
		this.state = 'recording';
		this.timer = setTimeout(() => void this.finish(), MAX_MS);
	}

	/** Stops recording and sends nothing: for a button that goes away or a lost right to control. */
	async cancel() {
		clearTimeout(this.timer);
		const take = this.take;
		this.take = null;
		this.kept = null;
		this.error = '';
		this.state = 'idle';
		await take?.stop().catch(() => {});
	}

	/** Drops a kept recording and goes back to idle. */
	discard() {
		this.kept = null;
		this.error = '';
		this.state = 'idle';
	}

	private async finish() {
		clearTimeout(this.timer);
		const take = this.take;
		this.take = null;
		if (!take) return;
		this.state = 'transcribing';
		try {
			this.kept = await take.stop();
		} catch (e) {
			this.fail(e, 'The recording could not be read.');
			return;
		}
		await this.send(this.kept);
	}

	private async send(audio: Blob) {
		this.state = 'transcribing';
		try {
			const text = (await this.deps.transcribe(audio)).trim();
			this.kept = null;
			this.state = 'idle';
			if (text) this.onText(text);
		} catch (e) {
			// The server refused the recording itself: retrying the same one cannot work.
			const status = (e as { status?: number }).status;
			if (status === 400 || status === 413) this.kept = null;
			this.fail(e, 'Transcription failed.');
		}
	}

	private fail(e: unknown, fallback: string) {
		this.error = e instanceof Error && e.message ? e.message : fallback;
		this.state = 'failed';
	}
}

/** The browser's recorder: MediaRecorder, decoded and resampled to a 16 kHz mono WAV on stop. */
export async function browserRecorder(): Promise<{ stop(): Promise<Blob> }> {
	const stream = await navigator.mediaDevices.getUserMedia({ audio: true });
	const rec = new MediaRecorder(stream);
	const chunks: Blob[] = [];
	rec.ondataavailable = (e) => e.data.size && chunks.push(e.data);
	rec.start();
	return {
		stop: () =>
			new Promise<Blob>((resolve, reject) => {
				rec.onstop = async () => {
					stream.getTracks().forEach((t) => t.stop());
					try {
						const ctx = new AudioContext({ sampleRate: 16000 });
						const audio = await ctx.decodeAudioData(
							await new Blob(chunks, { type: rec.mimeType }).arrayBuffer()
						);
						void ctx.close();
						resolve(
							new Blob([wavOf(audio.getChannelData(0), audio.sampleRate) as BlobPart], {
								type: 'audio/wav'
							})
						);
					} catch (e) {
						reject(e);
					}
				};
				rec.stop();
			})
	};
}
