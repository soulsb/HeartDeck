"use strict";

// The sound of the heart: two short low thumps per beat, made here instead of played from a file.

class HeartSound {
  constructor() {
    this.context = null;
    /** Called once if the browser does not let the sound through. */
    this.onBlocked = null;
  }

  /** `volume` from 0 to 1. */
  beat(volume) {
    if (!this.context) {
      const context = (this.context = new AudioContext());
      setTimeout(() => context.state === "suspended" && this.onBlocked?.(), 3000);
    }
    // Browsers start silent; OBS and the HeartDeck window allow sound without a click.
    if (this.context.state === "suspended") this.context.resume().catch(() => {});
    const now = this.context.currentTime + 0.01;
    this.thump(now, volume, 62);
    this.thump(now + 0.16, volume * 0.65, 50);
  }

  thump(at, volume, pitch) {
    const { context } = this;
    const loudness = context.createGain();
    loudness.gain.setValueAtTime(0.0001, at);
    loudness.gain.exponentialRampToValueAtTime(Math.max(0.0002, volume), at + 0.012);
    loudness.gain.exponentialRampToValueAtTime(0.0001, at + 0.17);
    loudness.connect(context.destination);
    // The second tone is what small speakers can play.
    for (const [tone, share] of [[pitch, 1], [pitch * 2.4, 0.35]]) {
      const wave = context.createOscillator();
      const part = context.createGain();
      part.gain.value = share;
      wave.frequency.setValueAtTime(tone * 1.7, at);
      wave.frequency.exponentialRampToValueAtTime(tone, at + 0.06);
      wave.connect(part).connect(loudness);
      wave.start(at);
      wave.stop(at + 0.2);
    }
  }

  /** An audio device kept open costs energy, so silence closes it. */
  stop() {
    this.context?.close().catch(() => {});
    this.context = null;
  }
}
