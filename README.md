<h1 align="center">
  <br>
  <img src="assets/logo.png" alt="Paradise6" width="180">
  <br>
  <b>Paradise6</b>
  <br>
</h1>

<h4 align="center">
  Grand Theft Auto VI (Xbox Series, v1.0.2.1) running natively on Windows PC from your own copy — tuned for high FPS, zero stutter, and PC keyboard & mouse play.
</h4>

<p align="center">
  <a href="#showcase">Showcase</a> ·
  <a href="#whats-new-in-paradise6">What's New</a> ·
  <a href="#requirements">Requirements</a> ·
  <a href="#quick-start">Quick Start</a> ·
  <a href="#in-game-hotkeys">Hotkeys</a> ·
  <a href="#credits--license">Credits & License</a>
</p>

---

> [!IMPORTANT]
> **Clean-room repository.** This repository contains **zero game files, keys, executables, or proprietary SDK binaries**. You must supply your own readable copy of the Xbox Series package (`game_scarlett_master.exe`, v1.0.2.1). Nothing here decrypts or bypasses protection, and nothing connects online. Translated shaders, caches, and saves stay strictly local on your PC.

## Showcase

<p align="center">
  <img src="assets/showcase.png" alt="Paradise6 running GTA VI at 2560x1440 — 25.2 rendered FPS, 151.4 FPS with Frame Generation, 0 frames over 100 ms" width="100%">
</p>

Measured on **NVIDIA GeForce RTX 5070 (12 GB)** + **32 GB RAM** at **2560×1440** (Series X profile, dynamic 1080–1440p, `-FrameGen 6`):

| Metric | Measured Result |
|---|---|
| **Rendered FPS** | **25.2 FPS** (39.6 ms frame, **36 ms P50 / 39 ms P99 / 39 ms MAX**) |
| **Shown FPS (Frame Gen)** | **151.4 FPS** (smooth pacing, zero spikes) |
| **Stutter (>100 ms / >1 s frames)** | **0 / 0** (`PIPES PENDING 0`, `WAITS PIPES 0.0`) |
| **GPU / Submit Split** | **33.1 ms GPU busy** · **22.6 ms submit busy** · **0.0 ms GPU wait** |
| **VRAM** | **9.0 / 10.5 GB** |

---

## What's New in Paradise6

Built on top of **ParadiseVI Continued** and the **VIctory** community runtime, Paradise6 focuses on breaking the GPU/CPU walls, eliminating stutters, and delivering a clean PC-first experience:

### Performance & Stutter Fixes
- **Immutable stride-table CSE (`paradisevi-shader`):** Marks host lookup-table reads (`SLOT_TABLE_STRIDES` / `SLOT_STRIDES`) as `Effect::Pure` in `opt.rs`, allowing full dominator-tree deduplication across exports, LDS stores, barriers, and UAV writes.
- **Fast `ambient.rs` indirect-light stand-in:** Rewrote `gather` from a 16-thread brute-force loop to an **8×8 `groupshared`-tiled** compute pass and parallelized `mean` (1 thread → 64-thread tree reduction).
- **Zero multi-second pipeline freezes:** Lowered `PARADISEVI_PIPELINE_WAIT_MS` to **50 ms** (configurable in F1) so newly encountered areas compile asynchronously instead of freezing for up to 10 seconds.
- **Submit-thread & HLE wins:** Enabled `PARADISEVI_AHEAD_SPLIT=1` by default, capped DirectStorage workers to avoid starving title threads, decoupled 1 kHz gamepad polling from 244× `GetAsyncKeyState` scans, replaced per-timer OS threads in `xasync.rs` with a single timer wheel, and fixed permanent `NOT_WATCHED` lock-in.
- **Memory & coherency fixes:** Fixed the 4 GiB `STAGING` pool cap bug (`pool.rs`), lowered idle RAM retention from 5 min → 30 s, added a 256 MiB byte cap to `EXACT_SPARE`, enabled `PARADISEVI_COMMIT_FLOOR`, fixed `picked` unlanded GPU-write clobbers (`keep_stores()`), and enabled `PARADISEVI_FETCH_CHECK=1`.

### Visual Quality & Frame Generation
- **Interior & neon lighting fixes (`ambient.rs`):** Capped sky-depth cell weights (stopping small windows from outweighing interior walls 4×), preserved saturated red/blue neon & taillight reflections in `guard_reflect`, and gated `Air`/`Alpha` passes on `Resolve` completion.
- **Frame Generation upgrades (`fg.rs`, `fsr.rs`, `ffx.rs`):** Forwarded the title's real vertical FOV (`0.471 rad` instead of hardcoded `60°`), expanded the HUD-less copy ring from 2 → 4 slots to prevent HUD ghosting, wired `PARADISEVI_FG_RESET_STALE` into FSR 3 FG, and guarded `PARADISEVI_HW_RT` against conflicting FG startups.
- **Hardware RT (`-HardwareRT`) stability:** Cleared leased `used_buf` before TLAS remap (fixing false `BlasLru` pinning) and clamped `execute_build` dispatch groups to `65,535`.

### PC-First Controls & Redesigned Paradise6 UI
- **`-pc` launch switch:** Forces PC keyboard & mouse button prompt icons (`PARADISEVI_PROMPTS=keyboard`) instead of PS5/Xbox glyphs, and applies tuned mouse look defaults (`sensitivity 1.35`, `curve 0.5`, `deadzone 0.24`).
- **Redesigned Paradise6 UI:**
  - **F4 Trainer:** New Vice-sunset neon pink/violet theme (`Paradise6`), all unwired/dead entries removed so every menu item works, `Fast run` fixed to apply per-frame, plus `Fast swim` and `No reload` wired up.
  - **F3 Stats Panel & F1 Settings:** Midnight-violet + ice-cyan `PARADISE6` HUD, F1 settings trimmed to clean player-facing options fitting on one screen, and `Paradise6 | ...` window title.
- **Fixed GameInput crash:** Fixed a `Device::new` slice-length panic (`id[..7]` vs `b"paradisevi"`) in `paradisevi-hle`.

---

## Requirements

- **Your own copy** of GTA VI (Xbox Series v1.0.2.1) with `game_scarlett_master.exe` readable on disk.
- **Windows 10 or 11 (x64)** with an AVX2-capable CPU and **32 GB RAM** recommended.
- **Direct3D 12 GPU** with Shader Model 6.6 and Mesh Shaders (NVIDIA RTX 40/50 for DLSS Frame Generation / Multi-Frame Gen; RTX 20/30 or AMD can use FSR 3 Frame Gen).
- **[Rust](https://rustup.rs/)** (installs pinned toolchain automatically) + **Visual Studio 2022 Build Tools** (*Desktop development with C++*) for the first build.
- **NVIDIA Control Panel → Shader Cache Size: Unlimited** (strongly recommended so precompiled pipelines are never evicted).

---

## Quick Start

1. **Clone this repository:**
   ```powershell
   git clone <your-repo-url> paradise6
   cd paradise6
   ```

2. **NVIDIA cards (one-time):** Fetch NVIDIA's official DLSS & Streamline redistributables (~70 MB, directly from NVIDIA's GitHub):
   ```powershell
   .\d3d12\Get-NVIDIA-DLSS.cmd
   ```

3. **Windows 10 only (one-time):** Fetch Microsoft's D3D12 Agility SDK (Shader Model 6.6):
   ```powershell
   .\d3d12\Get-D3D12.cmd
   ```

4. **Launch (2560×1440, Series X, PC icons & mouse tuning, Frame Gen):**
   ```powershell
   powershell -ExecutionPolicy Bypass -File scripts\play-d3d12.ps1 `
     -Game "D:\path\to\your\GTA6" `
     -Data "C:\gta6shaders" `
     -SeriesX -Lowest 1080 -FrameGen 5 -Fullscreen -pc `
     -More @{ PARADISEVI_OUTPUT_1440 = '1' }
   ```

   - The **first launch** builds `paradisevi.exe`, translates all shaders, and warms used pipelines (a few minutes once).
   - Every launch after that starts in seconds — add `-NoPrecompile` to jump straight in:
     ```powershell
     & .\scripts\play-d3d12.ps1 -Game "D:\path\to\your\GTA6" -Data "C:\gta6shaders" -SeriesX -Lowest 1080 -FrameGen 5 -Fullscreen -NoPrecompile -pc -More @{ PARADISEVI_OUTPUT_1440='1' }
     ```

### Useful Switches

| Switch | Description |
|---|---|
| `-pc` | Forces **keyboard & mouse button prompt icons** and applies crisp PC mouse-look tuning |
| `-FrameGen 2..6` | DLSS Frame Generation / Multi-Frame Gen multiplier (RTX 40: `2`, RTX 50: up to `6`) |
| `-Lowest 1080` | Series X dynamic resolution floor (1080–1440p) — best balance of sharpness and FPS |
| `-Resolution 1440` | Locks internal render height to 1440p (sharper, heavier) |
| `-SeriesS` | Lighter Series S profile (720p → 1080p DLSS) |
| `-HardwareRT` | Experimental DXR 1.1 hardware ray tracing (disables Frame Gen automatically) |
| `-NoPrecompile` | Skip startup shader/pipeline precompile check |
| `-Fullscreen` | Borderless fullscreen |
| `-Log` | Write detailed runtime log to `%LOCALAPPDATA%\ParadiseVI\logs` |

---

## In-Game Hotkeys

| Key | Action |
|---|---|
| **F1** | **Paradise6 Settings** (Upscaler, Frame Gen, FPS cap, Shader Wait MS, DLSS Sharpness, etc.) |
| **F3** | **Paradise6 FPS & Performance HUD** (Rendered FPS, FG FPS, P50/P99/Max, GPU/Submit ms, RAM/VRAM) |
| **F4** | **Paradise6 Trainer Menu** (Player, Vehicle, Spawner, Weapons, World, Time, Weather, Teleport, Mouse tuning) |
| **Alt + Enter** | Toggle borderless fullscreen |
| **Esc** | Pause and release mouse cursor |

---

## Repository Layout

- `d3d12/` — Playable Rust Direct3D 12 runtime (`paradisevi.exe`), shader translator, HLE, and Paradise6 UI.
- `scripts/` — Windows (`play-d3d12.ps1`) and Linux (`play-linux.sh`) launchers, test runners, and clean-room verifier (`check_no_game_data.py`).
- `runtime/` & `make_game.py` — Original C++20 Vulkan runtime & offline RDNA2 → SPIR-V pipeline (not required to play).
- `launcher/`, `mods/`, `viewer/`, `docs/` — Web/native launcher, Lua mod support, local asset viewer, and measured technical docs.

---

## Credits & License

- Built upon **ParadiseVI Continued** (`ProjectParadiseVI/mandy`) and **VIctory** (`Marvisak/VIctory`) and its community forks (`VIctory-NVIDIA`, `VIctory-7900XTX`, `victory-fork`, `VIctory-Belobug-AMD`, `vilocity`, `aki-runtime`, `rpf9-explorer`, `Mesa`, `LLVM`, `SPIRV-Tools`, `libHttpClient`). See [d3d12/README.md](d3d12/README.md) for full per-commit attribution.
- Licensed under **GPL-3.0-or-later** ([LICENSE](LICENSE)). Third-party components retain their respective licenses.
- Grand Theft Auto and all related trademarks belong to their respective owners. This project is not affiliated with or endorsed by them.
