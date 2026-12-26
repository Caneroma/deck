#!/usr/bin/env python3
"""Make the sound a timer rings with: three soft tones, under 2 s.

Writes packaging/sounds/timer.wav (16 bit, mono, 44.1 kHz, PCM) from sine tones with a
short fade in and out, so that no tone clicks. The file is embedded in the program
(crates/host/src/timers/ring.rs), so run this again only when the sound should change.

Usage:
  python3 scripts/gen-timer-sound.py
"""

import math
import struct
import wave
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "packaging" / "sounds" / "timer.wav"

RATE = 44100
AMPLITUDE = 0.28  # soft: about a quarter of full scale
FADE = 0.012      # seconds of fade in and out for each tone

# (frequency in Hz, length in s, silence after it in s)
TONES = [
    (660.0, 0.22, 0.08),
    (660.0, 0.22, 0.08),
    (880.0, 0.34, 0.0),
]
TAIL = 0.10  # silence at the end


def tone(frequency, length):
    count = int(round(length * RATE))
    fade = int(round(FADE * RATE))
    samples = []
    for n in range(count):
        envelope = 1.0
        if n < fade:
            envelope = 0.5 - 0.5 * math.cos(math.pi * n / fade)
        elif n >= count - fade:
            envelope = 0.5 - 0.5 * math.cos(math.pi * (count - 1 - n) / fade)
        samples.append(AMPLITUDE * envelope * math.sin(2 * math.pi * frequency * n / RATE))
    return samples


def build():
    samples = []
    for frequency, length, gap in TONES:
        samples.extend(tone(frequency, length))
        samples.extend([0.0] * int(round(gap * RATE)))
    samples.extend([0.0] * int(round(TAIL * RATE)))
    return samples


def main():
    samples = build()
    OUT.parent.mkdir(parents=True, exist_ok=True)
    frames = b"".join(
        struct.pack("<h", int(round(max(-1.0, min(1.0, value)) * 32767))) for value in samples
    )
    with wave.open(str(OUT), "wb") as out:
        out.setnchannels(1)
        out.setsampwidth(2)
        out.setframerate(RATE)
        out.writeframes(frames)
    print(f"wrote {OUT} ({len(samples) / RATE:.2f} s)")


if __name__ == "__main__":
    main()
