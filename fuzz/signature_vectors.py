"""Reproduce public test cases only. The RSA factors are known Mersenne primes."""
import hashlib
from pathlib import Path

OUT = Path(__file__).parent / "seeds"
MESSAGE = b"MeinBrowser"
P, Q = 2**1279 - 1, 2**2203 - 1
N = P * Q
D = pow(65537, -1, (P - 1) * (Q - 1))
WIDTH = (N.bit_length() + 7) // 8


def digest(data):
    return hashlib.sha256(data).digest()


def pss(salt):
    h = digest(bytes(8) + digest(MESSAGE) + salt)
    db = bytes(WIDTH - len(salt) - 34) + b"\x01" + salt
    mask = b"".join(digest(h + i.to_bytes(4, "big")) for i in range(WIDTH // 32 + 1))
    masked = bytearray(a ^ b for a, b in zip(db, mask))
    masked[0] &= 255 >> (8 * WIDTH - N.bit_length() + 1)
    return bytes(masked) + h + b"\xbc"


def signed(em):
    return pow(int.from_bytes(em, "big"), D, N).to_bytes(WIDTH, "big")


if __name__ == "__main__":
    root = OUT / "rsa"
    root.mkdir(exist_ok=True)
    info = bytes.fromhex("3031300d060960864801650304020105000420") + digest(MESSAGE)
    v15 = b"\x00\x01" + b"\xff" * (WIDTH - len(info) - 3) + b"\x00" + info
    for name, em in [("pss", pss(bytes(range(32)))), ("v15", v15)]:
        (root / name).write_bytes(N.to_bytes(WIDTH, "big") + signed(em))
    # RFC 8032 §7.1, TEST 1, empty message
    root = OUT / "ed25519"
    root.mkdir(exist_ok=True)
    (root / "rfc8032").write_bytes(bytes.fromhex(
        "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"
        "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e06522490155"
        "5fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"))
