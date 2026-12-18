# Courier on the test deck

This is the engine's local Choreia integration workspace (decisions #34–38).
The main engine workspace still pins Renderer `0c6a5d8`. Its binaries do
not include this skinning change.

## Run

Keep these four checkouts under the same parent. The local working trees
matter because their base commits alone lack the M0–M4 changes.

| Directory | Revision used here |
|---|---|
| `pragma.engine` | `codex/e4-scene-lifecycle` at `4b19c93` with these local tests |
| `pragma.component-assets` | `codex/choreia-m0` at `b178cd5` with the local skin and clip decoder |
| `pragma.component-animation` | `codex/choreia-m0` at `68abb16` with Choreia 0.4.0 |
| `pragma.component-renderer` | local `8a0d112` on top of E4 `5ada9c9` |

From the engine root run the headless checks and then the GPU checks.

```sh
cargo test --locked --manifest-path tests/choreia/Cargo.toml
cargo test --locked --manifest-path tests/choreia/Cargo.toml --test character -- --include-ignored --nocapture --test-threads=1
```

The second command requires Vulkan or D3D12. It prints the adapter, runs
the five headless tests, renders the courier
and renders a separate reference scene. It writes 720 × 600 RGBA PNGs to
`tests/choreia/target/shots`. The [reviewed copies](../../docs/assets/choreia)
came from a GeForce GTX 650 on Vulkan under Windows. The camera, deck and
quarter-metre marks stay fixed. The same run reproduced all 26 files byte for byte.

## What to inspect

| Check | Frames | Observation |
|---|---|---|
| M1 at 0.25 s | [Walk](../../docs/assets/choreia/m1-walk.png) · [Half blend](../../docs/assets/choreia/m1-blend-1.png) · [Run](../../docs/assets/choreia/m1-run.png) | Arm swing, leg separation and torso pitch fall between the two clips. The entity reaches 0.25, 0.5 and 0.75 m respectively. |
| M1 continued | [0.50 s](../../docs/assets/choreia/m1-blend-2.png) · [0.75 s](../../docs/assets/choreia/m1-blend-3.png) · [1 s](../../docs/assets/choreia/m1-blend-4.png) | The legs exchange places. The half blend advances by 0.5 m per tick. |
| M2 | [Walk](../../docs/assets/choreia/m2-0.png) · [Transition](../../docs/assets/choreia/m2-1.png) · [End](../../docs/assets/choreia/m2-2.png) · [Wrap](../../docs/assets/choreia/m2-3.png) · [Next stride](../../docs/assets/choreia/m2-4.png) | The marker starts the transition in `locomotion.json`. The actor passes 0.25, 0.625, 1.125, 1.625 and 2.125 m. The hip returns to its starting orientation at wrap. |
| M3 | [Approach](../../docs/assets/choreia/m3-1.png) · [Plant](../../docs/assets/choreia/m3-2.png) · [Hold](../../docs/assets/choreia/m3-3.png) · [Hold](../../docs/assets/choreia/m3-4.png) · [Last contact](../../docs/assets/choreia/m3-5.png) · [Lift](../../docs/assets/choreia/m3-6.png) · [Swing](../../docs/assets/choreia/m3-7.png) | The cyan sole descends 8 cm to the collider and stays at (0.25, 0, 0.28) m across four frames as the torso moves 0.375 m. The sole rises to 0.325 m on release. |

## M4 review

The accepted snapshots are on local `codex/choreia-pre-m4` branches in
Engine (`ae1b72a`), Animation (`003f3e2`), Assets (`9cf5502`) and Renderer
(`8a0d112`). The two local `codex/choreia-m4` branches in Engine and
Animation add the following checks.

- Compare the [stride](../../docs/assets/choreia/m4-walk.png) and its
  [reflection](../../docs/assets/choreia/m4-mirror.png) at 0.25 s.
  Both roots are at x = 0.25 m. The cyan sole moves from ahead of the
  hip to behind it. The arm swing switches with it.
- Follow the [approach](../../docs/assets/choreia/m4-transfer-1.png),
  [plant](../../docs/assets/choreia/m4-transfer-2.png),
  [hold](../../docs/assets/choreia/m4-transfer-3.png),
  [passing hip](../../docs/assets/choreia/m4-transfer-4.png),
  [last contact](../../docs/assets/choreia/m4-transfer-5.png) and
  [release](../../docs/assets/choreia/m4-transfer-6.png). The cyan sole
  holds at (7/12, 0, 0.28) m from tick 2 through tick 5 while the root
  moves from 1/3 to 5/6 m. The sole rises to 0.244835 m at tick 6.

Both M4 tests use the same poses. For the plant, use lengths of 0.85 and
0.65 m on the source. Lower its pelvis 2 cm during stance to leave room
for the knee to bend. Each destination link measures 1 m. The ratio 4/3
turns the clip's 0.125 m per tick into 1/6 m. Two actors request 16 units.
The 11-unit plan grants the nearer one full detail and the courier the
plain graph. This skips the source foot solver. Only the destination
restores the contact, using the markers at 0.25 and 0.75 s and a fixed
deck anchor. The maximum measured residual was 0.00000012 m.

Protect a point 0.4 m forward of each ankle at a tolerance of 1 mm.
The two clips each had 33 verification times. Sizes cover joint key data.

| Clip | Bytes before / after | Bound in mm | Measured peak in mm |
|---|---|---|---|
| Walk | 1980 / 1272 | 0.28219 | 0.09760 |
| Plant | 1800 / 1180 | 0.19053 | 0.01632 |

## Data and checks

`courier.py` builds an original robot with five primitives and three clips.
The generated `courier.gltf` and `actor.bin` are included. To rebuild them,
run `python tests/choreia/courier.py` with Python 3.11 or later. The older
triangle fixtures use their own in-memory buffers.

Assets loads the glTF through the engine adapter. The test passes the
selected skin to `bind` and each decoded primitive to `mesh`. The mesh node
has a deliberate 30 m offset. A skinned draw uses joint model matrices
times inverse binds in palette order. Applying that offset again would
move the character off screen. Slot zero is document node 4 and pose joint
9. The shared rest pose yields identity matrices. Each animated instance
can reuse its own `Palette` and replace the renderer palette after evaluation.

For M3, `contact.json` targets one leg. A Physis ray supplies `GroundProbe`
with the surface of a stationary box matching the visible deck. The test
supplies the predicted end transform for this constant-speed clip and
checks it against the root motion applied to the runtime entity.

`gpu_matches_reference` draws two instances of one mesh. It changes just
one palette and compares readback with CPU-transformed static meshes,
including inverse-transpose normals under a nonuniform blend. The test
allows up to 32 edge pixels with channel differences above two levels.
The lit pass, normals, wireframe, overdraw and object IDs each had zero
such pixels. The CPU reference never supplies geometry to the courier.

