# BobsVI

BobsVI is a Direct3D 12 runtime (`d3d12/`, `bobsvi-runtime.exe`) and its launcher (`bobsvi.exe`), set up for one PC.
It is derived from Leonida (ProjectLeonida/mandy, GPL-3.0-or-later) and the forks credited in README.md, and has been
named BobsVI since 2026-12-03 (below). What is its own:

- `BobsVI.bat` at the repository's root: builds and opens `bobsvi.exe` (`d3d12/apps/bobsvi`), the launcher.
  `Launcher.bat` opens the same program without the profile below (`BOBSVI_PLAIN=1`).
- `profiles/bobsvi.txt`: `BOBSVI_NAME=value` lines that every BobsVI start applies (`bobsvi play --settings-file`).
  They win over the F1 menu's saved values; delete a line to go back to the runtime's default.

## Named BobsVI (2026-12-03)

The code was already all Rust (the runtime, 358 sources, plus one HLSL program for the card, `indirect/amplify.hlsl`,
and the Lua of the example mods), so nothing was rewritten: what carried the name Leonida carries BobsVI's now.

| Was | Is |
|---|---|
| `leonida.exe` (`apps/leonida`), `leonida_sm.exe` | `bobsvi-runtime.exe` (`apps/bobsvi-runtime`), `bobsvi_sm.exe` |
| crates `leonida-core`, `-gpu`, `-shader`, ... | `bobsvi-core`, `bobsvi-gpu`, `bobsvi-shader`, ... |
| settings `LEONIDA_*`, thread names `leonida-*` | `BOBSVI_*`, `bobsvi-*` |
| `%LOCALAPPDATA%\Leonida`, `%APPDATA%\Leonida`, `d3d12\leonida-settings.txt` | `...\BobsVI`, `d3d12\bobsvi-settings.txt` |
| the Lua table `leonida` | `bobsvi` |
| `Launcher.bat`'s `LEONIDA_BRAND=leonida` | `BOBSVI_PLAIN=1` |

What was there before keeps working: `LEONIDA_X` (like `VICTORY_X` already) stands for `BOBSVI_X` where that is not
set, the newer older name first (`apps/bobsvi-runtime/src/names.rs`), and the start's settings line says which older
name a setting came from; the Lua table is also there as `leonida`; the launcher moves the older folders and the F1
menu's file once, renamed in place so the 2.9 GB of caches are not copied (`apps/bobsvi/src/older.rs`; the runtime's
`bobsvi-core` config does the same for its folder when started on its own). Kept as they were: the credit to
Leonida, ProjectLeonida/mandy and the other forks, links to their repositories and issues, the commits named in
comments, `docs/history/`, and three values that are data rather than names (the glyph movies' `LEONIDA1`,
`LEONIDA2` and `LEONIDAF` markers, the stand-in pad's id `leonida`, and the DXIL identifier string `leonida`, which
would change every translated shader). The translator's own sources changed, so the shader cache is made again once.

What that once costs, on this PC (2026-12-03, `play` build, Series S with FSR 3 frame generation): the shaders took
128 s, the 3,714 pipelines earlier runs drew with 1,019 s, and the pipeline library step 608 s, where it kept only
1,614 of them (the other 2,100 were made but not stored; nothing in Windows' logs says why). In the world some 2,000
pipelines were then compiled while the game ran: a black or grey picture at 1 to 2 fps for minutes. The next start
put those 2,100 in the library in 19 s (the launcher tries again any that were made and not kept), reached the
world, had no pipeline left to make about a minute and a half later, and ran at 47 to 63 ms a frame as before the
name changed. Also new once: the NVIDIA driver keeps its shader cache per program, and `bobsvi-runtime.exe` is a new
program to it.

## Built for you: the release ZIP (2026-12-03)

`.github/workflows/release.yml` runs on a `v*` tag (or by hand with a tag name) on GitHub's Windows runner: it builds
the launcher (`cargo build --release -p bobsvi`) and the runtime the way the Tools page does (`bobsvi build --profile
play --no-dlss`, generic x86-64), puts them beside the repository's files at that commit (`git archive`, so the `.bat`
files keep their CRLF lines) with a `PREBUILT.txt` note, and uploads `BobsVI-<tag>-windows-x64.zip` to the release
with the run's own token. Nobody needs Rust or Visual Studio to play it:

- `BobsVI.bat` opens `bobsvi.exe` as it is where `PREBUILT.txt` is (no cargo is looked for, nothing is rebuilt);
  deleting the note makes it build from the source again.
- `bobsvi setup` (`crates/bobsvi-setup`, `prebuilt`) reports the build tools as not needed and the runtime as
  downloaded, and says why DLSS is not in it.
- PLAY takes the play build once it is there (`launcher::brand_build`), so the ZIP's runtime is the one started.

Without DLSS because NVIDIA's `nvsdk_ngx` library is linked into the runtime and a GPL program cannot be handed out
with it inside; Microsoft's `D3D12Core.dll` is not in it either (`Get-D3D12.cmd` fetches it, Windows 10 only). Checked
on this PC with a package made the same way from the working tree and no cargo on the PATH: `setup --check-only`
reported exactly that, and `play --dry-run --build play` found the ZIP's runtime and printed the start's `BOBSVI_*`
lines, the picture stretched instead of DLSS.

## Everything on the way to playing is Rust (2026-12-03)

What the player runs was Python and PowerShell around the Rust runtime. It is Rust now, and the `.bat` and `.cmd` files
only build and open `bobsvi.exe`:

| Was | Is | Checked against the old one |
|---|---|---|
| `tools\leonida_launcher.py` (the window) | `bobsvi` with no arguments (`d3d12/apps/bobsvi`, Win32) | every page opened; the Saves page is not carried over |
| `scripts\play-d3d12.ps1`, `d3d12\scripts\play-nvidia.ps1` | `bobsvi play` | `--dry-run` against `-DryRun` in 21 cases: the same `BOBSVI_*` lines in every one, but the F1 menu's restart (`BOBSVI_MENU_PLAY` is `bobsvi.exe`, `BOBSVI_MENU_ARGS` its arguments split by U+001F; `host/menu.rs` starts an `.exe` directly) |
| `d3d12\scripts\build-nvidia.ps1` | `bobsvi build` | the same cargo command for diag, play, pgo and release |
| `scripts\setup-pc.ps1`, `get-nvidia-sdks.ps1`, `get-d3d12.ps1` | `bobsvi setup`, `get-dlss`, `get-d3d12` (`d3d12/crates/bobsvi-setup`) | the check's report identical in 7 cases; the same download addresses |
| `tools\prompt_glyph_movies.py`, `ps_`, `pc_`, `live_prompt_glyphs.py`, `abc_file.py` | `bobsvi glyphs` (`d3d12/crates/bobsvi-glyphs`) | the three movies byte for byte the same as Python's, on this game |

The rest of the upstream repository that no part of playing used (the C++ recompiled runtime, the shader and asset
build in Python, the research tools and their tests, the Linux and AMD start scripts) is left out; it is all in
ProjectLeonida/mandy.

In the game (2026-12-03 00:51, the `play` build): `bobsvi play --build play --series-s --fsr-frame-gen` built the
three glyph movies, precompiled the shaders, started the title and reached the world on the usual save; 7 minutes
there, no device loss, no panic in the log.

## Unpacking textures twice as fast (2026-12-03)

The textures the title streams in come packed in BCPack (`bobsvi-formats/src/bcpack.rs`): 12 or 16 rANS lanes that
take input bytes in a fixed order, at most 8 a round, then a stage that rebuilds each block from back references.
The timeline put unpacking on the frame's chain while new places stream in (13.7 ms a frame at 340 s into the world,
run of 2026-12-02 23:43). The lanes are now stepped eight at a time with AVX2 (`bcpack/vector.rs`): a lane's step
depends only on its own state, so while every lane is inside a payload the round is vectors, the bucket of a slot is
one gathered window entry, and the bytes are handed out by masks (`pdep`); headers and the stream's end go lane by
lane as before. 985 streams the game asked for (`BOBSVI_BCPACK_DUMP`, 97.4 MB unpacked, kept on this PC only), one
thread: 4,470 ms before, 2,225 ms after (22 to 44 MB/s; BC7 20 to 34, BC1 36 to 51); the lanes 3,357 to 1,272 ms a
pass. Every stream's output is byte for byte the same (FNV digests of all 985), and a test decodes valid streams and
noise both ways on every layout, with the format's own tables and synthetic ones
(`vector_lanes_match_one_lane_at_a_time`). Tried and dropped on the way: a branch-light lane step (7.7 s against 6.9),
the same with masks (10.0 s), and windows of 64 or 128 slots instead of 256 (no difference beyond noise).

In the game, the same settings and timeline windows as the run before (Series S, FSR 3 frame generation, DRED light;
one run each, so a direction more than a figure): unpacking at 340 s into the world fell from 13.7 to 5.9 ms a frame,
and the frame-time median of the first five minutes from 64.3 to 59.2 ms (15.6 to 16.9 fps; per minute 54.5, 80.1,
59.6, 72.6, 61.3 before, 46.0, 75.3, 59.8, 65.4, 55.9 after). Minutes six and seven held 54.4 and 54.3 ms.

## Fewer hitches while new places stream in (2026-12-03)

The line that sends the frames waits, at each frame's first submission, for the list made ahead of the frame, and
its textures' half (the textures shaders pick by an index they compute) begins only about 1.5 ms earlier, at the
present before. So the line waited for nearly all of that pass, and while a new place streams in the pass took 46 to
159 ms: textures the driver creates (a quarter of its samples), whole textures read to see whether they changed (a
fifth), the looks after an upload. The timeline at 340 s into the world: the line waited 569 ms over ten frames, the
card idle meanwhile. Now the pass stops after the slot it is at once the line has waited 6 ms for it
(`BOBSVI_AHEAD_TEXTURES_WAIT_MS`, 0: no limit; 24 ms while a backlog of a thousand slots or more drains), and the
slots left are the next frame's (`draw.rs`, `cut_for_line`). In a steady frame the pass takes about 5 ms, under the
limit.

Measured with the limit switched every 10 s (`BOBSVI_AB=10,BOBSVI_AHEAD_TEXTURES_WAIT_MS`, 10 minutes in the world,
62 turns): the median frame the same (49.2 ms on and off, -0.1 ms over 31 pairs), but in the turns with the limit 65
frames over 100 ms against 107, the longest 307 ms against 813, and the line stood 4.2 ms a frame for the list ahead
against 7.0 (its worst second 32 ms against 201). The textures uploaded in 7 minutes: 144,108 with it, 143,633 without;
no backlog left (48 slots due at the end). Not a faster frame: fewer hitches.

That run, without a timeline or sampling, held 48.5 to 49 ms a frame from its fourth minute (20.3 fps rendered over
10 minutes, about 40 shown): the runs with `BOBSVI_TIMELINE` armed or a thread sampled were 5 to 6 ms slower, so they
are no measure of the frame itself.

## Frame generation's presenter no longer spins (2026-12-03)

FidelityFX's swap chain for FSR 3 frame generation shows the frames from a thread of its own ("AMD FSR Presenter
Thread"). By default that thread spins: it waits for a frame's time and for the card's fences by looping on the
clock and on the fence's value, so it held one logical processor at 100% all the time (63.5 ms of a 60 ms frame in the
timeline at 340 s), beside the title's threads and ours. FidelityFX has a setting for it, the frame pacing tuning
(`ffxConfigureDescFrameGenerationSwapChainKeyValueDX12`, key 2): sleep through the pacing wait but for its last two
timer periods (the runtime sets the timer to 1 ms), and wait for fences on an event. Its header is not in this
repository, so the type (0x30008), the key and the structure's layout were read from the handler in the DLL that is
loaded (`amd_fidelityfx_framegeneration_dx12.dll` 4.0.2: offsets 0, 4, 8, 12, 16), and a test checks ours against
them (`fsr.rs`, `PacingTuning`). `BOBSVI_FSR_PRESENTER_SLEEPS=1` turns it on; the BobsVI profile sets it.

Measured switched every 10 s (`BOBSVI_AB=10,BOBSVI_FSR_PRESENTER_SLEEPS`, 10 minutes in the world on the usual
save, no input): the presenter thread at 10 to 20% of a processor in the turns with it, 70 to 100% in the others
(sampled every 2 s). In the 25 pairs of turns once the place had loaded: the frame's median -0.70 ms (20 of 25
lower), p90 -1.0 ms (21 of 25 lower), the card idle 0.85 ms a frame less (23 of 25). The submitting thread's work did
not change (it has a core of its own): what the spinning thread slowed were the threads around it. Small, but in
the same direction almost every time; the frame held about 48.5 ms with it.

## The submitting thread spares itself work that gives the same result (2026-12-03)

Sampled every 2 ms for four minutes in the world (`BOBSVI_PROFILE_ONLY=bobsvi-submit`, run of 03:45), two things
on the thread that prepares submissions, this PC's wall, did nothing useful:

- After each of the frame's thousands of buffer copies done on the CPU, every copy kept in the card's memory was
  made strong and let go again (`carded_copies`) to find the few that hold the copied bytes: 2.0% of the thread,
  about 1 ms a frame. The list of those copies now keeps the title memory each holds, and only those over the bytes
  are looked at (`shadow.rs`, `Carded`, `carded_over`).
- The list of changed ranges of each copy in the card's memory was taken whole at each submission and grew from
  nothing again, while the title's bytes under the flights' writes pushed some 65,000 runs into those lists a frame:
  0.9% of the thread in growing them. The ranges are now copied out and the list keeps its room (up to 1 MiB of
  ranges a copy; `Shadow::card_take`).

Both give the same ranges and copies as before (tests in `shadow.rs`, `card_queue_tests`). `BOBSVI_LEAN_SUBMIT=0`
goes back to the old way. Switched every 10 s (`BOBSVI_AB=10,BOBSVI_LEAN_SUBMIT`, 10 minutes in the world on the
usual save, run of 04:19), in the 17 pairs of steady turns: the submitting thread's work -1.40 ms a frame by the
median (17 of 17 lower), the frame -0.20 ms by the median (11 of 17 lower, mean -0.17 +-0.08), p90 -0.30 (13 of 17).
The frame moves less than the thread because the card is busy about as long (38 to 40 ms of the 49).

## The PC

Intel Xeon E5-2650 v3 (10 cores, 20 threads, 2.3 GHz, AVX2), GeForce RTX 3080 10 GB in a PCIe x8 slot without
resizable BAR, 32 GB of RAM in dual channel (two modules at 2133 MHz), a page file of 16 GB that Windows may grow
to 32 GB, Windows 10 (build 19045).

The game is the processor's on this PC, not the card's: in a 35-minute session the runtime kept 13 to 17.5 of the
20 threads busy; the thread that hands frames to the card waited 0.0 ms for it, and the card was 4 to 66% busy.
Fewer pixels or a faster card do not make the frame shorter here.

Which threads (run 3, standing after the cutscene, 47 ms frames; each thread's processor time over 5 s, its name
from Windows and its affinity mask):

| Threads | Busy | Where they may run |
|---|---|---|
| `bobsvi-list-0` to `-5` (translate the title's command lists) | 88 to 95% each | any of the 20 |
| `bobsvi-submit` | 80% | any |
| the title's busiest thread | 62% | logical processors 0-13 (the title's own masks: 7 cores, as on the console) |
| the title's other threads | 10 to 24% each | 0-7, 8-12 or 0-13 |
| 13 helpers (`wide`, `ahead`, `relay`, `reaper`, ...) | 5 to 27% each | any |

The list threads are the busiest: about 28,000 list calls a frame translated in 240 to 265 ms of processor time (the
log's "list calls translated by threads of ours per frame"), 9 to 10 us a call, over six threads in a 47 to 60 ms
frame. They wait on a condition variable when there is no work (`list/thin.rs`), so the 90% is work. But they are not
what the frame waits for: ten threads instead of six did not help (test 1), and the turbo build (below) did the same
work with 11% less processor time and the frame stayed the same length (tests 4 and 5).

What the frame waits for (`BOBSVI_TIMELINE=300+340,10,...`: ten frames 300 and 340 s into the world, every thread,
with the chain each present came out of; 72 ms frames with the timeline's own cost, 53 ms without): no one thing.
Along that chain, per frame, the title's own code on its busiest thread came to 20 to 30 ms, `bobsvi-submit` to 18 ms
(the lists' steps 3 to 8, `GetWriteWatch` 2, `ExecuteCommandLists` 1 to 2, copies in the card's memory 2 to 3), the
card 3 to 5 ms, and the title's threads woken but not running yet 1.7 to 2.2 ms (7 ms at once in one frame). All
threads together ran 1,030 to 1,150 ms of processor time a frame, 14 to 16 of the 20 logical processors at all times
(the title 390 to 400 ms, the runtime 560 to 700): with two threads on most cores, each runs slower. The title's
threads that waited when woken were those with narrow masks (`SetThreadGroupAffinity`: 0-13, 0-7 or 8-12, the
console's seven cores), where our threads run as well, while on average 4 to 6 of the 20 were free.

`bobsvi-submit` itself, sampled every 5 ms for 80 s (`BOBSVI_PROFILE`, symbols from `bobsvi-runtime.pdb` with Windows'
dbghelp): busy 91% of the time; 12% in the kernel's `GetWriteWatch` (`watch::kernel_written`: which title memory
the title wrote), 16% in NVIDIA's driver (`ExecuteCommandLists` and the lists before it), 6% waiting for the `wide`
helpers that share its refreshes and 5% for the thread ahead of the frame. Most of that is not the runtime's own
code, so a better compiled runtime (the turbo build) does not shorten it.

Letting the title's threads run on every processor (`BOBSVI_TITLE_CORES=all`, new: the masks the title gives
through `SetThreadGroupAffinity` become all 20) did not shorten the frame either: 44 turns of 6 s each way in one
run (test 6), on minus off -0.4 ms (+-4.9), and the same 54.5 ms both ways once the scene had settled. The
processor ran at 113% of its 2.3 GHz (2.6 GHz, every core busy) in Windows' "High performance" plan. The frame is
the whole processor's: what makes it shorter here is less work in all threads, or a processor that does more of it
(higher clock), not a better place for one thread.

Less work, then. The same profile on the list threads: 18% waiting for lists, and 1.7 to 1.9% of each in Windows'
`getenv`, called for every shader view the title makes (`descriptor::host::note_volume_view` read
`BOBSVI_VOLUME_VIEWS` each time, behind the process's environment lock that the six threads share). It is read once
now. Test 7 ran that build: once the scene had settled, 51.7 to 52.3 ms a frame in its turns with the old settings,
against 54.0 to 55.0 in test 6 and about 53 in tests 4 and 5; in the direction of the change, but no larger than the
difference between runs, so not proven by itself. The rest of the list threads' time is the translation itself
(binding a draw's state 52%, its descriptor tables 13%) and NVIDIA's driver (15%).

The title's writes to memory the card reads cost it too: per frame, about 810 first writes to blocks the runtime
had made read-only took a fault each (8.8 ms of the title's threads), `VirtualProtect` took 4.2 ms and
`GetWriteWatch` 8.5 ms in 245 calls (the A/B counters of test 6). Letting a block the title writes again soon rest
longer before it is made read-only (`BOBSVI_GUARD_HOT=200`, renderer port 6, off by default and never measured
here) did not lower the faults (850 against 867 a frame) and made the refreshes 1.2 ms longer: the frame +0.9 ms
(+-26, 29 of 39 pairs of turns slower, test 7).

The title's AMD-only `extrq`/`insertq` instructions (SSE4a, which Intel processors lack) raised an exception each
time and were emulated (`console_insn.rs`): about 1,450 a second in run 3, nearly all at one place. Now the first
fault at a place with the immediate form puts plain x86-64 code there (a jump to a stub that does the same with
`movq`, shifts and `or`, flags and registers kept; `BOBSVI_PATCH_SSE4A=0` turns it off). In the training run below,
14 places were replaced and the log's "console CPU instructions that fault, a second" showed 0 for them.

## What was measured (2026-12-02)

| Start | What happened |
|---|---|
| The launcher opened as administrator, Series S, DLSS ultra, FSR 3 frame generation | No pipelines were made before the start (a first start), so the world compiled them while it ran: 0 fps, 5.2 s a frame, the process at 29 GB of the 32 and 0.6 GB free, "Not Responding". NVIDIA's driver keeps an elevated program's shader cache in another folder (`play-nvidia.ps1` asks for a normal window). |
| Normal window, same settings | 1,981 pipelines made before the start in 589 s (13 processes; median 1.2 s each, p90 13.9 s, longest 53 s), then the menu at 60 fps and 11.5 GB. Entering the world: an integer division by zero (0xc0000094) in the title's code right after the upscale dispatch, which ran at 640x360; the title had logged "Shipping FSR4 configuration mismatch: maxRenderSize must be 1280x720 ... received 640x360" at the start. |
| Normal window, Series S at its own 720p (DLSS mode Default), FSR 3 | Into the world. The first minutes in a new place: 2.6 to 10 s a frame, 42.7 of 43.0 s of a frame's recording (all threads) spent waiting for pipelines made for the first time (`BOBSVI_PIPELINE_WAIT_MS` 10000 from the launcher). Between those waits, 72 to 115 ms a frame: 9 to 14 fps rendered, 17 to 28 shown with FSR 3. The process at 21 GB private, 26 GB in memory, 2.4 GB of the PC's RAM free, 9 GB left to commit. |
| `BobsVI.bat`, the same settings and the profile (`BOBSVI_PIPELINE_WAIT_MS=1000`) | The 121 pipelines the start above made in the world were made before this one (84 s). Menu at 60 fps and 12.6 GB. 5.5 minutes in the world (the prison at the story's start, new places walked into): 16 fps rendered (median; 11 at the quarter, 19 at best), 31 shown with FSR 3; under 5 fps in 15% of the time, in three stretches (30 s on entering, then 10 and 10 s while a new room's pipelines were made, at about 1.1 s a frame) instead of minutes of 2.6 to 10 s frames. The process at 23.5 GB private at most, 2.2 GB of the PC's RAM free at least (Opera and Discord open), 40 of the 48 GB committed. |
| Test 1: the `diag` build standing in the story's arrest cutscene (the save's start), with four thread switches turned on and off in turns of 4 s (`BOBSVI_AB`, 10 list threads with 4 parked by turns) | 5 minutes in the world: 64.3 ms a frame (15.6 fps) by the median of 57 windows; by minute 68.7, 64.8, 63.5, 47.6 and 73.8 ms. No switch moved the frame beyond its noise (below). The card was lost (0x887A0005) 5 min 9 s after the world appeared. |
| Test 2: the `play` build (below), the profile, the same cutscene, no input | 60.0 ms a frame (16.7 fps), about 7% faster; by minute 62.4, 60.0, 56.6, 48.0 and 82.5 ms (the last minute was making new pipelines). The card was lost 5 min 12 s in, at the same moment of the cutscene as test 1. |
| Run 3: `play`, the profile plus `BOBSVI_D3D12_DRED=light` | Past 7 min 22 s in the world without losing the card, with the same frame times as test 2 in the first 4 minutes. The thread map above is from this run. |
| Training run: the `pgo` build (below), the profile | The opening credits, then a few minutes walking in the prison: 11 to 14 fps rendered (the instrumented build is slower by design), no lost card. The title asked for the Rockstar terms again and started from the credits: its saves had not been read (below). |
| Tests 4 and 5: `turbo`, then `play`, the profile, the same saves put back before each, Enter from a file (`BOBSVI_KEYS_FILE`) and the same frame captures (`BOBSVI_CAPTURE`) in both, the arrest cutscene with no input | By minute (1 to 5 after the world appeared): turbo 61.8, 56.0, 60.9, 53.2, 52.8 ms; play 63.2, 57.3, 60.6, 53.2, 53.1 ms. The same frame. The list threads: turbo 237 ms of processor time a frame (8.99 us a call), play 266 ms (10.06 us). No lost card in either, both past 6 minutes (`BOBSVI_D3D12_DRED=light`). |
| Timeline: `play`, the same saves and cutscene, `BOBSVI_TIMELINE` at 300 and 340 s and `BOBSVI_PROFILE` on our own threads only | The chain each present came out of, and where `bobsvi-submit` spends its time (above). |
| Test 6: `play` with `BOBSVI_TITLE_CORES` switched every 6 s (`BOBSVI_AB=6,BOBSVI_TITLE_CORES`), the same saves and cutscene | By minute: 47.0, 65.8, 58.1, 62.7, 55.7, then 54.0 to 55.0 ms up to minute 9 (54.8 ms over the run, 18.2 fps rendered). The switch: -0.4 ms (+-4.9) over 44 pairs of turns, not beyond its noise. Past 9 minutes without losing the card; 17 `extrq`/`insertq` places replaced, 0 faults a second; the title saved its profile (`v7`) and the new code removed `v6`. |
| Test 7: `play` with the shader-view switch read once (above), `BOBSVI_GUARD_HOT=200` switched every 6 s, the same saves and cutscene | By minute: 44.9, 61.7, 56.4, 58.2, 53.2, 52.3, 52.3, 52.0 ms (53.0 ms over the run, 18.9 fps rendered). `BOBSVI_GUARD_HOT`: +0.9 ms, not taken. No lost card; the profile saved and the old version removed again. |
| A/B runs (20:08, 20:16, 20:32): `play`, the same saves and cutscene, switches by turns of 6 s, Enter at the account screen from `BOBSVI_KEYS_FILE` | 20:08: `BOBSVI_SUBMIT_SENDER`, taken. 20:16: `BOBSVI_ASK_GAP_KB` at 1 GiB, stopped early (the askings 49-61 ms a frame). 20:32, a new build with `BOBSVI_SUBMIT_CORE` and the frame-generation fix, four switches together (148 turns, 134 in the world): the core and the 256 KiB gap taken, the fix kept on, `BOBSVI_SUBMIT_FRAMES=2` not. The frame 51.9 ms by the median of the run's frame lines (19.3 fps rendered, about 38 shown), 49.8-50.9 ms in the turns with the core and the gap, 52.8 with none of the four. No lost card in any. (The settings, below.) |
| Profile and A/B (23:14, 23:28): `play` with everything above, the same saves and cutscene | 23:14, `BOBSVI_PROFILE` on our threads only, two windows of 90 s: `bobsvi-submit` now ran 45 of the 90 s. 28% of its samples waited for work in the line (what it stands at is the title's and the list threads' now), 12% in `GetWriteWatch`, 16% in the refreshes in front, 9% held by the present's pacing (`BOBSVI_PRESENT_SMOOTH`, a sleep before the host's present), 8% waiting for the list ahead of the frame, which `bobsvi-ahead` records in about 8 ms a frame (the buffer views' pass; the textures' half beside it takes 0.4). 23:28, both switched by turns of 6 s (120 turns in the world): `BOBSVI_PRESENT_SMOOTH` off did not shorten the frame (-0.4 ms by the median of 59 pairs, 31 lower) and the presents' jitter rose by 2.8 ms (51 of 59): it stays on; its sleep falls where the thread would wait anyway. `BOBSVI_PASSES_AHEAD` off: +0.6 ms, not taken. (Three ports to Rust were being compiled beside this run: 58-61 ms frames against 52.) |
| Texture runs (18:05, 18:18): `play`, the profile plus `BOBSVI_NULL_SAMPLER_LINEAR=1` and the render-target reserve's switches, borderless full screen, the same saves, no input | 18:05 with `SETTLE_MS` alone: the reserve was never given up. 18:18 with the reserve at 1,536 MB: given up 14 s into the world, 1.3 GB more textures on the card, 54.1 ms a frame by the median (56.1 at 18:05). No lost card in either (the settings, above). |

Saves: from 11:36 on, every read of the player's profile and every save of the story failed in the log with
"game save ... os error 32". When a save replaces a version, the runtime removes the old one; on this PC Windows
let `remove_dir_all` delete the files and then refused the emptied folder (os error 32, though no process held
it; a plain `rmdir` took it at once), and the next read failed on that leftover. The title then asked for the
terms again and could not save ("Não foi possível salvar"). Fixed in `xgamesave.rs`: a refused removal falls
back to plain deletes, and a leftover old version no longer fails a read or a save (a warning says it stays). In
tests 4 and 5 the title saved the profile once in each: the old code (play as it was) left the emptied `v6` behind,
the new one (turbo) removed it.
The saves as they were are kept in `%LOCALAPPDATA%\BobsVI\d3d12\data\7952987A\saves-backup-1202`.

## The settings it uses, and why

- Series S, DLSS mode Default: the title renders its own 1280x720 and DLSS makes the 1920x1080 output. Lower modes
  render less than that (ultra: 640x360), which the title's upscaler configuration refuses, and the start above
  ended there. On this CPU the frame is the processor's, so fewer pixels do not make it faster.
- FSR 3 frame generation (the RTX 3080 has no DLSS frame generation): twice the frames shown.
- `BOBSVI_PIPELINE_WAIT_MS=1000` (profile): a frame waits 1 s at most for pipelines still being made, not 10; an
  object whose pipeline is not ready shows up a moment later. Passes over the whole screen still wait up to 10 s.
  While a new place's pipelines are made, frames take about 1.1 s (the budget is the frame's); a lower value (the
  runtime's own default is 500, the F1 menu has 0 = skip) moves faster through those seconds with more objects
  missing for a moment. Not measured yet.
- `BOBSVI_COMMIT_FLOOR=1` (profile): host copies of textures not used for 2.5 s are let go while Windows has less
  than 4 GB left to commit; above that it does nothing.
- `BOBSVI_D3D12_DRED=light` (profile): the card was lost (0x887A0005, no driver reset in Windows' event log) 5 min
  9 s and 5 min 12 s into the arrest cutscene in tests 1 and 2; with this switch, run 3 and tests 4 and 5 went past
  it with the same frame times. Three runs of three, so a workaround that held, not a cause found.
- The `play` build: the same runtime built with thin LTO and one code generation unit per crate (Cargo.toml's
  `play` profile), into `d3d12\target\play`. About 7% shorter frames than `diag` (tests 1 and 2). BobsVI starts it
  once it is built and falls back to `diag` otherwise; build it once with the launcher's Tools page ("Build the
  faster runtime") or `d3d12\scripts\build-nvidia.ps1 -Profile play` (several minutes). Its first start makes its own
  driver cache before the game opens (`warm.rs` marks each build folder apart), about 3,400 pipelines in 5 s.
- Not the turbo build. It is the play build compiled for this processor (`-Ctarget-cpu=native`), without the
  diagnostics build's counting allocator (feature `lean-alloc`) and from a record of which code ran in a start of an
  instrumented build (profile-guided optimization): `d3d12\scripts\build-nvidia.ps1 -Profile pgo` (8 minutes), one
  start with `scripts\play-d3d12.ps1 ... -Build pgo` (the record goes to `d3d12\target\pgo-data` every 30 s), then
  `build-nvidia.ps1 -Profile turbo` (25 minutes; `llvm-tools` from rustup). Its list threads need 11% less
  processor time, but the frame was not shorter (tests 4 and 5), so the launcher never picks it; start it by hand
  with `-Build turbo`. Rebuild it after any change to the runtime: it is not rebuilt with play.
- `BOBSVI_CARD_ROOM_FOR_TARGETS_MB=1536` with `BOBSVI_CARD_ROOM_FOR_TARGETS_SETTLE_MS=20000` (profile): the
  textures that never loaded. The runtime keeps 3,072 MB of the card for render targets. Series S renders
  1280x720 and its world's targets level off at 1.1-1.4 GB (234-266 MB before the world), so the rest stood empty
  while textures waited. SETTLE_MS alone (run of 18:05) did nothing: it gives the reserve up only once the targets
  hold half of it, and they never reached 1,536 MB. With the reserve at 1,536 MB (run of 18:18) it was given up 14 s
  into the world, taken back each time a scene's targets grew by 64 MB, and given up again 20 s later. Same scene
  (the save's boat ride), about 8 minutes into the world:

  | | reserve 3,072 MB (18:05) | 1,536 MB, settles (18:18) |
  |---|---|---|
  | the game's textures with a copy on the card | 35,349, 2,601 MB | 55,861, 3,924 MB |
  | the card in use (budget 9,285, texture line 80%: 7,428) | 6,158 MB | 7,414 MB |
  | the game's textures still without a copy | 1,766 (3.9 GB) | 1,770 (3.8 GB) |
  | frame, median of the 5 s samples in the world | 56.1 ms | 54.1 ms |

  The textures now fill the card to the 80% line that FSR frame generation leaves (`BOBSVI_TEXTURE_ROOM_PERCENT`,
  the launcher's share whenever frame generation is on). About 1,770 still wait, so passes still make none for lack
  of room. The shore in the 18:18 capture is green and textured. The black banks of the 17:55 capture were another
  stretch of the ride, so the two pictures are not the same view. Not raised past 80%: the rest is the card's
  margin for what is made without a room test.
- `BOBSVI_NULL_SAMPLER_LINEAR=1` (profile): a sampler slot the game never described reads through a linear stand-in
  instead of a point one, which makes stair-steps and colour bands. No harm seen in the two runs that had it; how
  often such a slot is read is not counted, so what it fixes is not measured.
- `BOBSVI_FULLSCREEN=1` in the F1 menu's file (`d3d12\bobsvi-settings.txt`), not the profile, so that F1
  (FULLSCREEN (NO BORDER)) can still change it: the window borderless over the 1920x1080 screen from the start;
  Alt+Enter switches while it runs.
- The title's own UI resolution (2560x1440 in its `settings.xml`) is left alone: the HUD and minimap came out at
  the right size in the 1920x1080 picture. `BOBSVI_OUTPUT` would write it, but it also patches the title's
  largest output mode (experimental in the loader's `hooks.rs`).
- Keyboard and mouse are built in, laid out as in GTA V on PC (table in `d3d12/README.md`, "Keyboard and mouse"):
  click the window once to give it the mouse, Esc frees it.
- `BOBSVI_SUBMIT_SENDER=1` (profile): the finished lists go to the driver (`ExecuteCommandLists`, 5-6 ms a frame
  in the city) from a thread of their own (`bobsvi-send`) while `bobsvi-submit`, the frame's wall, prepares the
  next submission. A/B in turns of 6 s, the same saves and cutscene (run of 20:08, 27 pairs of turns in the world):
  the submitting thread's work per 1,000 draws -0.59 ms by the median (mean -2.33, standard error 0.88, 21 of 27
  lower) and the frame's median per 1,000 draws -0.47 (20 of 27 lower). The scene's draws moved from 1,250 to 4,200
  a frame between turns, so the times are compared per draw; at 4,000 draws it is about 2 ms a frame. The sender
  worked 6.2 ms a frame in the city and waited 0.3.
- `BOBSVI_SUBMIT_CORE=1` (profile; new, `crates/bobsvi-gpu/src/cores.rs`): `bobsvi-submit` gets a physical core of
  its own. The last core's two logical processors (18 and 19) are taken out of the process's default CPU sets and
  the submitting thread is given the first; the title's threads keep their own masks (logical processors 0-13).
  Before, nothing chose where it ran on this processor, whose cores are all alike, and the other half of its core
  was mostly busy with list translation, helpers and landing. A/B in turns of 6 s with three other switches (run of
  20:32, 66 pairs in the world): the submitting thread's work -3.27 ms a frame by the median (mean -4.13, standard
  error 0.78, 57 of 66 lower), the frame -1.18 ms (mean -2.24 +-0.98, 47 of 66 lower).
- `BOBSVI_ASK_GAP_KB=256` (profile): the write watch is asked about a submission's ranges together when they lie
  closer than 256 KiB, not 8 MiB (the default). What an asking costs here is the pages it finds written and resets
  (about 4 us each), the title's own pages between the ranges among them, not the call. At 1 GiB (run of 20:16) the
  askings fell from 220 to 60 a frame but found 11,400 to 13,200 written pages instead of 1,100 to 1,500 and took
  49 to 61 ms a frame instead of 7 to 9.5. At 256 KiB (run of 20:32, 66 pairs): 393 calls a frame instead of 249,
  678 fewer pages found, the askings -1.30 ms a frame (63 of 66 lower), the submitting thread's work -0.78 ms by
  the median (46 of 66 lower), the frame -0.45 ms (44 of 66 lower).
- FSR 3 frame generation no longer turns itself off every few frames (new, on by default,
  `BOBSVI_FG_TAG_AT_SUBMIT=0` goes back; `crates/bobsvi-gpu/src/fg.rs`, `Deferring`). Lists are recorded by the
  list threads as the title records them, while presents are served later on the submitting thread, which is a
  frame behind on this PC. The upscale of the next frame was often recorded before the present of the current one:
  that present took the next frame's numbers and the following present found none and was shown without a
  generated frame. It shows as judder (two pictures from one present, one from the next) and could hand
  FidelityFX another frame's inputs. The upscale's numbers now go over when its list is submitted, in order with
  the presents, as the G-buffer pass's already did. In the 20:32 run, presents with generation off in the world:
  16% by the median of the turns without the fix (22% in all), 0 in 66 of the 72 turns with it (7.6% in all,
  nearly all in the loading before the world and one scene change). No change in frame time (+0.30 ms, 29 of 65
  lower: noise).
- Not `BOBSVI_SUBMIT_FRAMES=2` (the title two frames ahead of the submitting thread instead of one): +0.27 ms
  by the median in the same run (28 of 68 lower).
- Not `BOBSVI_TITLE_CORES=all` (test 6: no shorter frame); the title keeps its own masks.
- Not `BOBSVI_GUARD_HOT` (test 7: +0.9 ms a frame, the faults it is for did not go down).
- The list threads stay at the launcher's 6. Measured by turns of 4 s in test 1 (frame time with the switch on
  minus off, median and spread): 10 threads with 4 parked against 6, -0.22 ms (+-1.04); half the processors
  refreshing copies (`BOBSVI_WIDE_HALF`), -2.79 (+-4.17); wider record pools (`BOBSVI_RECORD_THREADS_WIDE`), -0.03
  (+-0.02); wider view pools, too few turns to tell. None is beyond its noise, so the profile names none.
  Again on 2026-12-03 03:32, in the world with FSR 3's presenter asleep, turns of 10 s, 30 pairs each after the place
  had loaded: `BOBSVI_WIDE_HALF` (10 helpers instead of 5) +0.30 ms by the median, 9 of 30 lower: a little worse;
  `BOBSVI_VIEW_THREADS_WIDE` +0.12, 13 of 30 lower: nothing. Both stay off.
- Host lists that keep the room of their steps and sets across resets (tried as `BOBSVI_LIST_ROOM` on 2026-12-03
  04:55, not kept): growing the set of deferred refreshes was a tenth of the buffer views' pass ahead of a frame in
  the profile of 04:32, but switched every 10 s, 17 steady pairs, the frame +0.00 ms by the median (8 of 17 lower),
  the submitting thread +0.05. That pass stays at about 5 ms a frame, 4 of them waited for by the line; most of it
  is reading the heap's slots and making the host's buffer views, already spread over the view threads.

## What else helps on this PC

- Open BobsVI with a plain double-click, never "Run as administrator". `bobsvi` warns.
- Close Opera and Discord before playing (2.6 and 1.2 GB when measured).
- Keep the page file able to grow: RAM plus 16 GB is a 48 GB commit limit at first, and the process reaches 40 to
  46 GB in long sessions (`d3d12/docs/findings.md`); at the limit the game stops. `Setup.bat` offers a page file
  Windows manages (administrator rights, then a restart).
- Hardware, by the README's measurements of the same runtime: the card in the x16 slot (the card says x16 and runs
  at x8: the runtime moves tens of MB a frame between the PC and the card, and the README measured 34 against 50 ms
  of CPU work a frame between a fast and a narrow link). Two more memory modules in the empty A1 and C1 slots
  (same kind, JHD3600U1616JG or alike) give quad channel and 64 GB: more room before the commit limit and more
  bandwidth for a processor-bound frame. Not measured on this PC. The processor itself: the frame is the work of
  all its threads together and it ran at 2.6 GHz with every core busy (test 6), so a processor for the same socket
  (LGA 2011-3) with a higher clock does more of it each second; no setting of the runtime found here did. Not
  measured either.
- The first sessions are the slowest: every pipeline made in the game is kept in NVIDIA's cache and made before the
  next start (`warm --used`), so the waits above happen once per place.
- Done on 2026-12-02 (18:44-19:43, with the user's OK): NVIDIA's "Shader Cache Size" set to unlimited (NVIDIA App,
  Graphics, Global settings; it was the driver's default), then one start with `-PrecompileAll` and the BobsVI
  profile. Every pipeline the title had created in earlier runs went into the driver's cache: 84,957 made in 3,524 s
  (13 processes; median 7.5 ms, p90 1.6 s, the longest 68 s), 7 without a host pipeline, no process lost. This
  game's driver cache came to 8.0 GB in 22 files; no file reached the old 4 GB line. Places not seen yet should no
  longer wait for their pipelines, which `BOBSVI_PIPELINE_WAIT_MS=1000` otherwise skips for a moment. Not measured
  in the game yet. Run it again (the launcher's "Precompile every pipeline") only after a driver update or a change
  of the runtime; otherwise the normal start's `warm --used` is enough.
