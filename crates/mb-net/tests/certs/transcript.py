"""Generate offline TLS 1.3 transcripts with Python cryptography 50.
The hybrid ciphertext is saved to make randomized encapsulation reproducible.
Only public test keys from generate.py are used.
"""
from pathlib import Path
import hmac
from hashlib import sha256
from cryptography.hazmat.primitives.asymmetric import mlkem, x25519, ed25519
from cryptography.hazmat.primitives.ciphers.aead import AESGCM

ROOT = Path(__file__).parent
ZERO = bytes(32)


def vec(data, width=2):
    return len(data).to_bytes(width, 'big') + data


def msg(kind, data):
    return bytes([kind]) + vec(data, 3)


def ext(kind, data):
    return kind.to_bytes(2, 'big') + vec(data)


def mac(key, data):
    return hmac.digest(key, data, 'sha256')


def derive(key, label, ctx=b'', n=32):
    return mac(key, n.to_bytes(2, 'big') + vec(b'tls13 ' + label, 1) + vec(ctx, 1) + b'\x01')[:n]


def digest(data):
    return sha256(data).digest()


def encrypt(key, data, seq=0, kind=22):
    iv = int.from_bytes(derive(key, b'iv', n=12), 'big') ^ seq
    header = bytes([23, 3, 3]) + (len(data) + 17).to_bytes(2, 'big')
    cipher = AESGCM(derive(key, b'key', n=16))
    return header + cipher.encrypt(iv.to_bytes(12, 'big'), data + bytes([kind]), header)


def make(hybrid):
    group = 0x11ec if hybrid else 29
    client = x25519.X25519PrivateKey.from_private_bytes(bytes(range(32, 64)))
    server = x25519.X25519PrivateKey.from_private_bytes(bytes(range(128, 160)))
    shared = server.exchange(client.public_key())
    cp = client.public_key().public_bytes_raw()
    sp = server.public_key().public_bytes_raw()
    if hybrid:
        kem = mlkem.MLKEM768PrivateKey.from_seed_bytes(bytes(range(64, 128)))
        path = ROOT / 'encapsulation.bin'
        if not path.exists():
            path.write_bytes(kem.public_key().encapsulate()[1])
        ct = path.read_bytes()
        cp = kem.public_key().public_bytes_raw() + cp
        sp = ct + sp
        shared = kem.decapsulate(ct) + shared

    ce = (ext(0, vec(b'\x00' + vec(b'test.example'))) + ext(43, bytes([2, 3, 4]))
          + ext(10, vec(group.to_bytes(2, 'big')))
          + ext(13, vec(bytes.fromhex('0807 0403 0503 0804 0805 0806 0401 0501 0601')))
          + ext(51, vec(ext(group, cp))))
    ch = msg(1, bytes([3, 3]) + bytes(range(32)) + bytes.fromhex('00000213010100') + vec(ce))
    se = ext(43, bytes([3, 4])) + ext(51, ext(group, sp))
    sh = msg(2, bytes([3, 3]) + bytes(range(160, 192)) + bytes.fromhex('00130100') + vec(se))
    hs = mac(derive(mac(ZERO, ZERO), b'derived', digest(b'')), shared)
    master = mac(derive(hs, b'derived', digest(b'')), ZERO)
    client_hs = derive(hs, b'c hs traffic', digest(ch + sh))
    server_hs = derive(hs, b's hs traffic', digest(ch + sh))
    entries = b''.join(vec((ROOT / (file + '.der')).read_bytes(), 3) + bytes(2)
                       for file in ['leaf', 'intermediate'])
    certs = msg(8, bytes(2)) + msg(11, bytes(1) + vec(entries, 3))
    signing = ed25519.Ed25519PrivateKey.from_private_bytes(bytes([3]) * 32)
    sig = signing.sign(b' ' * 64 + b'TLS 1.3, server CertificateVerify\0' + digest(ch + sh + certs))
    flight = certs + msg(15, ext(0x0807, sig))
    finished = mac(derive(server_hs, b'finished'), digest(ch + sh + flight))
    flight += msg(20, finished)
    transcript = digest(ch + sh + flight)
    reply = msg(20, mac(derive(client_hs, b'finished'), transcript))
    outgoing = derive(master, b'c ap traffic', transcript)
    incoming = derive(master, b's ap traffic', transcript)
    records = [bytes([22, 3, 1]) + vec(ch),
               bytes([22, 3, 3]) + vec(sh) + encrypt(server_hs, flight[:9]) + encrypt(server_hs, flight[9:], 1),
               encrypt(client_hs, reply), encrypt(outgoing, b'GET / HTTP/1.1\r\nHost: test.example\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n', kind=23),
               encrypt(incoming, b'HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello', kind=23), encrypt(incoming, bytes([1, 0]), 1, 21),
               encrypt(server_hs, flight[:-1] + bytes([finished[-1] ^ 1]))]
    (ROOT / ('hybrid.bin' if hybrid else 'classic.bin')).write_bytes(b''.join(map(vec, records)))


make(False)
make(True)
