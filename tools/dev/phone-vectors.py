"""Writes the test vectors of the link between the phone and the companion.

Usage: python tools/dev/phone-vectors.py

Both ends are tested against the same file, and neither of them writes it: this
is a third implementation of what docs/phone-link.md says, with the libraries
of Python. The key is a made-up one, only for the tests. Needs `cryptography`.
"""
import hashlib
import hmac
import os
import struct

from cryptography.hazmat.primitives import hashes
from cryptography.hazmat.primitives.ciphers.aead import AESGCM
from cryptography.hazmat.primitives.kdf.hkdf import HKDF

IDENTITY = bytes(range(1, 9))
KEY = bytes(range(32))
NONCE_PHONE = b"\x11" * 16
NONCE_PC = b"\x22" * 16
SESSION = bytes([9, 8, 7, 6])
PORT = 29570


def sign(*parts):
    return hmac.new(KEY, b"".join(parts), hashlib.sha256).digest()


def seal(key, counter, message, extra):
    return AESGCM(key).encrypt(b"\0" * 4 + struct.pack(">Q", counter), message, extra)


def main():
    vectors = {}
    turn = (0.5, -0.5, 0.5, 0.5)
    place = struct.pack("<7f", 0.5, 1.25, -2.0, *turn)

    # The messages, without encryption.
    vectors["pose"] = struct.pack("<BQB", 0x01, 123456789012, 2) + place + struct.pack("<6f", 0.25, 0.0, -0.5, 1.0, -2.0, 0.125)
    vectors["ping"] = struct.pack("<BIQ", 0x02, 7, 5000000000)
    vectors["pong"] = struct.pack("<BIQQQ", 0x82, 7, 5000000000, 9000000100, 9000000200)
    vectors["text"] = b"\x03" + b'{"do":"shoot"}'
    # The alignment pattern was not found: it goes as "not a number".
    missing = struct.pack("<I", 0x7FC00000) * 2
    vectors["code"] = struct.pack("<BQ", 0x04, 77) + place + struct.pack("<4f", 500.0, 501.0, 320.0, 240.5) + struct.pack("<6f", 100.0, 50.5, 200.0, 51.0, 99.5, 150.0) + missing
    vectors["seen"] = struct.pack("<BII", 0x05, 258, 256)
    vectors["video"] = struct.pack("<BBI", 0x90, 3, 9) + struct.pack("<4f", *turn) + struct.pack("<fHH", 50.0, 1080, 720) + bytes([0, 0, 0, 1, 0x67])
    vectors["file"] = struct.pack("<BIII", 0x91, 3, 32768, 70000) + bytes([1, 2, 3])

    # The start of a connection.
    hello = b"VRCP" + bytes([1]) + IDENTITY + NONCE_PHONE
    opening = b"VRCP" + bytes([1]) + SESSION + NONCE_PC
    said = hello + opening
    vectors["hello"] = hello
    vectors["reply"] = opening + sign(b"pc", said)
    vectors["proof"] = sign(b"phone", said)
    keys = HKDF(algorithm=hashes.SHA256(), length=128, salt=NONCE_PHONE + NONCE_PC, info=b"vrcam phone 1").derive(KEY)
    for counter, (name, message) in enumerate((("sealed_one", b"one"), ("sealed_two", b"two"))):
        length = struct.pack("<I", len(message) + 16)
        vectors[name] = length + seal(keys[0:32], counter, message, length)
        vectors[name + "_back"] = length + seal(keys[32:64], counter, message, length)
    head = b"VP" + SESSION + struct.pack(">Q", 0)
    vectors["datagram"] = head + seal(keys[64:96], 0, b"pose", head)
    vectors["datagram_back"] = head + seal(keys[96:128], 0, b"pong", head)

    # Finding the companion again.
    question = b"VRCQ" + bytes([1]) + IDENTITY + NONCE_PHONE
    port = struct.pack("<H", PORT)
    vectors["question"] = question
    vectors["answer"] = b"VRCA" + bytes([1]) + port + sign(b"answer", NONCE_PHONE, port)

    here = os.path.dirname(os.path.abspath(__file__))
    target = os.path.join(here, "..", "..", "android", "app", "src", "test", "resources", "wire-vectors.txt")
    with open(target, "w", encoding="utf-8", newline="\n") as handle:
        handle.write("# Written by tools/dev/phone-vectors.py. The key is 00 01 02 ... 1f, only for the tests.\n")
        for name, value in vectors.items():
            handle.write("%s = %s\n" % (name, value.hex()))
    print(len(vectors), "vectors in", os.path.normpath(target))


if __name__ == "__main__":
    main()
