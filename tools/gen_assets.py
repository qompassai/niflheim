#!/usr/bin/env python3
"""Generate the slice's placeholder art + audio assets deterministically.

Token: a 48x64 delver sprite drawn with PIL primitives (canon sprite
size per ART-BIBLE §8). Audio: estate-pipeline placeholder cues —
deterministic WAVs synthesized from sine partials, 22050 Hz mono
16-bit, written as files only (never played here).
"""
import math
import os
import struct
import sys
import wave

from PIL import Image, ImageDraw

OUT = sys.argv[1]  # wt/assets directory


def make_token(path: str) -> None:
    img = Image.new("RGBA", (48, 64), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    # Cloak: a deep-slate hooded figure with an ice-blue trim.
    d.polygon([(24, 14), (10, 60), (38, 60)], fill=(38, 52, 74, 255))
    d.polygon([(24, 14), (17, 60), (31, 60)], fill=(52, 70, 98, 255))
    # Hood + face.
    d.ellipse([15, 4, 33, 24], fill=(30, 40, 58, 255))
    d.ellipse([18, 9, 30, 22], fill=(216, 188, 160, 255))
    # Eyes.
    d.point([(21, 15), (22, 15), (26, 15), (27, 15)], fill=(20, 20, 26, 255))
    # Tally-red sash (the accent).
    d.line([(16, 34), (32, 44)], fill=(184, 41, 33, 255), width=3)
    # Lantern in the right hand: warm dot in an iron frame.
    d.rectangle([36, 36, 44, 48], outline=(24, 24, 28, 255), width=2)
    d.ellipse([38, 39, 42, 45], fill=(244, 196, 92, 255))
    # Boots.
    d.rectangle([15, 59, 22, 63], fill=(18, 18, 22, 255))
    d.rectangle([26, 59, 33, 63], fill=(18, 18, 22, 255))
    img.save(path)


SR = 22050


def tone(freq: float, dur: float, vol: float = 0.5, slide: float = 0.0) -> list[int]:
    n = int(SR * dur)
    out = []
    for i in range(n):
        t = i / SR
        f = freq * (1.0 + slide * (i / n))
        env = min(1.0, i / (SR * 0.01)) * (1.0 - i / n) ** 1.5
        s = math.sin(2 * math.pi * f * t) + 0.3 * math.sin(4 * math.pi * f * t)
        out.append(int(32767 * vol * env * s / 1.3))
    return out


def seq(notes: list[tuple[float, float, float]]) -> list[int]:
    out: list[int] = []
    for freq, dur, vol in notes:
        out.extend(tone(freq, dur, vol))
    return out


def write_wav(path: str, samples: list[int]) -> None:
    with wave.open(path, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(SR)
        w.writeframes(b"".join(struct.pack("<h", max(-32767, min(32767, s))) for s in samples))


def make_audio(audio_dir: str) -> None:
    os.makedirs(audio_dir, exist_ok=True)
    write_wav(f"{audio_dir}/click.wav", tone(880, 0.06, 0.35))
    write_wav(f"{audio_dir}/step.wav", tone(196, 0.07, 0.3, slide=-0.3))
    write_wav(f"{audio_dir}/proof.wav", seq([(523.25, 0.12, 0.4), (783.99, 0.2, 0.4)]))
    write_wav(f"{audio_dir}/refusal.wav", tone(110, 0.22, 0.5, slide=-0.15))
    write_wav(
        f"{audio_dir}/boss_fall.wav",
        seq([(392.0, 0.14, 0.45), (329.63, 0.14, 0.45), (261.63, 0.3, 0.5)]),
    )
    write_wav(
        f"{audio_dir}/extract.wav",
        seq([(523.25, 0.1, 0.4), (659.25, 0.1, 0.4), (783.99, 0.1, 0.4), (1046.5, 0.22, 0.45)]),
    )
    write_wav(f"{audio_dir}/delve.wav", seq([(329.63, 0.16, 0.4), (246.94, 0.26, 0.4)]))


if __name__ == "__main__":
    art = os.path.join(OUT, "art")
    os.makedirs(art, exist_ok=True)
    make_token(os.path.join(art, "token.png"))
    make_audio(os.path.join(OUT, "audio"))
    print("assets generated under", OUT)
