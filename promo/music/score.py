# SPDX-License-Identifier: AGPL-3.0-only
"""Original score for the GenomeDock film, synthesised from scratch (no samples).

F minor, 112.5 bpm: one beat = 16 video frames at 30 fps, one bar = 64 frames,
so every cut in the film lands on a bar line.

    pip install numpy scipy
    python music/score.py            # -> music/score.wav
    ffmpeg -i music/score.wav -c:a aac -b:a 192k public/score.m4a
"""
import os
import wave

import numpy as np
from scipy.signal import butter, fftconvolve, sosfilt

SR = 44100
BPM = 112.5
BEAT = 60 / BPM
BAR = 4 * BEAT
BARS = 31
N = int(BARS * BAR * SR) + SR // 2
rng = np.random.default_rng(7)

L = np.zeros(N)
R = np.zeros(N)
VERB_L = np.zeros(N)  # reverb send
VERB_R = np.zeros(N)
DUCK = np.ones(N)  # side-chain gain driven by the kick


def t_at(bar, beat=0.0):
    return (bar * 4 + beat) * BEAT


def idx(sec):
    return max(0, min(N, int(round(sec * SR))))


def hz(m):
    return 440.0 * 2 ** ((m - 69) / 12)


def lp(x, fc, order=2):
    return sosfilt(butter(order, min(fc, SR / 2 - 100), 'low', fs=SR, output='sos'), x)


def hp(x, fc, order=2):
    return sosfilt(butter(order, fc, 'high', fs=SR, output='sos'), x)


def bp(x, lo, hi, order=2):
    return sosfilt(butter(order, [lo, hi], 'band', fs=SR, output='sos'), x)


def add(sig, start, gain=1.0, pan=0.0, send=0.0, duck=False):
    """Mix a mono (or (2, n) stereo) signal in at `start` seconds."""
    i = idx(start)
    if sig.ndim == 1:
        sig = np.vstack([sig * np.sqrt(0.5 - pan / 2), sig * np.sqrt(0.5 + pan / 2)])
    n = min(sig.shape[1], N - i)
    if n <= 0:
        return
    g = gain * (DUCK[i:i + n] if duck else 1.0)
    L[i:i + n] += sig[0, :n] * g
    R[i:i + n] += sig[1, :n] * g
    if send:
        VERB_L[i:i + n] += sig[0, :n] * g * send
        VERB_R[i:i + n] += sig[1, :n] * g * send


def env_adsr(n, a, d, s, r_len):
    e = np.ones(n) * s
    na, nd, nr = int(a * SR), int(d * SR), int(r_len * SR)
    na = min(na, n)
    e[:na] = np.linspace(0, 1, na, endpoint=False)
    if nd:
        e[na:na + nd] = np.linspace(1, s, min(nd, max(0, n - na)))[: max(0, min(nd, n - na))]
    if nr:
        e[-nr:] *= np.linspace(1, 0, nr) ** 1.5
    return e


def saw(f, n, phase=0.0):
    t = np.arange(n) / SR
    return 2 * ((f * t + phase) % 1.0) - 1


# ------------------------------------------------------------------ harmony
CHORDS = {
    'Fm': [53, 56, 60, 65, 67],
    'Db': [49, 53, 56, 60, 65],
    'Ab': [56, 60, 63, 67, 72],
    'Eb': [51, 55, 58, 63, 65],
}
ROOT = {'Fm': 29, 'Db': 37, 'Ab': 32, 'Eb': 39}
PROG = ['Fm', 'Fm', 'Db', 'Db', 'Ab', 'Ab', 'Eb', 'Eb',
        'Fm', 'Fm', 'Db', 'Db', 'Ab', 'Db', 'Eb', 'Eb',
        'Fm', 'Fm', 'Db', 'Db', 'Ab', 'Ab', 'Eb', 'Eb',
        'Fm', 'Db', 'Db', 'Ab', 'Fm', 'Fm', 'Fm']


def segments():
    """Merge repeated chords into (chord, start_bar, bars)."""
    out = []
    for b, c in enumerate(PROG):
        if out and out[-1][0] == c:
            out[-1][2] += 1
        else:
            out.append([c, b, 1])
    return out


# ------------------------------------------------------------------ pad
def pad_brightness(bar):
    return np.interp(bar, [0, 8, 13, 16, 24, 26, 31], [700, 1100, 2600, 4200, 3000, 1500, 700])


for chord, b0, nb in segments():
    start = t_at(b0) - 0.25
    dur = nb * BAR + 1.6
    n = int(dur * SR)
    tone_l = np.zeros(n)
    tone_r = np.zeros(n)
    for m in CHORDS[chord]:
        f = hz(m)
        for det, side in ((-7, 0), (0, 2), (7, 1)):
            s = saw(f * 2 ** (det / 1200), n, rng.random())
            if side in (0, 2):
                tone_l += s
            if side in (1, 2):
                tone_r += s
    fc = pad_brightness(b0 + nb / 2)
    e = env_adsr(n, 0.9, 0.5, 0.85, 1.4)
    vol = np.interp(b0, [0, 8, 16, 26, 30], [0.034, 0.042, 0.058, 0.036, 0.030])
    st = np.vstack([lp(tone_l, fc, 4), lp(tone_r, fc, 4)]) * e * vol
    add(st, start, send=0.55, duck=True)

# ------------------------------------------------------------------ sub bass
for chord, b0, nb in segments():
    if b0 < 8 or b0 >= 30:
        continue
    start = t_at(b0)
    n = int(nb * BAR * SR)
    t = np.arange(n) / SR
    f = hz(ROOT[chord] + 12)
    s = np.sin(2 * np.pi * f * t) + 0.35 * np.sin(4 * np.pi * f * t)
    s = np.tanh(1.6 * s)
    if 13 <= b0 < 16 or 16 <= b0 < 24:
        # eighth-note pulse
        ph = (t % (BEAT / 2)) / (BEAT / 2)
        s *= 0.55 + 0.45 * np.exp(-ph * 5)
    e = env_adsr(n, 0.02, 0.1, 0.9, 0.12)
    gain = 0.16 if b0 >= 16 else 0.12
    if b0 >= 26:
        gain = 0.09
    add(lp(s, 380) * e, start, gain=gain, duck=True)

# ------------------------------------------------------------------ kick / snare / hats / toms
def kick():
    n = int(0.42 * SR)
    t = np.arange(n) / SR
    f = 44 + 110 * np.exp(-t * 28)
    ph = 2 * np.pi * np.cumsum(f) / SR
    s = np.sin(ph) * np.exp(-t * 7.5)
    click = rng.standard_normal(n) * np.exp(-t * 900) * 0.4
    return np.tanh(1.8 * (s + click))


def snare():
    n = int(0.3 * SR)
    t = np.arange(n) / SR
    noise = bp(rng.standard_normal(n), 900, 7000) * np.exp(-t * 16)
    body = np.sin(2 * np.pi * 185 * t) * np.exp(-t * 28)
    return noise * 0.9 + body * 0.6


def hat(open_=False):
    n = int((0.22 if open_ else 0.05) * SR)
    t = np.arange(n) / SR
    return hp(rng.standard_normal(n), 7500, 4) * np.exp(-t * (14 if open_ else 70))


def tom(f0):
    n = int(0.5 * SR)
    t = np.arange(n) / SR
    f = f0 * (1 + 0.6 * np.exp(-t * 20))
    return np.sin(2 * np.pi * np.cumsum(f) / SR) * np.exp(-t * 7)


K, S = kick(), snare()


def duck_at(sec, depth=0.5):
    i = idx(sec)
    n = min(int(0.4 * SR), N - i)
    t = np.arange(n) / SR
    DUCK[i:i + n] = np.minimum(DUCK[i:i + n], 1 - depth * np.exp(-t * 9))


# the side-chain curve must exist before the ducked parts are mixed, so drums
# are scheduled first and mixed last
hits = []
for bar in range(8, 26):
    for beat in range(4):
        tb = t_at(bar, beat)
        if bar < 13:
            if beat in (0, 2):
                hits.append(('k', tb, 0.55))
            hits.append(('h', t_at(bar, beat + 0.5), 0.10))
        elif bar < 16:
            if beat in (0, 2) or bar == 15:
                hits.append(('k', tb, 0.6))
            hits.append(('h', t_at(bar, beat + 0.5), 0.12))
        elif bar < 24:
            if beat in (0, 2):
                hits.append(('k', tb, 0.8))
            if beat == 3 and bar % 2:
                hits.append(('k', t_at(bar, 3.5), 0.45))
            if beat in (1, 3):
                hits.append(('s', tb, 0.34))
            for q in (0.25, 0.5, 0.75):
                hits.append(('h', t_at(bar, beat + q), 0.07 if q != 0.5 else 0.11))
        else:  # bars 24-25: thinned out under the constellation
            if beat == 0:
                hits.append(('k', tb, 0.5))
            hits.append(('h', t_at(bar, beat + 0.5), 0.06))
# tom fills
for bar in (19, 23):
    for k, beat in enumerate((3.0, 3.25, 3.5, 3.75)):
        hits.append(('t', t_at(bar, beat), 0.35, [196, 165, 131, 110][k]))
for h in hits:
    if h[0] == 'k':
        duck_at(h[1], 0.55)

# ------------------------------------------------------------------ snare roll + risers (build, bars 13–15)
roll_start, roll_end = t_at(13), t_at(16)
tt = roll_start
while tt < roll_end - 0.02:
    p = (tt - roll_start) / (roll_end - roll_start)
    step = BEAT / (1 if p < 0.33 else 2 if p < 0.66 else 4)
    add(S * (0.08 + 0.3 * p ** 1.5), tt, pan=0.1, send=0.25)
    tt += step


def riser(t0, t1, lo, hi, gain):
    n = int((t1 - t0) * SR)
    x = rng.standard_normal(n)
    out = np.zeros(n)
    chunks = 60
    edges = np.linspace(0, n, chunks + 1).astype(int)
    for c in range(chunks):
        a, b = edges[c], edges[c + 1]
        fc = lo * (hi / lo) ** (c / chunks)
        seg = bp(x[max(0, a - 2000):b], fc * 0.7, min(fc * 1.4, SR / 2 - 200))
        out[a:b] = seg[-(b - a):]
    e = np.linspace(0, 1, n) ** 2.5
    return out * e * gain


add(riser(t_at(13), t_at(16), 300, 9000, 0.28), t_at(13), send=0.3)
add(riser(t_at(2, 2), t_at(4), 400, 5000, 0.14), t_at(2, 2), send=0.5)  # into the warp
add(riser(t_at(25), t_at(26), 600, 10000, 0.18), t_at(25), send=0.5)  # into the end card
# pitch riser in the build
n = int(3 * BAR * SR)
tt_ = np.arange(n) / SR
fr = hz(53) * 2 ** (2 * (tt_ / tt_[-1]) ** 2)
add(lp(np.sin(2 * np.pi * np.cumsum(fr) / SR), 2000) * (tt_ / tt_[-1]) ** 2 * 0.05, t_at(13), send=0.4)


# ------------------------------------------------------------------ impacts
def impact(gain=1.0, length=3.2):
    n = int(length * SR)
    t = np.arange(n) / SR
    f = 28 + 50 * np.exp(-t * 3)
    sub = np.sin(2 * np.pi * np.cumsum(f) / SR) * np.exp(-t * 1.6)
    noise = lp(rng.standard_normal(n), 3000) * np.exp(-t * 3.5) * 0.5
    return np.tanh((sub + noise) * 1.4) * gain


add(impact(0.55), t_at(4), send=0.5)
add(impact(0.9), t_at(16), send=0.6)
add(impact(0.5, 4), t_at(26), send=0.7)


# ------------------------------------------------------------------ bell / piano motif
def bell(m, length=3.0, gain=0.1):
    n = int(length * SR)
    t = np.arange(n) / SR
    f = hz(m)
    s = np.zeros(n)
    for k, (mul, amp, dec) in enumerate(((1, 1, 2.2), (2, 0.45, 3.5), (3.01, 0.22, 5), (4.2, 0.12, 7), (5.43, 0.06, 9))):
        s += amp * np.sin(2 * np.pi * f * mul * t + k) * np.exp(-t * dec)
    s *= np.minimum(1, t * 400)
    return s * gain


MOTIF = [(0, 0, 72), (0, 2, 67), (1, 0, 68), (1, 2, 65), (2, 0, 68), (2, 2, 65), (3, 0, 60), (3, 2.5, 63),
         (4, 0, 72), (4, 2, 68), (5, 0, 67), (5, 2, 72), (6, 0, 70), (6, 2, 67), (7, 0, 67), (7, 3, 70)]
for i, (b, beat, m) in enumerate(MOTIF):
    add(bell(m, gain=0.09), t_at(b, beat), pan=(-0.25 if i % 2 else 0.25), send=0.6)
for i, (b, beat, m) in enumerate(MOTIF[:8]):
    add(bell(m + 12, gain=0.055), t_at(26 + b / 2, beat), pan=(-0.3 if i % 2 else 0.3), send=0.75)
add(bell(65, 5, 0.08), t_at(30), send=0.8)
add(bell(72, 5, 0.05), t_at(30, 0.5), send=0.8)

# ------------------------------------------------------------------ arpeggio (bars 8–25)
PATTERN = [0, 2, 3, 4, 3, 2, 1, 2, 0, 2, 3, 4, 3, 4, 2, 3]
for bar in range(8, 26):
    notes = sorted(CHORDS[PROG[bar]])
    bright = np.interp(bar, [8, 13, 16, 24, 26], [1400, 2600, 5200, 3000, 1800])
    for step in range(16):
        if bar < 13 and step % 2:
            continue
        m = notes[PATTERN[step] % len(notes)] + 12
        n = int(0.32 * SR)
        t = np.arange(n) / SR
        s = saw(hz(m), n) * 0.6 + np.sin(2 * np.pi * hz(m) * 2 * t) * 0.2
        s = lp(s * np.exp(-t * 11), bright)
        acc = 1.0 if step % 4 == 0 else 0.7
        g = 0.062 * acc * (1.25 if bar >= 16 else 1.0)
        ts = t_at(bar, step / 4)
        pan = 0.35 if step % 2 else -0.35
        add(s, ts, gain=g, pan=pan, send=0.35, duck=True)
        # dotted-eighth echo, other side
        add(s, ts + 0.75 * BEAT, gain=g * 0.35, pan=-pan, send=0.4, duck=True)

# ------------------------------------------------------------------ drums (mixed last)
for h in hits:
    kind, ts, g = h[0], h[1], h[2]
    if kind == 'k':
        add(K, ts, gain=g * 0.62)
    elif kind == 's':
        add(S, ts, gain=g, send=0.3)
    elif kind == 'h':
        add(hat(), ts, gain=g, pan=0.25)
    elif kind == 't':
        add(tom(h[3]), ts, gain=g, pan=(h[3] - 150) / 200, send=0.3)
for bar in (16, 20):
    add(hat(True), t_at(bar), gain=0.12, send=0.4)

# ------------------------------------------------------------------ reverb + master
ir_len = int(3.2 * SR)
ti = np.arange(ir_len) / SR
pre = int(0.022 * SR)
irs = []
for seed in (1, 2):
    g = np.random.default_rng(seed)
    ir = g.standard_normal(ir_len) * np.exp(-ti * 2.1)
    ir = lp(ir, 5500)
    ir[:pre] = 0
    irs.append(ir / np.sqrt(np.sum(ir ** 2)))
wet_l = fftconvolve(hp(VERB_L, 180), irs[0])[:N]
wet_r = fftconvolve(hp(VERB_R, 180), irs[1])[:N]
L_out = L + wet_l * 0.9
R_out = R + wet_r * 0.9
mix = np.vstack([L_out, R_out])
mix = hp(mix, 28)
# bus compressor (feed-forward, RMS detector): 2.5:1 above -14 dB
from scipy.signal import lfilter
det = np.sqrt(lfilter([0.0015], [1, -0.9985], (mix ** 2).mean(0)) + 1e-12)
lvl = 20 * np.log10(det / np.max(det))
gr = np.where(lvl > -14, (lvl + 14) * (1 - 1 / 2.5), 0)
gr = lfilter([0.002], [1, -0.998], gr)
mix *= 10 ** (-gr / 20)
# level: the main section (bars 16-24) at about -13 dBFS RMS, peaks soft-limited below -0.8 dBFS
seg = mix[:, int(t_at(16) * SR):int(t_at(24) * SR)]
mix *= 10 ** (-13 / 20) / np.sqrt(np.mean(seg ** 2))
ceil = 10 ** (-0.8 / 20)
mix = ceil * np.tanh(mix / ceil)
fade = np.ones(N)
fn = int(1.5 * SR)
fade[-fn:] = np.linspace(1, 0, fn) ** 2
mix *= fade
rms = 20 * np.log10(np.sqrt(np.mean(mix ** 2)))
print(f'duration {N / SR:.2f}s, rms {rms:.1f} dBFS')

out = os.path.join(os.path.dirname(__file__), 'score.wav')
pcm = (mix.T * 32767).astype(np.int16)
with wave.open(out, 'wb') as w:
    w.setnchannels(2)
    w.setsampwidth(2)
    w.setframerate(SR)
    w.writeframes(pcm.tobytes())
print('wrote', out)
