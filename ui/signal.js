"use strict";

// The signals of a workout and a run: short tones, made here instead of played from a file. Loud and plain,
// because they have to be understood without looking at the screen.

let tones = null;

/** Phones let a page make sounds only after a tap. */
function unlockSignals() {
  tones ??= new AudioContext();
  tones.resume().catch(() => {});
}
const canSignal = () => tones?.state === "running";

/** Pitch in hertz, start and length in seconds. Up means faster, down means slower. */
const TUNES = {
  tick: [[880, 0, 0.09]],
  work: [[1175, 0, 0.5]],
  rest: [[784, 0, 0.18], [523, 0.22, 0.4]],
  faster: [[587, 0, 0.14], [784, 0.17, 0.14], [1047, 0.34, 0.24]],
  slower: [[1047, 0, 0.14], [784, 0.17, 0.14], [587, 0.34, 0.24]],
  done: [[784, 0, 0.16], [988, 0.2, 0.16], [1175, 0.4, 0.5]],
  kilometer: [[659, 0, 0.12], [784, 0.13, 0.12], [988, 0.26, 0.12], [1319, 0.39, 0.45]],
};
const BUZZ = { work: [400], rest: [200, 100, 200], faster: [120, 80, 120, 80, 120], slower: [500, 150, 500], done: [200, 100, 600], kilometer: [150, 80, 150, 80, 400] };

function playSignal(kind) {
  if (BUZZ[kind]) navigator.vibrate?.(BUZZ[kind]);
  unlockSignals();
  // A phone without a tap would play everything at once later.
  if (tones.state === "suspended" && !window.__TAURI__) return;
  const now = tones.currentTime + 0.02;
  for (const [pitch, start, length] of TUNES[kind]) {
    const loudness = tones.createGain();
    loudness.gain.setValueAtTime(0.0001, now + start);
    loudness.gain.exponentialRampToValueAtTime(0.35, now + start + 0.01);
    loudness.gain.setValueAtTime(0.35, now + start + length - 0.03);
    loudness.gain.exponentialRampToValueAtTime(0.0001, now + start + length);
    loudness.connect(tones.destination);
    const wave = tones.createOscillator();
    // Small speakers play a triangle better than a pure tone.
    wave.type = "triangle";
    wave.frequency.value = pitch;
    wave.connect(loudness);
    wave.start(now + start);
    wave.stop(now + start + length);
  }
}
