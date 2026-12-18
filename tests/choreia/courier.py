"""Rebuild the original courier rig and its three clips with Python 3."""
import json
import math
import struct
from pathlib import Path

HERE = Path(__file__).parent
blob = bytearray()
views, accessors, primitives = [], [], []


def stream(rows, kind, fmt="f", bounds=False):
    while len(blob) % 4:
        blob.append(0)
    start = len(blob)
    for row in rows:
        blob.extend(struct.pack("<" + fmt * len(row), *row))
    desc = dict(bufferView=len(views), componentType=5126 if fmt == "f" else 5121,
                count=len(rows), type=kind)
    if bounds:
        desc.update(min=list(map(min, zip(*rows))), max=list(map(max, zip(*rows))))
    views.append(dict(buffer=0, byteOffset=start, byteLength=len(blob)-start))
    accessors.append(desc)
    return len(accessors)-1


# Document order differs from both pose order and palette order.
parents = [-1, 0, 1, 2, 3, 1, 5, 6, 1, 8, 8]
rest = [(0, 0, 0), (0, 2, 0), (0, 2, .28), (0, 1, .28), (0, 0, .28),
        (0, 2, -.28), (0, 1, -.28), (0, 0, -.28), (0, 2.2, 0),
        (0, 2.92, .53), (0, 2.92, -.53)]
palette = [4, 2, 3, 5, 7, 6, 8, 1, 10, 9]
nodes = []
for i, pos in enumerate(rest):
    parent = rest[max(0, parents[i])]
    node = dict(translation=[a-b for a, b in zip(pos, parent)])
    children = [j for j, p in enumerate(parents) if p == i]
    if children:
        node["children"] = children
    nodes.append(node)
nodes.append(dict(mesh=0, skin=0, translation=[30, 0, 0]))
bind = stream([(1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, -x, -y, -z, 1)
               for x, y, z in (rest[i] for i in palette)], "MAT4")

parts = [([], [], []) for _ in range(5)]


def box(color, bone, center, size, secondary=None):
    """Emit flat-shaded panels. The waist and shoulder seals have two influences."""
    positions, slots, weights = parts[color]
    for axis in range(3):
        for face in [-1, 1]:
            for u, v in [(-1, -1), (1, -1), (1, 1), (-1, -1), (1, 1), (-1, 1)]:
                corner = [face, u * face, v]
                positions.append([center[i]+size[i]*corner[(i-axis) % 3]/2 for i in range(3)])
                slots.append((palette.index(bone), palette.index(secondary or bone), 0, 0))
                w = .35 if secondary else 0
                weights.append((1-w, w, 0, 0))


# Amber enamel, carbon joints, pale armor, glass and running lights.
box(1, 1, (0, 2.02, 0), (.58, .34, .84))
box(2, 8, (0, 2.23, 0), (.47, .24, .65), 1)
box(0, 8, (0, 2.69, 0), (.75, .81, .89))
box(1, 8, (-.47, 2.72, 0), (.24, .72, .68))
box(2, 8, (-.48, 2.86, 0), (.26, .12, .7))
box(1, 8, (0, 3.17, 0), (.33, .28, .42))
box(2, 8, (.09, 3.54, 0), (.86, .61, .85))
box(3, 8, (.34, 3.54, 0), (.44, .35, .89))
box(4, 8, (.41, 3.56, 0), (.11, .16, .91))
box(1, 8, (-.15, 3.95, 0), (.05, .29, .05))
box(0, 8, (-.15, 4.1, 0), (.14, .14, .14))
for sign, hip, arm in [(1, 2, 9), (-1, 5, 10)]:
    z = sign*.28
    box(1, hip, (0, 1.53, z), (.28, .89, .26))
    box(2, hip, (0, 1.52, z), (.35, .55, .34))
    box(1, hip+1, (0, 1, z), (.36, .34, .32))
    box(0, hip+1, (0, .58, z), (.32, .61, .31))
    box(1, hip+1, (0, .26, z), (.23, .3, .25))
    box(1, hip+2, (.12, .11, z), (.73, .22, .39))
    box(4 if sign == 1 else 2, hip+2, (.12, .055, z), (.75, .1, .41))
    z = sign*.56
    box(1, arm, (0, 2.92, z), (.32, .31, .29), 8)
    box(2, arm, (0, 2.55, z), (.24, .53, .24))
    box(1, arm, (.04, 2.23, z), (.25, .26, .25))
    box(0, arm, (.19, 2.04, z), (.4, .31, .3))
    box(1, arm, (.42, 1.98, z), (.21, .22, .24))

for positions, slots, weights in parts:
    primitives.append(dict(attributes=dict(POSITION=stream(positions, "VEC3", bounds=True),
                                           JOINTS_0=stream(slots, "VEC4", "B"),
                                           WEIGHTS_0=stream(weights, "VEC4"))))

times = stream([(i/8,) for i in range(9)], "SCALAR", bounds=True)


def clip(name, speed, amplitude):
    samplers, channels = [], []

    def track(node, rows, rotation=True):
        path = "rotation" if rotation else "translation"
        channels.append(dict(sampler=len(samplers), target=dict(node=node, path=path)))
        output = stream(rows, "VEC4" if rotation else "VEC3")
        samplers.append(dict(input=times, output=output))

    track(0, [(i*speed/8, 0, 0) for i in range(9)], False)
    if name != "plant":
        track(1, [(0, 2 - 1.48*(1-math.cos(amplitude*math.sin(math.pi*i/4))), 0)
                  for i in range(9)], False)
    for node in [2, 3, 4, 5, 6, 7, 8, 9, 10]:
        keys = []
        for i in range(9):
            swing = amplitude * math.sin(math.pi*i/4)
            lift = .65 * amplitude * max(0, -math.cos(math.pi*i/4))
            angle = {2: swing, 3: -lift, 4: lift-swing, 5: -swing, 6: 0,
                     7: swing, 8: -amplitude*.25, 9: -swing, 10: swing}[node]
            if name == "plant" and node in [2, 3, 4]:
                bend = {6: .5, 7: .31}.get(i, 0)
                angle = {2: bend, 3: -2*bend, 4: bend}[node]
            keys.append((0, 0, math.sin(angle/2), math.cos(angle/2)))
        track(node, keys)
    return dict(name=name, channels=channels, samplers=samplers)


clips = [clip("walk", 1, .28), clip("run", 3, .95), clip("plant", 1, .64)]
scene = dict(asset=dict(version="2.0"), nodes=nodes, scene=0, scenes=[dict(nodes=[0, 11])],
             skins=[dict(skeleton=0, joints=palette, inverseBindMatrices=bind)],
             meshes=[dict(primitives=primitives)], animations=clips, accessors=accessors,
             bufferViews=views, buffers=[dict(uri="actor.bin", byteLength=len(blob))])
(HERE/"courier.gltf").write_text(json.dumps(scene, indent=2)+"\n", encoding="utf-8", newline="\n")
(HERE/"actor.bin").write_bytes(blob)
