# AVL BASIC

<table align="center">
<tr>
  <td width="50%"><a href="samples/3d-furniture-room-lights.bas"><img src="samples/showcase/3d-furniture-room-lights.png" alt="Red and blue lamps cast shadows on opposite walls and on either side of the cactus on the coffee table" width="350"></a></td>
  <td width="50%"><a href="samples/3d-utah-teapot.bas"><img src="samples/showcase/3d-utah-teapot.png" alt="The Utah Teapot rendered with Gouraud shading in AVL BASIC" width="350"></a></td>
</tr>
<tr>
  <td width="50%"><a href="samples/game-dustline.bas"><img src="samples/showcase/game-dustline.png" alt="Dustline racing on a banked dirt circuit" width="350"></a></td>
  <td width="50%"><a href="samples/3d-raytracer.bas"><img src="samples/showcase/3d-raytracer.png" alt="RayTracer rendering reflective and refractive spheres over a checkerboard floor" width="350"></a></td>
</tr>
</table>

AVL BASIC is a native Rust implementation of a classic-style BASIC system with
line-numbered programs, immediate mode, an integrated full-screen editor and
debugger, structured control flow, matrix operations, sequential data files,
sprites, mouse and keyboard input, a built-in 2D and 3D graphics engine,
CPC-style sound synthesis, and modern audio playback.

The project is built around the Rust runtime: a fast native executable for
daily use, packaged distribution, and source builds.

## What's new in 1.8

`FMESH`, `GMESH` and `TMESH` draw indexed meshes with flat colors, Gouraud
shading or textures. Add `SCENE` to transform, light, project and clip a model
using the active pose, camera and light. Start with the
[two orbiting cubes](samples/3d-cube2.bas) or explore the
[room with two lamps](samples/3d-furniture-room-lights.bas). Switch either lamp off
and watch its shadow fall across the wall or floor.

The [textured cabinet](samples/3d-kaykit-cabinet.bas) loads model data with
`IMPORT` and reads its texture separately. The included
[OBJ converter](samples/obj-to-data/README.md) prepares those files.
The [Utah teapot](samples/3d-utah-teapot.bas) combines a Gouraud mesh with a
depth-tested gradient line and flat triangle.

## What's new in 1.7

Enter `PROFILE` after loading a program to see which lines and routines take
the most time. The report counts visits and estimates time by sampling. The
interpreter now spends less time evaluating scalar expressions and extracting
substrings. Try the [Hilbert curve](samples/g-fhilbert.bas), which displays
its drawing time as you change the order with the mouse wheel.

Use `CONTINUE` to skip to the next iteration of a `FOR` or `WHILE` loop, and
`MAT X=SOLVE(A,B)` to solve a linear system directly. Graphics programs can
handle scrolling with `ON MOUSE WHEEL`, as in the
[Mandelbrot explorer](samples/g-fmandelbrot.bas). Drawing text, moving sprites,
shading triangles and mapping textures also take advantage of faster CPU routines.

## Language and graphics

`MAT PLOT Field,Shade,0,0,WIDTH,HEIGHT,-1,1` draws a numeric matrix as a
color image. Try the [ripple tank](samples/g-mat-plot.bas) to see how two
waves reinforce or cancel each other, or the [diffraction bench](samples/g-diffraction.bas)
to compare two palettes for a binary mask and a continuous intensity field.

`IMGWIDTH(T$)` and `IMGHEIGHT(T$)` report the pixel dimensions of an RGB or
RGBA image. The [textured zoomer](samples/g-zoomer-tquad.bas) uses them to
find the center of the loaded texture.

Save scores, settings and reports with `OPEN`, `PRINT #`, `WRITE #`, `INPUT #`,
`LINE INPUT #`, `EOF` and `CLOSE`. Sequential files use UTF-8 and support both
plain text and recoverable CSV records. Start with the compact examples for
[scores](samples/f-scores.bas), [text and append](samples/f-text.bas), and
[CSV records](samples/f-records.bas); manual section 5.2 defines the syntax.

`IIF(condition,true-expression,false-expression)` selects a numeric or string
result. It requires all three arguments, evaluates the condition once, and
evaluates only the chosen branch. See [the IIF example](samples/iif.bas).

[Compare smooth and pixelated curves](samples/g-antialias.bas) or watch
[two spinning cubes](samples/3d-cube-bilinear.bas) show the same macaw
with bilinear filtering off and on. Press 0 for a front view, then T to
switch between the default 64 × 64 texture and a 32 × 32 version.
Press R to see what happens if you enlarge the texture before filtering.

Watch the distant tiles on the [moving floor](samples/3d-mipmap.bas).
Both sides use bilinear filtering. Only the right side starts with
mipmapping enabled. Press Space to pause and F to swap sides.

In [Dungeon](samples/game-dungeon.bas), press 1 to toggle bilinear filtering
and 2 to toggle mipmapping. `SCREEN ANTIALIAS`, `SCREEN BILINEAR` and
`SCREEN MIPMAP` each accept `ON` or `OFF`. All start off on every `RUN`.

`TTRIANGLE` and `TQUAD` accept an optional depth-buffer form that combines
perspective-correct texture mapping with vertex RGB modulation. Share the same
numeric depth array with `GTRIANGLE` to mix textured and Gouraud surfaces;
calculate lighting in BASIC and pass its colors at each vertex. Existing affine
texture syntax keeps its behavior. See the self-contained
[textured cube light example](samples/3d-cube-textured-light.bas) and manual
section 6.3 for the three forms.

An optional final transparent color works like `SPRITE` in `TRECTANGLE`,
`TTRIANGLE`, and `TQUAD`. Start with the compact
[2D texture comparison](samples/g-texture-transparent.bas), then the
[transparent cube](samples/3d-cube-transparent.bas), which combines six
grille-textured faces with a four-corner Gouraud background;
transparent texels leave the shared depth buffer untouched.


2D sprites, filled shapes, and affine textures accept a final `ALPHA expression`
clause for opacity from 0 to 1. Color-key holes remain fully transparent;
`SPRITE MOVE` remembers opacity, and fading does not change collision masks.
The [sprite opacity example](samples/g-sprite-alpha.bas) moves a large,
multicolored anime fairy over an anime image and fades it between 0% and 100%.
The [sprite layers example](samples/g-sprite-layers.bas) uses `BLOAD ... AS RGBA`
and `CROP$` to move one fairy sprite with an opaque body and translucent wings.
The [rotating fairy](samples/g-texture-rgba.bas) uses the same PNG with one
`TQUAD` to rotate and scale it. Press SPACE to pause and A to compare RGB and
RGBA. `TRECTANGLE`, `TTRIANGLE` and `TQUAD` all support per-pixel alpha in 2D,
including bilinear filtering and mipmapping. The forms with a depth array
still require RGB, while `TMESH` keeps its 128 alpha threshold. See manual
sections 6.3 and 6.7.

`MODE 640` keeps its classic 640×480 canvas. `MODE 640,360` and `MODE 960`
and `MODE 1280` provide 16:9 canvases at 640×360, 960×540 and 1280×720, alongside 800×600 (`MODE 800`)
and 1024×768 (`MODE 1024`). Every supported mode accepts its height explicitly,
for example `MODE 1024,768`. `SCREEN FULL ON` and `SCREEN FULL OFF` switch
between proportional fullscreen and the normal fixed-size window; Alt+Enter
provides the same control from the keyboard. On Windows, the title-bar Maximize
button also enters fullscreen; Alt+Enter or `SCREEN FULL OFF` returns to a window.
The normal window can be moved
and minimized. Changing `MODE` preserves the fullscreen selection and normal
window position; `SCREEN FULL OFF` restores that position and the current mode's
normal window size. The desktop may adjust placement when the window does not
fit. `WIDTH` and `HEIGHT` always describe the drawing canvas. Console input,
debugger pauses and program termination on Windows and Linux keep graphics
fullscreen only when the terminal is reliably located on another monitor outside
the graphics window.
On the same monitor, or when the terminal cannot be located, graphics temporarily
return to a normal window so the console remains accessible. The next explicit
graphics operation resumes the selected presentation. This fallback also covers
native Wayland terminals and Windows terminals hosting WSL that cannot be
identified through X11. During `DEBUG`, stepping through `SCREEN FULL ON` or a
`MODE` change applies fullscreen at the next pause only when the terminal is
confirmed on another monitor, without requesting graphics focus. `SCREEN CLOSE`
closes the window and discards its remembered position. See
[manual section 6.1](MANUAL.txt) for the complete syntax and console behavior.

On macOS, Alt+Enter (Option+Return on an Apple keyboard) and `SCREEN FULL`
use a proportional fullscreen window managed by AppKit. When control returns
to the console, the graphics window leaves fullscreen if it stays open.
AVL BASIC returns keyboard focus to the launching terminal when macOS can
identify it and the graphics application was active. The next explicit
graphics operation can resume fullscreen.

On Linux desktops with compatible XWayland resolution emulation in a Wayland
session, fullscreen automatically uses a 1280×720 presentation surface that the
desktop scales to the monitor. A pure X11 session keeps ordinary fullscreen;
`SCREEN SYNC` remains available when X11 Present is supported. This reduces presentation work on high-resolution desktops without
changing the physical display mode, other applications' desktop resolution or
the BASIC drawing canvas. Linux uses ordinary fullscreen when that capability
or a compatible mode is unavailable; Windows keeps its usual fullscreen path.
`SCREEN FULL ON` and Alt+Enter use the same automatic selection.

On Windows and Linux desktops that support pointer confinement, `MOUSE OFF`
confines the pointer to the displayed canvas during a running fullscreen program
while its graphics window has keyboard focus, excluding black margins.
`MOUSE ON`, leaving fullscreen, Alt+Tab or returning to the console
releases it, including input, debugger pauses, `STOP` and program end. In a normal
window, `MOUSE OFF` only hides the pointer. Coordinates, buttons and events remain
available; if the desktop cannot confine the pointer, it stays free and BASIC
continues. On macOS, `MOUSE OFF` hides the pointer and it remains free to move.
See [manual section 6.8](MANUAL.txt).

`SCREEN SYNC ON` synchronizes explicit `FRAME` calls with display refresh in
windows or fullscreen. Windows uses a DXGI flip chain, with GDI and the desktop
compositor as fallback. Linux uses X11 Present and macOS uses the Metal
presentation layer.
`SCREEN SYNC OFF` is the default. Both bare `FRAME` and `FRAME fps` support it:
synchronization can wait even without an FPS cap, and slower drawing can miss
refreshes. It reduces tearing and irregular presentation but may add input
latency. `MODE` and `SCREEN` preserve this setting; `SCREEN CLOSE` resets it.
The [widescreen example](samples/g-widescreen.bas) compares these options with
moving bars, Alt+Enter and mouse coordinates. The [VSync example](samples/g-vsync.bas)
uses faster bars to make tearing easier to see. Dustline starts at 960×540 with
synchronization enabled. Press 1 for 960×540 or 2 for 1280×720, V to toggle
synchronization, or F to toggle the optional 60 FPS cap.

## Interactive by design

AVL BASIC keeps the classic immediate-mode workflow: change directory, load a
program, inspect it with `LIST`, and continue from the prompt.

Line labels (`100 Entry:`) identify destinations for jumps, inline
`THEN`/`ELSE`, event handlers, program entry, editing commands and range
endpoints. For example, use `RUN Entry`, `LIST Entry-Finished`, or
`RENUM 100,10,Entry,Finished`. Ordinary program references use the current
routine's scope; global event handlers and immediate commands use root labels.
`CHAIN` resolves its entry label in the program it loads. `RESTORE` uses a
numeric expression identifying a line that contains `DATA`. Manual section 2.1
explains label scopes and the quoted file syntax of `RUN`.

`EDIT` opens the full-screen program editor. `DEBUG` opens the same source in a
full-screen debugger and pauses before the first statement. It provides line
breakpoints, step into/over/out, and a live view of variables, arrays, the call
stack, errors, and timers, including the exact next statement and values
changed since the previous pause. Inspector categories can be collapsed, and
scalars and arrays can be pinned for focused tracking, entirely from the keyboard.
Enter on an array in `ARRAYS` opens a scrollable view. Use G to jump to a
coordinate and Space to pin that specific cell. Pinning an array from `VARIABLES`
tracks its latest write. Enter on a scalar or last-written element edits its
value while paused. In the code panel, F3 sets the next complete statement within
a compatible execution context. F9 restarts from the beginning while retaining
breakpoints and inspector preferences. The BASIC source remains read-only while
debugging.

<p align="center">
  <img src="README-console.png" alt="AVL BASIC interactive session showing the welcome screen, CD, LOAD, and LIST" width="900">
</p>

## See What AVL BASIC Can Do

<table>
<tr>
<td width="33%" valign="top">
  <a href="samples/README.md#highlight-game-crystal"><img src="samples/showcase/game-crystal.png" alt="Crystal Siege: a destructible crystal cathedral and its golden core" width="100%"></a><br>
  <strong>Crystal Siege</strong><br>
  Rescue the golden core, then demolish a cathedral, observatory or skyport with ten shots.
</td>
<td width="33%" valign="top">
  <a href="samples/README.md#highlight-3d-voxel"><img src="samples/showcase/3d-voxel.png" alt="Flight over a procedural voxel landscape" width="100%"></a><br>
  <strong>Voxel World</strong><br>
  Fly over procedural terrain with filtered lighting and fog.
</td>
<td width="33%" valign="top">
  <a href="samples/README.md#highlight-g-smoke"><img src="samples/showcase/g-smoke.png" alt="Colorful two-dimensional smoke simulation" width="100%"></a><br>
  <strong>Smoke Simulation</strong><br>
  Swirling dye driven by pressure projection and vorticity.
</td>
</tr>
<tr>
<td width="33%" valign="top">
  <a href="samples/README.md#highlight-3d-animation2"><img src="samples/showcase/3d-animation2.png" alt="Mathematical surface shaded by a rotating light in real time" width="100%"></a><br>
  <strong>Real-Time Moving Light</strong><br>
  A rotating light shades a procedural surface in real time.
</td>
<td width="33%" valign="top">
  <a href="samples/README.md#highlight-g-fmandelbrot"><img src="samples/showcase/g-fmandelbrot.png" alt="Mandelbrot fractal" width="100%"></a><br>
  <strong>Mandelbrot Explorer</strong><br>
  Deep fractal detail rendered directly with AVL BASIC graphics.
</td>
<td width="33%" valign="top">
  <a href="samples/README.md#highlight-game-dungeon"><img src="samples/showcase/game-dungeon.png" alt="Blue and amber torches cast shadows across the dungeon floor" width="100%"></a><br>
  <strong>AVL Dungeon</strong><br>
  Watch shadows dance across the maze as blue and amber torches flicker. Press L to compare four lighting modes.
</td>
</tr>
<tr>
<td width="33%" valign="top">
  <a href="samples/README.md#highlight-3d-shadow"><img src="samples/showcase/3d-shadow.png" alt="An arch casts a shadow on its inner face and across the floor" width="100%"></a><br>
  <strong>Arch Shadows</strong><br>
  Move the light with the mouse and press Q to change the resolution of the arch's shadow map.
</td>
<td width="33%" valign="top">
  <a href="samples/README.md#highlight-g-maze"><img src="samples/showcase/g-maze.png" alt="Generated maze and solution" width="100%"></a><br>
  <strong>Maze Generator</strong><br>
  Procedural generation with its solution drawn through the maze.
</td>
<td width="33%" valign="top">
  <a href="samples/README.md#highlight-g-old-school"><img src="samples/showcase/g-old-school.png" alt="Old-School Demo with a starfield, copper bars, and a sine scroller" width="100%"></a><br>
  <strong>Old-School Demo</strong><br>
  A demoscene postcard with stars, copper bars, a sine scroller, and original music.
</td>
</tr>
</table>

The [room with two lamps](samples/3d-furniture-room-lights.bas) loads eight models with
`IMPORT`. Walk around with WASD and press 1 or 2 to toggle the red and blue
lights. The [daylight variant](samples/3d-furniture-room.bas) pairs a single
lamp with cool daylight.

Try [seven short 3D examples](samples/README.md#short-3d-examples) to measure a model,
pick an object with the mouse, or cast a shadow on the ground.

**[Explore all 23 visual highlights and the complete 175-program catalog →](samples/README.md)**

## Download

For Windows users, the easiest option is the prebuilt native package:

1. Download the latest `avl-basic-*-windows-x64.zip` from
   [GitHub Releases](https://github.com/dobleproblema/AVL-BASIC/releases/latest).
2. Extract the ZIP.
3. Run `avl-basic.exe`.

All three desktop packages include the native interpreter, manuals, examples,
assets and license notices. You can run them without Rust or Cargo.

Linux x86-64 users can download `avl-basic-*-linux-x64.tar.gz` from the same
release page, extract it, and run `./avl-basic` from a terminal. The prebuilt
binary requires glibc 2.39 or later and `libasound.so.2`; graphics use X11 or
XWayland. See `README-FIRST.txt` in the package for details. On older Linux
distributions you can build from source.

For a Mac with Apple silicon, download `avl-basic-*-macos-arm64.zip` from
[GitHub Releases](https://github.com/dobleproblema/AVL-BASIC/releases/latest)
and double-click the ZIP in Finder to extract it. It contains the standalone
`avl-basic` interpreter and a launcher with the AVL BASIC icon. The
interpreter targets macOS 12.0 (Monterey) or later. It is signed ad hoc and distributed
without Apple notarization. macOS may ask you to approve the launcher and
interpreter separately. If a launch is blocked, verify the ZIP against the
release's `SHA256SUMS`, then choose **Open Anyway** under **System Settings →
Privacy & Security**. [Apple Support instructions](https://support.apple.com/en-us/102445)

## Sound and Music

Use `SOUND`, `ENV`, `ENT`, `RELEASE`, `SQ` and `ON SQ` for three-channel
Amstrad CPC-style music, or `AUDIO` to load and play WAV, MP3, Ogg Vorbis and
FLAC with independent playback channels, volume, stereo pan, playback rate
and fades. `BEEP` now plays a short synthesized tone.

`END` and normal program completion leave pending sound playing while the
interpreter returns to `Ready`. Press `Ctrl+C` at the prompt to stop all
pending notes and sample voices; with no pending audio it exits the interpreter.
Direct command-line execution waits for audio to finish before exiting,
with `Ctrl+C` available to cancel it.

Try the [Old-School Demo with original looping music](samples/g-old-school.bas),
the [CPC manual duet](samples/s-cpc-duet.bas), the
[playback controls example](samples/s-audio.bas), or
[Arkanoid with sound effects](samples/game-arkanoid.bas). The required audio
files are included in all three desktop packages.

## Quick Start

With the Windows package:

```bat
avl-basic.exe
avl-basic.exe samples\g-old-school.bas
```

On macOS, double-click `AVL BASIC.command` in Finder to open AVL BASIC
in Terminal with the extracted folder as its working directory. To start
directly from the command line on Linux or macOS, open a terminal in the
extracted folder and run either command below.

```bash
./avl-basic
./avl-basic samples/g-old-school.bas
```

If you run a program outside the current directory tree, for example
`./avl-basic ../demo/main.bas`, its directory becomes the virtual root for
that run. The program can load a nearby image with `BLOAD "image.png", A$`.
Programs under `samples/` keep the directory you started in as their root.

From BASIC immediate mode:

```basic
HELP RIGHT$
RUN "samples/g-old-school.bas"
```

`HELP topic` gives a compact syntax and parameter reminder. Its complete
catalog is compiled into the executable: the interpreter never needs the
source catalog, this README, the manuals, or the sample tree at runtime. The
175 sample programs and their visual gallery are optional companion material.

From the package root, enter `CD "samples"` in AVL BASIC. Use `CAT "3d-*.bas"`
for 3D examples or `CAT "game-*.bas"` for playable games.

The [Arkanoid tutorial folder](samples/tutorials/arkanoid/) contains four programs
that take you from moving a paddle to breaking bricks. Follow the guide in
[English](samples/tutorials/arkanoid/README.md) or
[español](samples/tutorials/arkanoid/README.es.md).

## Matrices and standalone programs

`MAT A=RND` fills every active cell with its own random value. Use
`RANDOMIZE` to repeat a sequence and `MAT A=MAP(INT,10*A)` to turn those
values into integers from 0 to 9. `MAP` also accepts unary numeric functions
such as `ABS`, `SIN`, and `LOG`. Large matrix products use multiple cores
while keeping the order of floating-point additions for each result.

On Windows x64, the immediate command `PACK` bundles a BASIC program, its
libraries, and selected assets into a standalone executable. See section 9.5
of the [English manual](MANUAL.txt) or [Spanish manual](MANUAL.es.txt).

## Build From Source

Requirements:

- Rust 1.99.0 (selected by `rust-toolchain.toml` on every platform)
- A native desktop environment for the graphics window
- macOS 12.0 or later and Apple command-line developer tools for macOS builds

Use rustup so the repository selects the same compiler on Windows, Linux/WSL
and macOS.
If this directory has an older local override, remove it with
`rustup override unset` and check the selected version with `rustc --version`.

Build the interpreter for development:

```bash
cargo build --release
```

Official Windows, Linux and macOS packages use profile-guided optimization
(PGO) with representative workloads for each platform.

Audio uses Kira and CPAL, with built-in decoding for WAV PCM, MP3, Ogg Vorbis,
and FLAC. On Linux, building also requires `pkg-config` and the ALSA development
package (`libasound2-dev` on Debian/Ubuntu); the executable requires
`libasound.so.2` at startup. No external player or codec pack is needed.
If an output device cannot be opened, audio commands retain their timing in
silence. `AVL_BASIC_AUDIO=off` starts with output disabled.
WSLg uses a small Rust adapter for its PulseAudio server, with bounded buffers
and a connection that can be interrupted. It uses the existing `pulseaudio`
protocol crate and needs no additional native library. Third-party notices
are collected in `LICENSES`. Audio output is released when playback finishes
or is cancelled; later playback retries it if necessary. An unresponsive
output is detected so CPC sound queues can continue silently.

The sound examples are `samples/s-melody.bas` (CPC-style envelopes),
`samples/s-queue.bas` (`ON SQ`), and `samples/s-audio.bas` (sample playback).

Run interactive mode:

```bash
cargo run --release
```

Run a bundled sample:

```bash
cargo run --release -- samples/g-old-school.bas
```

The compiled executable is created at:

- Windows: `target/release/avl-basic.exe`
- Linux/macOS: `target/release/avl-basic`

On Linux, the application icon is embedded in the executable and assigned to
the graphics window under X11. A standalone ELF executable still has the
generic executable icon in file managers, as is normal on Linux. To install
the compiled interpreter, standard `hicolor` application icons, and an AVL
BASIC launcher in your user desktop menu, run:

```bash
sh packaging/install_linux_desktop.sh
```

The script uses `target/release/avl-basic` by default. You may pass another
compiled executable as its first argument. It installs the binary under
`~/.local/bin`, and the samples and visual catalog under
`${XDG_DATA_HOME:-~/.local/share}/avl-basic`, without requiring root
permissions. The desktop launcher starts in that data directory so the
installed examples can be loaded by their normal paths. The launcher opens a
terminal because AVL BASIC remains a console-first interpreter.

## Why It Is Interesting

AVL BASIC aims to preserve the immediacy of classic home-computer BASIC while
adding a practical modern feature set:

- plain `.bas` files and an interactive immediate mode,
- a compact built-in `HELP topic` syntax and parameter reference,
- syntax-preserving program editing and listing, plus a separate full-screen debugger,
- scoped line labels (`100 Name:`) across line targets, event handlers, editing ranges, and named error handlers, with distinct highlighting,
- procedure-local and root `ON ERROR`/`RESUME` with uniform caller recovery,
- `IMPORT` for calling functions and subroutines from numbered BASIC libraries,
- `AFTER`/`EVERY`, `ON MOUSE`, procedures, functions, and matrices,
- graphics commands for plotting, shapes, axes, sprites, screenshots, and input,
- triangles with interpolated RGB and a depth buffer stored in a BASIC array,
- CPC-style sound queues and envelopes, plus modern audio playback controls,
- embedded bitmap fonts for reproducible graphics text,
- deterministic examples and regression tests for the native runtime,
- a visual gallery and categorized sample catalog on GitHub for discovering
  what is already included.

The interpreter is console-first and line-numbered by design. It is meant to
feel direct and teachable rather than like an IDE-centered dialect.

## Embedded Runtime Data

AVL BASIC embeds its own small and large bitmap fonts in the Rust binary. The
editable source is [`assets/fonts/avl-basic-fonts.txt`](assets/fonts/avl-basic-fonts.txt).
`build.rs` validates that source and generates the Rust glyph tables during the
build. It similarly validates [`src/language/catalog.tsv`](src/language/catalog.tsv)
and turns its language topics, contexts, highlighting classes, and error codes
into static Rust tables. Both catalogs are therefore part of the executable,
not runtime files.

## Documentation

Release packages include offline HTML manuals in English and Spanish. Open
`MANUAL.html` for English or `MANUAL.es.html` for Spanish, beside the executable.
The examples use AVL BASIC's syntax highlighting
on a black background and can be copied into the interpreter.

To try a complete program, start the interpreter in the extracted package
folder, enter `NEW` and `CD "/"`, paste the example, and enter `RUN`. Image and
audio examples use the included `samples/assets` directory. If you save a copied
example, save it in that same package folder so its relative asset paths still
resolve.

The TXT sources remain in the repository; end-user packages include only the
two HTML manuals. The HTML manuals work without a web server or an internet
connection.

- English manual source: [`MANUAL.txt`](https://github.com/dobleproblema/AVL-BASIC/blob/main/MANUAL.txt)
- Fuente del manual en español: [`MANUAL.es.txt`](https://github.com/dobleproblema/AVL-BASIC/blob/main/MANUAL.es.txt)
- Visual gallery and complete sample catalog: [`samples/README.md`](samples/README.md)
- License: MIT. See [`COPYING`](COPYING).

## Project Layout

- [`src/`](src/): interpreter, parser helpers, graphics, console, and window backend
- [`tests/`](tests/): Rust unit and integration tests
- [`samples/`](samples/): 175 BASIC programs and their browsable catalog
- [`samples/showcase/`](samples/showcase/): runtime captures of the examples
- [`samples/assets/`](samples/assets/): image and audio assets used by examples
- [`assets/fonts/`](assets/fonts/): editable embedded bitmap font source
- [`src/language/catalog.tsv`](src/language/catalog.tsv): declarative language and error catalog
- [`packaging/`](packaging/): release packaging scripts

## Release Packaging

Maintainer build and documentation tools are kept outside the checkout. Use
Python 3.11 or newer for packaging. Set
`AVL_BASIC_TOOLS_DIR` to the directory containing `build_pgo_release.py`,
`render_manuals.py` and `render_readme.py`; the packagers pass the current
checkout through `AVL_BASIC_REPO`. Install that directory's pinned `requirements-docs.txt`
dependency in the Python environment used for packaging. The packagers
regenerate the offline HTML from the current TXT manuals and Markdown README.

After validation, run `python packaging/package_windows_release.py` for Windows
or `python3 packaging/package_linux_release.py` on Linux/WSL. These packagers
build and verify PGO executables by default. `--skip-build` reuses an installed PGO
executable only with a valid local receipt matching its hash, version, target,
source and core profile. On macOS, run
`python3 packaging/package_macos_release.py --binary PATH` with the validated
Apple silicon release executable. Receipts and training profiles remain local
build output. All three packages include the HTML manuals, complete sample tree
and license notices. The Linux tar archive preserves executable permissions and
records the minimum glibc version. The macOS ZIP preserves executable
permissions and the launcher's Finder icon, and records the executable's
deployment target.

Unpacked staging directories and raw executables are local build output.
Versioned Windows ZIPs are retained in Git as in earlier releases; downloadable
Windows, Linux and macOS packages are published in GitHub Releases.

## License

AVL BASIC is free software released under the MIT License. See [`COPYING`](COPYING).

The licenses and copyright notices for third-party dependencies are collected
in [`LICENSES`](LICENSES), included in all three
desktop packages alongside [`COPYING`](COPYING).
