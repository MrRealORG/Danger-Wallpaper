# Danger Wallpaper 0.10.0

Free live wallpapers for Windows 10 and 11. Explore 18 scenes, spin 3D sculptures, tuck a live clock behind the scenery and download twelve new 4K wallpapers.

[![Danger Wallpaper desktop preview with a clock behind the Alpenglow peak](assets/homepage.webp)](https://mrrealorg.github.io/Danger-Wallpaper/)

[Explore the website](https://mrrealorg.github.io/Danger-Wallpaper/) · [4K wallpapers](https://mrrealorg.github.io/Danger-Wallpaper/wallpapers.html) · [Installation guide](START.txt)

[Windows x64 EXE](https://raw.githubusercontent.com/MrRealORG/Danger-Wallpaper/1c5f44e66784fb5aae403dbe1abb68cacabd236e/blood-wallpaper.exe) · [Full wallpaper ZIP](https://raw.githubusercontent.com/MrRealORG/Danger-Wallpaper/1c5f44e66784fb5aae403dbe1abb68cacabd236e/blood-wallpaper-windows-x64.zip) · [Releases](https://github.com/MrRealORG/Danger-Wallpaper/releases)

Exit any running copy from the tray before upgrading. Run **blood-wallpaper.exe**.
Manual launches open Settings. **Start with Windows** runs quietly in the tray.
When upgrading from an older startup entry, switch it off and on once to update its path.

## Wallpaper collection

Choose a design in **Settings → Wallpaper → Scene**. Both downloads include all 18 scene choices in the EXE.
The ZIP adds seven editable presets in `examples` and twenty ordinary PNG wallpapers in `Wallpapers` — including twelve new 4K wallpapers.
Right-click any PNG in Windows to use it without running the app.

| [Lagoon](assets/wallpapers/Lagoon.png) | [Sora](assets/wallpapers/Sora.png) | [Ember](assets/wallpapers/Ember.png) |
|---|---|---|
| ![Turquoise coastline](assets/wallpapers/Lagoon.png) | ![Misty forest ridges](assets/wallpapers/Sora.png) | ![Desert sunset](assets/wallpapers/Ember.png) |

### New 4K wallpapers

[![Twelve new 4K wallpapers: Aurora Fjord, Sakura Dawn, Neon Rain, Cloud Sea, Bioluminescent Bay, Alpine Mirror, Lavender Dusk, Canyon River, Glacier Lagoon, Sky Islands, Obsidian Tide and Rainforest Falls](assets/wallpaper-pack.jpg)](https://mrrealorg.github.io/Danger-Wallpaper/wallpapers.html)

Preview and download each one on the [4K wallpaper gallery](https://mrrealorg.github.io/Danger-Wallpaper/wallpapers.html).
Every wallpaper below is a 3840 × 2160 PNG in [`assets/wallpapers`](assets/wallpapers).

| Wallpaper | Scene | Wallpaper | Scene |
|---|---|---|---|
| [Aurora Fjord](assets/wallpapers/Aurora-Fjord-4K.png) | Arctic aurora over a mirror-still fjord | [Lavender Dusk](assets/wallpapers/Lavender-Dusk-4K.png) | Endless lavender rows at golden hour |
| [Sakura Dawn](assets/wallpapers/Sakura-Dawn-4K.png) | Mount Fuji framed by cherry blossom at first light | [Canyon River](assets/wallpapers/Canyon-River-4K.png) | An emerald river winding through red sandstone |
| [Neon Rain](assets/wallpapers/Neon-Rain-4K.png) | A rain-slick city avenue in cyan and magenta | [Glacier Lagoon](assets/wallpapers/Glacier-Lagoon-4K.png) | Blue icebergs on a mirror lagoon at sunset |
| [Cloud Sea](assets/wallpapers/Cloud-Sea-4K.png) | Granite peaks above a rolling sea of clouds | [Sky Islands](assets/wallpapers/Sky-Islands-4K.png) | Floating ruins and waterfalls above the clouds |
| [Bioluminescent Bay](assets/wallpapers/Bioluminescent-Bay-4K.png) | Glowing surf beneath the Milky Way | [Obsidian Tide](assets/wallpapers/Obsidian-Tide-4K.png) | Liquid obsidian ribbons laced with gold |
| [Alpine Mirror](assets/wallpapers/Alpine-Mirror-4K.png) | Turquoise lake and larch gold under granite spires | [Rainforest Falls](assets/wallpapers/Rainforest-Falls-4K.png) | A rainforest waterfall with a rainbow in the mist |

Use **Import** to restore the original colors and clock settings from the [presets](examples).
The three new landscape presets turn off the desktop clock. You can enable it again in Settings.

- **Crimson** layers a manga portrait over the time, set in [Anton](assets/fonts/Anton-OFL.txt).
- **Still** places a silver clock behind graphite ridges.
- **Moonveil** moves through floating temples, cherry blossoms and waterfalls.
- **Opal** is a faceted sculpture you can spin by dragging the desktop.

## Live clock animation

Press **Ctrl + Alt + L** for an 860 ms entrance with a turning sculpture, shifting glass highlights
and three ribbons of light. Press **Esc** to ease back to the desktop. The same 780 ms reveal
runs after Windows reports a successful sign-in. Disable **Animate wallpaper after sign-in**
to skip both transitions. The app also follows the Windows animation preference.

## Create a wallpaper pack

Use **Import…** and **Export…** in Settings to share a scene and its clock as a ZIP-based `.wallpeper` file.
Try [Opal](examples/Opal.wallpeper) or follow the [creator guide](PACKS.md) to add your own OBJ model.

## New 3D scenes

![Orbital rings, Lotus bloom, Triple helix, Pearl constellation, Ripple halo and Twisted ribbon](assets/sculptures.jpg)

Select any of the six sculptures under **Wallpaper → Scene**. Drag on the bare desktop to spin it.
Each one is a depth-tested triangle mesh. Try Chrome on Triple helix or Gold on Ripple halo.
All components of a sculpture share one draw call. Geometry is generated when you change scenes.

## Clock and lock screen

| Action | Shortcut |
|---|---|
| Open the live clock | Ctrl + Alt + L |
| Enlarge the desktop clock | Ctrl + Alt + plus |
| Shrink the desktop clock | Ctrl + Alt + minus |
| Lock the PC securely | Win + L |

The same actions are available from the tray if a shortcut is already in use. In the
live clock, scroll the mouse wheel to resize. Settings offers 11 sizes from 40% to 165%.
Narrow displays limit the maximum width to keep the time visible.

- Choose **Glass** or **Pearl** and adjust the size, date, seconds and 12/24-hour time.
  On Alpenglow the peak passes in front of the digits. **Digital 3D** keeps the
  draggable seven-segment clock on Mountains and Ocean. Other scenes use Glass instead.
- **Open live clock** opens a full-screen view of the live wallpaper.
  The PC remains unlocked until you click **Lock PC** or press **Win + L**. Click outside the button or press Esc to return.
- **Set lock screen picture** sends a clock-free still of the primary monitor's wallpaper
  to Windows. The app reads its own render target only. No desktop icons, apps or
  notifications are captured. Repeat after changing scenes to update the picture.
  If Windows declines the request, choose Picture and browse to
  `%LOCALAPPDATA%\Blood Wallpaper\Lock screen.png` in Windows lock screen settings.
- **Lock Windows now** in the tray menu or **Win + L** starts the real Windows lock.
  Windows owns the secure desktop, clock and sign-in prompts. When Windows reports
  a successful unlock, the live scene eases away to reveal the desktop and open apps over 780 ms.
  To disable motion, turn off **Animate wallpaper after sign-in** or Windows animation
  effects. The previous system picture can be restored in Windows Personalization.

## Build and run

```powershell
cargo run --release                                  # Alpenglow on a fresh install
cargo run --release -- --material chrome             # ceramic | chrome | glass | gold
cargo run --release -- C:\models\statue.glb --material gold
```

Select the Custom model / knot scene for model and material options. Drop a `model.glb` beside the exe (or in `assets/`) and pick **Reload** from the tray.

## Phase 6: real planets and the real Moon

- **Planets & Moon close-up** (`scene = space`, tray > Scene, or Settings): the Moon, Earth, Mars,
  Jupiter, Saturn, Venus and Neptune, rendered from real texture maps built into the exe.
  - **Moon:** NASA LRO colour mosaic + LOLA laser-altimeter elevation, so craters cast real relief
    along the terminator. It shows **tonight's actual phase** (or pin Full / Gibbous / Half /
    Crescent) and rocks gently with libration, near side toward you, like the real one.
  - **Earth:** day map, drifting clouds, city lights on the night side, sun glint on the oceans,
    blue atmosphere rim.
  - **Saturn:** rings with the Cassini division, the rings' shadow on the globe and the globe's
    shadow on the rings. The whole system is sized to fit.
  - Mars (relief), Jupiter, Venus and Neptune with their own atmosphere glows. Each spins on its
    real axial tilt. Drag to spin it yourself; it coasts and settles.
  - `body_size`: 0.85 fills the screen, up to 2.4 for a surface fly-by that overflows it.
- **The moon in the mountains and ocean scenes is now the real NASA Moon too**, at tonight's phase.
- **Textured .glb models:** the object scene now uses a model's base-colour texture, so free models
  from NASA 3D Resources (public domain), Poly Haven (CC0) or Sketchfab (downloadable, check each
  licence) look like their pictures. Export or download as a single `.glb`, then set `model =`.
- Maps are decoded only for the body on screen, once; CPU copies are freed after upload.
- Credits: assets/space/CREDITS.txt (NASA SVS CGI Moon Kit; Solar System Scope, CC BY 4.0).

## Phase 5: drag, 3D clock, sky FX, Settings window

- **Click and drag the moon.** It follows your cursor across the sky, relights the mountains and
  the sea as it moves, and sinks behind the ridges (or into the sea) if you pull it low. Where you
  leave it is saved per scene.
- **3D clock in the scene.** Seven-segment digits placed in the world, so peaks hide it when you
  drag it behind them. Glowing, anti-aliased (alpha-to-coverage with MSAA), colon breathes with
  the seconds. 12/24-hour and seconds options.
- **Spin the floating object** by dragging it; it coasts and settles with inertia.
- **Sky FX:** shooting stars, drifting clouds lit by the moon, optional aurora.
- **Settings window** (tray > Settings..., or double-click the tray icon): scene, sky, material,
  size, anti-aliasing, frame rates, clock and FX toggles, Start with Windows, Reset positions,
  Edit .ini file. Every change applies instantly; nothing to save.
- Changing a toggle no longer rebuilds geometry, so options apply in one frame.

Mouse buttons are read with `GetAsyncKeyState` only on frames being rendered anyway (no hooks),
and a drag only starts when you press on the bare desktop over the moon, clock or object.

## Phase 4: Ocean, real-time sky, app icon

- **Moonlit Ocean** (`scene = ocean`, or tray > Scene): four Gerstner swells animated in the
  vertex shader, Fresnel sky reflection, a glittering moon path that breaks up on every wave,
  drifting ripples, light through the crests. Loops seamlessly; still one draw call.
- **Sky follows your clock** (`sky = auto`): night, dawn, day and sunset blend through the day.
  Stars fade out by day and the moon becomes the sun. Updated once a minute (one tiny buffer
  write), so it costs nothing. Pin a look with `sky = night | dawn | day | dusk`.
- **App icon + version info** embedded in the exe (needs the Windows SDK's rc.exe, which comes
  with the VS C++ build tools; if it's missing the build still succeeds without the icon).

## Phase 3: Moonlit Mountains

`scene = landscape` renders ridged mountain ranges with snow on the high
ridges, layered atmospheric fog, a cratered gibbous moon with a soft halo, and twinkling stars.
Still one draw call: terrain (~100k triangles), moon and sky share one buffer and one shader.

- **Mouse parallax:** the camera follows your cursor on a heavy spring. Near hills slide more
  than distant peaks and the moon barely moves, so it reads as real depth. The moon halo
  brightens while the cursor moves.
- **Auto-fit:** vertical field of view is fixed and the width follows your screen, so 4:3, 16:9,
  21:9 and 32:9 fill edge to edge. Portrait and near-square screens get a taller view. It
  re-fits on resolution, DPI and monitor changes, and spans multi-monitor setups as one panorama.
- **Big models:** `scene = object` with any `.glb`. The soft budget is now 250k triangles.
- **Settings auto-apply:** save `blood-wallpaper.ini` in any editor and it applies instantly
  (kernel change notification, zero cost while idle).
- **Battery aware:** on battery or Battery Saver, FPS caps at 30 active and 20 idle.
- **Fades:** smooth fade-in on start and on scene or material switches.
- **Tray icon:** a tiny sphere rendered from your current material.
- **Parity test:** `blood test .` (or `--engine vm`) checks the Blood core matches the Rust
  fallback over 240 frames for both scenes.

## Phase 2: tray and settings

Tray menu: **Reload Model & Settings · Scene ▸ (Mountains / Ocean / Object) · Material ▸ · Pause · Start with Windows · Settings... · Exit** (double-click the tray icon for Settings)

`blood-wallpaper.ini` is created beside the exe on first run. Read-only folders fall back to `%LOCALAPPDATA%\Blood Wallpaper`.

| Key | Default | What it does |
|---|---|---|
| `scene` | `alpenglow` | `alpenglow` (photographic depth scene), `orbit`, `bloom`, `gyre`, `pearls`, `ripple`, `twist`, `landscape` (mountains), `ocean` (sea), `space` (planets & moon) or `object` |
| `body` | `moon` | space scene: moon, earth, mars, jupiter, saturn, venus, neptune |
| `body_size` | `0.85` | space scene size (fraction of screen height; above 1 overflows) |
| `moon_phase` | `real` | real (tonight), full, gibbous, half, crescent |
| `clock`, `clock_seconds`, `clock_24h` | on, off, on | Desktop clock, seconds and time format |
| `clock_style` | glass | glass, pearl, digital |
| `clock_date` | on | Date above the Glass or Pearl clock |
| `clock_size` | 1.0 | Clock scale, 0.4 to 1.65 |
| `unlock_animation` | on | Animate the return from a Windows lock or preview |
| `shooting_stars`, `clouds`, `aurora` | on, on, off | sky effects |
| `moon_mountains`, `clock_ocean`, ... | empty | where you dragged them (azimuth, elevation) |
| `sky` | `auto` | `auto` (follows your clock), `night`, `dawn`, `day`, `dusk` |
| `model` | empty | `.glb` path (empty = `model.glb` beside the exe, else torus knot) |
| `material` | `ceramic` | `ceramic`, `chrome`, `glass`, `gold` (also set from the tray) |
| `matcap` | empty | your own MatCap image, PNG/JPG (overrides the material's) |
| `normal_map` | empty | your own tileable normal map, PNG/JPG (GPU-built mips) |
| `normal_strength` | material | 0 to 1 |
| `msaa` | `4` | anti-aliasing samples 1/2/4/8, auto-falls back if unsupported |
| `active_fps` / `idle_fps` | `60` / `30` | cursor-moving vs idle frame rate |
| `object_size` | `0.45` | object height as a fraction of the primary monitor |
| `rim_color`, `bg_top`, `bg_bottom` | material | `#RRGGBB` |

Images load through Windows Imaging Component (built into Windows), so no decoder is bundled.
Free MatCaps: search "matcap library" (e.g. nidorx/matcaps on GitHub); 256 to 1024 px works best.
On very weak iGPUs at 4K, set `msaa = 2` or `1`.
Requires the MSVC toolchain (`rustup default stable-x86_64-pc-windows-msvc`).
Logs go to the debugger (use Sysinternals DebugView).

## Build the Blood core (optional)

Blood is pre-alpha (tested against v0.0.26). `blood check` passes on `blood/scene_core.blood`.

```powershell
# install: https://blood-lang.org  (Windows installer)
cd blood
blood check .
blood build . --release --emit staticlib -o out/scene_core.lib
cd ..
cargo run --release --features blood_core
```

If your Blood release refuses `staticlib` on Windows (its docs list staticlib targets for Linux
and Apple), build a DLL instead and link its import library:

```powershell
cd blood
blood build . --release --emit cdylib -o out/scene_core.dll
cd ..
$env:BLOOD_LINK_KIND="dylib"; cargo run --release --features blood_core
# keep scene_core.dll next to blood-wallpaper.exe
```

`BLOOD_LIB_DIR` overrides where `build.rs` looks for `scene_core.lib` (default `blood/out`).

### The C ABI

```c
typedef struct { float time, dt, mouse_x, mouse_y; } FrameInput;           // 16 B
typedef struct { float px, py, vx, vy; } SceneState;                          // 16 B, caller-owned
typedef struct { float model_matrix[16]; float fresnel_power, morph_factor, _pad[2]; } FrameUniforms; // 80 B
void blood_step_scene(const FrameInput*, SceneState*, FrameUniforms*);      // floating object
void blood_step_landscape(const FrameInput*, SceneState*, FrameUniforms*);  // camera parallax
```

One change from the original spec: Blood exports can't keep mutable globals, so the spring
state lives in a caller-owned `SceneState` passed as a middle argument. Same math, same layout,
zero allocation on both sides.

## Layout

```
Cargo.toml / build.rs        feature `blood_core` links scene_core.lib, otherwise Rust fallback
blood/package.blood          Blood package manifest (FFI symbol allow-list)
blood/scene_core.blood       Blood scene core (object motion + landscape parallax)
blood/scene_core_test.blood  Blood vs Rust parity tests
shaders/wallpaper.hlsl       the only shader: VS + PS, compiled at startup (vs_4_0 / ps_4_0)
src/main.rs                  windows, message loop, pacing, pause logic
src/scene.rs                 FFI types + identical Rust fallback
src/renderer.rs              D3D11 device, swap chain, one draw call
src/clock.rs                 cached clock and date masks
src/lock_screen.rs           native lock request, picture export, preview and reveal
assets/fonts/                Manrope (Latin subset, weight 760) and SIL OFL 1.1
assets/alpenglow.png         original AI-generated mountain wallpaper
assets/wallpapers/           bundled PNG wallpapers, including twelve 4K wallpapers
src/desktop.rs               0x052C WorkerW hook (Win10 + Win11 24H2 layouts)
src/occlusion.rs             per-monitor coverage + fullscreen-app detection
src/mesh.rs                  .glb loader, torus knot, procedural mountains, ocean, moon
src/sky.rs                   time-of-day palettes (night / dawn / day / dusk)
src/vista.rs                 click-and-drag (moon, clock, object spin), positions
src/settings_ui.rs           native Settings window
src/space.rs                 planets & moon: embedded maps, axial tilts, real lunar phase
assets/space/                NASA / Solar System Scope maps (+ CREDITS.txt)
assets/icon.ico              app icon embedded at build time
src/textures.rs              procedural studio MatCaps + tileable normal map with mips
src/tray.rs                  tray menu
src/config.rs                blood-wallpaper.ini load/save
src/imaging.rs               WIC image loading (custom MatCap / normal map)
src/autostart.rs             Start with Windows (HKCU Run key)
```

## Verification

Run `cargo test --release --locked` on Windows. For the optional Direct3D smoke
test on an interactive desktop, run `cargo test --release render_clock -- --ignored`.
Set `WALLPAPER_FRAMES` to an existing directory to save the test renders.
The smoke test does not lock the machine or modify personalization settings.

## Rendering and power

- Alpenglow uses a single triangle with no depth buffer or MSAA target. The clock
  mask uploads on time or date changes, once per minute by default. The Settings
  thumbnail is a snapshot refreshed on edits. Preview composition resources are
  released when the preview closes.

- **One draw call per frame**, background included: a full-screen triangle sits at the end of
  the index buffer, routed to the far plane by the vertex shader, early-Z rejected under the mesh.
  No colour clear (the background writes every pixel), no post-processing.
- **Baked lighting:** MatCap studio probe + tangent-free normal map + one-line Fresnel rim.
- **Rendering pauses when hidden.** maximized/fullscreen coverage on every monitor, fullscreen D3D apps,
  presentation mode, locked session, or display off → the thread blocks in `WaitMessage`.
  Re-checks are event-driven (WinEvent foreground/minimize/move, out-of-context, no mouse
  hook) plus a 1.5 s safety timer, debounced to 120 ms.
- **Adaptive FPS:** `GetCursorPos` only on rendered frames. 60 FPS while the cursor moves over
  the desktop, then glides down to 30 FPS. Pacing uses a high-resolution waitable timer.
- **Footprint:** frame latency 1, flip-discard swap chain, immutable buffers, textures generated
  once and freed on the CPU side, working set trimmed after load, EcoQoS + below-normal priority.
- **Resilience:** Explorer restarts (re-hook + tray re-add), display changes, device loss, and
  the static wallpaper is repainted on exit.

## Honest numbers

The 20 MB target is realistic for private memory; the GPU driver DLLs alone can push the
reported working set past it on some Intel/AMD drivers. Check in Task Manager → Details →
"Memory (private working set)".
