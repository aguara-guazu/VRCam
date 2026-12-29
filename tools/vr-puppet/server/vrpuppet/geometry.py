"""The frames the tools speak in, and their conversion to the one of OpenVR.

Room frame, what the tools take: meters, X to the right, Y up, Z forward, the
origin on the floor at the middle of the play area. Angles in degrees: yaw
turns to the right, pitch tilts up, roll tilts clockwise as seen from behind.

OpenVR, what the driver takes: X to the right, Y up, Z *backward*; rotations
as quaternions (w, x, y, z).
"""

from __future__ import annotations

import math

Quat = tuple[float, float, float, float]
Vec = tuple[float, float, float]


def quat_mul(a: Quat, b: Quat) -> Quat:
    aw, ax, ay, az = a
    bw, bx, by, bz = b
    return (
        aw * bw - ax * bx - ay * by - az * bz,
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
    )


def quat_axis(axis: Vec, degrees: float) -> Quat:
    half = math.radians(degrees) / 2
    s = math.sin(half)
    return (math.cos(half), axis[0] * s, axis[1] * s, axis[2] * s)


def quat_from_ypr(yaw: float, pitch: float, roll: float) -> Quat:
    """Yaw, then pitch, then roll, each about the axes the one before left.

    In OpenVR a device at rest looks down -Z. Turning right is a negative
    rotation about +Y, tilting up a positive one about +X, and rolling
    clockwise as seen from behind a negative one about +Z.
    """
    q = quat_axis((0, 1, 0), -yaw)
    q = quat_mul(q, quat_axis((1, 0, 0), pitch))
    q = quat_mul(q, quat_axis((0, 0, 1), -roll))
    return q


def quat_rotate(q: Quat, v: Vec) -> Vec:
    w, x, y, z = q
    # v' = q v q*
    vx, vy, vz = v
    tx = 2 * (y * vz - z * vy)
    ty = 2 * (z * vx - x * vz)
    tz = 2 * (x * vy - y * vx)
    return (
        vx + w * tx + (y * tz - z * ty),
        vy + w * ty + (z * tx - x * tz),
        vz + w * tz + (x * ty - y * tx),
    )


def room_to_openvr(point: Vec) -> Vec:
    return (point[0], point[1], -point[2])


def body_to_room(body_x: float, body_z: float, body_yaw: float, height: float, local: Vec) -> Vec:
    """A point given from the neutral eye point of the body, in the room.

    `local` is X to the right of the body, Y up, Z in front of it; its origin
    is `height` above the place on the floor where the body stands.
    """
    a = math.radians(body_yaw)
    x, y, z = local
    return (
        body_x + x * math.cos(a) + z * math.sin(a),
        height + y,
        body_z - x * math.sin(a) + z * math.cos(a),
    )


def forward_of(q: Quat) -> Vec:
    """Where a device with that OpenVR rotation points, in the room frame."""
    x, y, z = quat_rotate(q, (0.0, 0.0, -1.0))
    return (x, y, -z)
