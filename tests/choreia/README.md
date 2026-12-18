# Courier on the test deck

This is the engine's local Choreia integration workspace (decisions #34–37).
The main engine workspace still pins Renderer `0c6a5d8`. Its binaries do
not include this skinning change.

## Run

Keep these four checkouts under the same parent. The local working trees
matter because their base commits alone lack the M0–M3 changes.

| Directory | Revision used here |
|---|---|
| `pragma.engine` | `codex/e4-scene-lifecycle` at `4b19c93` with these local tests |
| `pragma.component-assets` | `codex/choreia-m0` at `b178cd5` with the local skin and clip decoder |
| `pragma.component-animation` | `codex/choreia-m0` at `68abb16` with Choreia 0.3.0 |
| `pragma.component-renderer` | local `8a0d112` on top of E4 `5ada9c9` |

From the engine root run the headless checks and then the GPU checks.

```sh
cargo test --locked --manifest-path tests/choreia/Cargo.toml
cargo test --locked --manifest-path tests/choreia/Cargo.toml --test character -- --include-ignored --nocapture --test-threads=1
```

The second command requires Vulkan or D3D12. It prints the adapter, runs
the three original headless tests, checks bind space, renders the courier
and renders a separate reference scene. It writes 720 × 600 RGBA PNGs to
`tests/choreia/target/shots`. The [reviewed copies](../../docs/assets/choreia)
came from a GeForce GTX 650 on Vulkan under Windows. The camera, deck and
quarter-metre marks stay fixed. The same run reproduced all 18 files byte for byte.

## What to inspect

| Check | Frames | Observation |
|---|---|---|
| M1 at 0.25 s | [Walk](../../docs/assets/choreia/m1-walk.png) · [Half blend](../../docs/assets/choreia/m1-blend-1.png) · [Run](../../docs/assets/choreia/m1-run.png) | Arm swing, leg separation and torso pitch fall between the two clips. The entity reaches 0.25, 0.5 and 0.75 m respectively. |
| M1 continued | [0.50 s](../../docs/assets/choreia/m1-blend-2.png) · [0.75 s](../../docs/assets/choreia/m1-blend-3.png) · [1 s](../../docs/assets/choreia/m1-blend-4.png) | The legs exchange places. The half blend advances by 0.5 m per tick. |
| M2 | [Walk](../../docs/assets/choreia/m2-0.png) · [Transition](../../docs/assets/choreia/m2-1.png) · [End](../../docs/assets/choreia/m2-2.png) · [Wrap](../../docs/assets/choreia/m2-3.png) · [Next stride](../../docs/assets/choreia/m2-4.png) | The marker starts the transition in `locomotion.json`. The actor passes 0.25, 0.625, 1.125, 1.625 and 2.125 m. The hip returns to its starting orientation at wrap. |
| M3 | [Approach](../../docs/assets/choreia/m3-1.png) · [Plant](../../docs/assets/choreia/m3-2.png) · [Hold](../../docs/assets/choreia/m3-3.png) · [Hold](../../docs/assets/choreia/m3-4.png) · [Last contact](../../docs/assets/choreia/m3-5.png) · [Lift](../../docs/assets/choreia/m3-6.png) · [Swing](../../docs/assets/choreia/m3-7.png) | The cyan sole descends 8 cm to the collider and stays at (0.25, 0, 0.28) m across four frames as the torso moves 0.375 m. The sole rises to 0.325 m on release. |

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

