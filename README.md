# DPDFNet2 + WebRTC AGC2 (Win64 VST2)

Single-DLL, pure-Rust system-wide microphone processor for **Equalizer APO** and other 64-bit Windows VST2 hosts:

1. **DPDFNet2 48 kHz HR** (`crates/dc-denoise`, embedded weights, runtime AVX2+FMA) — removes fans, hiss, and keyboard clicks.
2. **WebRTC AGC2 (`AdaptiveDigital`)** via `sonora` — speech-gated auto-gain that boosts quiet or far-away speech without lifting background noise.

**Footprint:** ~20 MB RAM (`audiodg.exe`), ~1.7% CPU while mic is active (0% idle), **0 MB VRAM**, zero external DLLs or background apps.

---

## Quick Install (Equalizer APO)

1. Download `dpdfnet2_agc2.dll` from [Releases](https://github.com/ARareUsername/dpdfnet2-agc2-vst2/releases).
2. Copy it to `C:\Program Files\EqualizerAPO\VSTPlugins\` (do **not** leave it in `Downloads` or `AppData` — Windows `audiodg.exe` runs as `LOCAL SERVICE` and needs read access).
3. Set your microphone format to **48000 Hz** in Windows Sound Control Panel (`mmsys.cpl` → **Recording** → Properties → **Advanced**).
4. Add this to your Equalizer APO capture config (e.g. `config.txt` or an included `mic-voice.txt`):

```text
Stage: capture
Preamp: 0 dB

# Cut low-end rumble / plosives before denoising & AGC
Filter: ON HPQ Fc 90 Hz Q 0.707

# DPDFNet2 + WebRTC AGC2 (Headroom 4 dB, MaxGain 50 dB, MaxNoise -48 dBFS, OutGain 0 dB)
VSTPlugin: Library dpdfnet2_agc2.dll Denoise 1 AGC 1 Headrm 0.333333 MaxGain 1 MaxNois 0.55 OutGain 0.5
```

> **Note:** This plugin is intentionally **headless** (no custom GUI window on **Open panel**). Configure parameters directly in your config file using normalized `0.0–1.0` values.

---

## Discord & In-Game Voice Tips

- Keep **Bypass System Audio Input Processing** set to **Off** in Discord.
- Turn **Off** Discord's built-in **Noise Suppression** and **Automatic Gain Control** to avoid double-processing.
- Your mic will now sound consistent across Discord, MS Teams, and in-game voice chats.

## OBS Studio & Other VST2 Hosts

Copy `dpdfnet2_agc2.dll` to `C:\Program Files\VSTPlugins\` and add it as a **VST 2.x Plug-in** filter (works in OBS, Reaper, FL Studio, Audacity, etc.).

---

## Parameters

Equalizer APO uses normalized `0.0–1.0` values:

| # | Key | Default | Normalized | Physical Range |
|---|-----|---------|------------|----------------|
| 0 | `Denoise` | On | `1` (`>= 0.5`) | Off / On |
| 1 | `AGC` | On | `1` (`>= 0.5`) | Off / On |
| 2 | `Headrm` | 4.0 dB | `0.333333` | 0–12 dB |
| 3 | `MaxGain` | 50.0 dB | `1` | 0–50 dB |
| 4 | `MaxNois` | -48.0 dBFS | `0.55` | -70 to -30 dBFS |
| 5 | `OutGain` | 0.0 dB | `0.5` | -12 to +12 dB |

---

## Build from Source

```powershell
cargo test --release
cargo build --release
```

Output DLL: `target\release\dpdfnet2_agc2.dll`

---

## License & Attributions

This project is licensed under **GPL-3.0-only** ([LICENSE](LICENSE)).

- **Pure-Rust DPDFNet2 runtime (`crates/dc-denoise`):** [`LoreanXavier/gravecord`](https://github.com/LoreanXavier/gravecord) (GPL-3.0).
- **DPDFNet2 model & weights:** Ceva ([`ceva-ip/DPDFNet`](https://github.com/ceva-ip/DPDFNet)), Apache-2.0 (`crates/dc-denoise/model/LICENSE`).
- **WebRTC AGC2 (`sonora`):** [`dignifiedquire/sonora`](https://github.com/dignifiedquire/sonora), BSD-3-Clause.
