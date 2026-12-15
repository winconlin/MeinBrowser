"""Reproduce synthetic Ed25519 fixtures offline with Python cryptography 50."""
from datetime import datetime, timezone
from ipaddress import ip_address
from pathlib import Path
from cryptography import x509
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from cryptography.hazmat.primitives.serialization import Encoding
from cryptography.x509.oid import NameOID, ExtendedKeyUsageOID

keys = [Ed25519PrivateKey.from_private_bytes(bytes([i]) * 32) for i in range(1, 5)]
names = [x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, x)])
         for x in ["Test Root", "Test Intermediate", "unused.example", "Other Root"]]


def make(file, subject, issuer, ca, limit=None, unknown=False):
    builder = (x509.CertificateBuilder().subject_name(names[subject]).issuer_name(names[issuer])
               .serial_number(100 + subject + 10 * unknown + 20 * ca)
               .public_key(keys[subject].public_key())
               .not_valid_before(datetime(2025, 1, 1, tzinfo=timezone.utc))
               .not_valid_after(datetime(2030, 1, 1, tzinfo=timezone.utc))
               .add_extension(x509.BasicConstraints(ca, limit), critical=True)
               .add_extension(x509.KeyUsage(not ca, False, False, False, False, ca, ca, False, False), True))
    if not ca:
        builder = builder.add_extension(x509.SubjectAlternativeName([
            x509.DNSName("test.example"), x509.DNSName("*.sub.example"),
            x509.IPAddress(ip_address("192.0.2.1"))]), False)
        builder = builder.add_extension(x509.ExtendedKeyUsage([ExtendedKeyUsageOID.SERVER_AUTH]), False)
    if unknown:
        builder = builder.add_extension(x509.UnrecognizedExtension(x509.ObjectIdentifier("1.2.3.4"), b"\x05\x00"), True)
    cert = builder.sign(keys[issuer], None)
    Path(__file__).with_name(file + ".der").write_bytes(cert.public_bytes(Encoding.DER))


make("root", 0, 0, True, 1)
make("intermediate", 1, 0, True, 0)
make("leaf", 2, 1, False)
make("unknown", 2, 1, False, unknown=True)
make("other", 3, 3, True)
make("not-ca", 1, 0, False)
make("short", 0, 0, True, 0)

# Distinct public test issuers for each supported signature algorithm.
# These known Mersenne primes are only for tests. The RSA-PSS salt is random.
from cryptography.hazmat.primitives.asymmetric import ec, rsa, padding
from cryptography.hazmat.primitives import hashes


def alternate(label, issuer_key, alg, **options):
    name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, label)])
    for ca in [True, False]:
        cert = (x509.CertificateBuilder().subject_name(name if ca else names[2]).issuer_name(name)
                .serial_number(300 + ca)
                .public_key(issuer_key.public_key() if ca else keys[2].public_key())
                .not_valid_before(datetime(2025, 1, 1, tzinfo=timezone.utc))
                .not_valid_after(datetime(2030, 1, 1, tzinfo=timezone.utc))
                .add_extension(x509.BasicConstraints(ca, 0 if ca else None), critical=True))
        if not ca:
            cert = cert.add_extension(x509.SubjectAlternativeName([x509.DNSName('test.example')]), False)
        path = Path(__file__).with_name(label + ('-ca.der' if ca else '-leaf.der'))
        if label == "pss" and path.exists():
            continue
        path.write_bytes(cert.sign(issuer_key, alg, **options).public_bytes(Encoding.DER))


alternate("p256", ec.derive_private_key(1234, ec.SECP256R1()), hashes.SHA256(),
          ecdsa_deterministic=True)
alternate("p384", ec.derive_private_key(5678, ec.SECP384R1()), hashes.SHA384(),
          ecdsa_deterministic=True)
p, q = 2**2203 - 1, 2**1279 - 1
d = pow(65537, -1, (p - 1) * (q - 1))
rsa_key = rsa.RSAPrivateNumbers(p, q, d, d % (p-1), d % (q-1), pow(q, -1, p),
                               rsa.RSAPublicNumbers(65537, p*q)).private_key()
alternate("rsa", rsa_key, hashes.SHA256())
alternate("pss", rsa_key, hashes.SHA256(),
          rsa_padding=padding.PSS(mgf=padding.MGF1(hashes.SHA256()), salt_length=32))
