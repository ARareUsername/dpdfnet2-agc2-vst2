# DPDFNet2 + WebRTC AGC2 (64-bit VST2)

Single-DLL system-wide microphone processor for **Equalizer APO** (Windows):
1. **DPDFNet2 48 kHz HR** (`crates/dc-denoise`, AVX2-accelerated, embedded weights) — strips fans, hiss, and keyboard clicks.
2. **WebRTC AGC2 (`AdaptiveDigital`)** via `sonora` — speech-gated auto-gain that boosts quiet/far speech without raising the background noise floor.

## Build & Test

```powershell
cargo test --release
cargo build --release
```

Output DLL: `target\release\dpdfnet2_agc2.dll`

## Parameters

| # | Name | Default | Range |
|---|------|---------|-------|
| 0 | Denoise | On | Off / On |
| 1 | AGC | On | Off / On |
| 2 | Headroom | 5.0 dB | 0–12 dB |
| 3 | Max Gain | 50.0 dB | 0–50 dB |
| 4 | Max Noise | -50.0 dBFS | -70 to -30 dBFS |
| 5 | Output Gain | 0.0 dB | -12 to +12 dB |

## License & Attributions

This project is licensed under **GPL-3.0-only** ([LICENSE](LICENSE)).

- **Pure-Rust DPDFNet2 runtime (`crates/dc-denoise`):** [`LoreanXavier/gravecord`](https://github.com/LoreanXavier/gravecord) (GPL-3.0).
- **DPDFNet2 model & weights:** Ceva ([`ceva-ip/DPDFNet`](https://github.com/ceva-ip/DPDFNet)), Apache-2.0 (`crates/dc-denoise/model/LICENSE`).
- **WebRTC AGC2 (`sonora`):** [`dignifiedquire/sonora`](https://github.com/dignifiedquire/sonora), BSD-3-Clause.
