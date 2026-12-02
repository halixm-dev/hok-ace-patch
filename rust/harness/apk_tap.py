"""Record ``app/apk_tools`` for the Rust port (rust/MAP.md, wave 6).

Each line of ``<dir>/calls.jsonl`` is ``{"fn", "args", "result"}``, over synthetic APKs this writes
under ``<dir>/inputs/`` (the dump's own manifest, stored and deflated entries, a v1 signature made
with the shipped key, a foreign v1 signer, an archive comment, a UTF-8 name, and broken ones) and,
with ``--apk``, real APKs:

- ``rewrite``: ``rewrite_apk`` with and without a debuggable manifest; the result is each entry's
  name, method, size and content SHA-256 and whether every stored entry's data is 4-byte aligned
  (ADR-023 holds the Rust rewrite to this, not to the archive's bytes). Python's output is kept for
  the ``sign`` calls;
- ``sign``: ``sign_v2`` with the shipped key; the SHA-256 of what it wrote;
- ``signed_with`` and ``identity``: their values.

A failure is ``{"error": {"class", "message"}}``.

    .venv\\Scripts\\python.exe rust\\harness\\apk_tap.py <dir> [--apk <normal.apk> ...]
    cargo run --release -p hokace-core --example apk_replay -- <dir>

Migration tooling, run by hand: the exe, the APK and ``tools/`` never import it.
"""
from __future__ import annotations

import argparse
import datetime
import hashlib
import random
import struct
import sys
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(ROOT / "app"))
sys.path.insert(0, str(ROOT / "tools"))
sys.path.insert(0, str(HERE))

import apk_tools  # noqa: E402
from axml_set_debuggable import patch  # noqa: E402
from relocate_tap import Recorder  # noqa: E402

KEY = ROOT / "resources" / "key"


def failure(error: BaseException) -> dict:
    return {"error": {"class": type(error).__name__, "message": str(error)}}


def sha(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for block in iter(lambda: stream.read(1 << 20), b""):
            digest.update(block)
    return digest.hexdigest()


def listing(path: Path) -> dict:
    """Each entry's name, method, size and content digest; and whether stored data is aligned."""
    entries, aligned = [], True
    with zipfile.ZipFile(path) as archive, path.open("rb") as raw:
        for info in archive.infolist():
            data = archive.read(info)
            entries.append([info.filename, info.compress_type, info.file_size, hashlib.sha256(data).hexdigest()])
            if info.compress_type == zipfile.ZIP_STORED:
                raw.seek(info.header_offset)
                header = raw.read(30)
                start = info.header_offset + 30 + struct.unpack_from("<H", header, 26)[0] + struct.unpack_from("<H", header, 28)[0]
                aligned &= start % 4 == 0
    return {"entries": entries, "aligned": aligned}


def pkcs7(key, cert) -> bytes:
    from cryptography.hazmat.primitives import hashes, serialization
    from cryptography.hazmat.primitives.serialization import pkcs7 as p7

    return (p7.PKCS7SignatureBuilder().set_data(b"Signature-Version: 1.0\r\n")
            .add_signer(cert, key, hashes.SHA256())
            .sign(serialization.Encoding.DER, [p7.PKCS7Options.DetachedSignature, p7.PKCS7Options.NoAttributes]))


def foreign_signer():
    from cryptography import x509
    from cryptography.hazmat.primitives import hashes
    from cryptography.hazmat.primitives.asymmetric import rsa
    from cryptography.x509.oid import NameOID

    key = rsa.generate_private_key(public_exponent=65537, key_size=2048)
    name = x509.Name([x509.NameAttribute(NameOID.COMMON_NAME, "foreign")])
    now = datetime.datetime(2026, 1, 1, tzinfo=datetime.timezone.utc)
    cert = (x509.CertificateBuilder().subject_name(name).issuer_name(name).public_key(key.public_key())
            .serial_number(7).not_valid_before(now).not_valid_after(now + datetime.timedelta(days=3650))
            .sign(key, hashes.SHA256()))
    return key, cert


def write_zip(path: Path, entries: list[tuple[str, bytes, int]], comment: bytes = b"") -> Path:
    with zipfile.ZipFile(path, "w") as archive:
        for name, data, method in entries:
            info = zipfile.ZipInfo(name, date_time=(2026, 11, 28, 12, 0, 0))
            info.compress_type = method
            info.external_attr = 0o644 << 16
            archive.writestr(info, data)
        archive.comment = comment
    return path


def synthetic(inputs: Path, manifest: bytes) -> dict[str, Path]:
    from cryptography import x509
    from cryptography.hazmat.primitives import serialization

    rng = random.Random("apk-tap")
    key = serialization.load_der_private_key((KEY / "key.pk8").read_bytes(), password=None)
    cert = x509.load_der_x509_certificate((KEY / "cert.der").read_bytes())
    other_key, other_cert = foreign_signer()
    body = [
        ("AndroidManifest.xml", manifest, zipfile.ZIP_DEFLATED),
        ("classes.dex", rng.randbytes(50_000), zipfile.ZIP_DEFLATED),
        ("res/raw/a.bin", rng.randbytes(1001), zipfile.ZIP_STORED),
        ("lib/arm64-v8a/libx.so", rng.randbytes(4099), zipfile.ZIP_STORED),
        ("assets/text.txt", b"The quick brown fox. " * 400, zipfile.ZIP_DEFLATED),
        ("assets/empty", b"", zipfile.ZIP_STORED),
        ("assets/名.txt", b"name", zipfile.ZIP_STORED),
    ]
    v1 = [("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\r\n", zipfile.ZIP_DEFLATED),
          ("META-INF/CERT.SF", b"Signature-Version: 1.0\r\n", zipfile.ZIP_DEFLATED)]
    found = {
        "plain": write_zip(inputs / "plain.apk", body),
        "v1": write_zip(inputs / "v1.apk", body + v1 + [("META-INF/CERT.RSA", pkcs7(key, cert), zipfile.ZIP_DEFLATED)]),
        "foreign": write_zip(inputs / "foreign.apk", body + v1 + [("META-INF/OTHER.RSA", pkcs7(other_key, other_cert), zipfile.ZIP_DEFLATED)]),
        "comment": write_zip(inputs / "comment.apk", body, comment=b"an archive comment"),
        "no-manifest": write_zip(inputs / "no-manifest.apk", body[1:]),
        "small-manifest": write_zip(inputs / "small-manifest.apk", [("AndroidManifest.xml", b"\3\0\10\0", 8)] + body[1:]),
        "bad-manifest": write_zip(inputs / "bad-manifest.apk", [("AndroidManifest.xml", b"\3\0\10\0" + rng.randbytes(60), 8)] + body[1:]),
        "cut-manifest": write_zip(inputs / "cut-manifest.apk", [("AndroidManifest.xml", manifest[: len(manifest) // 2], 8)] + body[1:]),
        "bad-pkcs7": write_zip(inputs / "bad-pkcs7.apk", body + [("META-INF/CERT.RSA", b"\x30\x03\x02\x01\x01", 8)]),
    }
    with zipfile.ZipFile(inputs / "dup.apk", "w") as archive:
        for name, data, method in body + [body[2]]:
            archive.writestr(zipfile.ZipInfo(name, date_time=(2026, 11, 28, 12, 0, 0)), data, compress_type=method)
    found["dup"] = inputs / "dup.apk"
    (inputs / "notzip.apk").write_bytes(rng.randbytes(3000))
    found["notzip"] = inputs / "notzip.apk"
    return found


def corrupt_blocks(signed: Path, inputs: Path) -> dict[str, Path]:
    """A signed APK whose signing block lies about its size, pair or values."""
    data = signed.read_bytes()
    eocd = data.rfind(b"PK\x05\x06")
    central = struct.unpack_from("<I", data, eocd + 16)[0]
    length = struct.unpack_from("<Q", data, central - 24)[0]
    start = central - length - 8
    found = {}
    for case, (at, value) in {
        "block-size": (start, struct.pack("<Q", length + 1)),
        "block-huge": (central - 24, struct.pack("<Q", 1 << 40)),
        "pair-size": (start + 8, struct.pack("<Q", 2)),
        "pair-long": (start + 8, struct.pack("<Q", length)),
        "value-long": (start + 8 + 12, struct.pack("<I", 0xFFFFFF)),
        "other-pair": (start + 8 + 8, struct.pack("<I", 0x42726577)),
    }.items():
        broken = bytearray(data)
        broken[at:at + len(value)] = value
        path = inputs / f"signed-{case}.apk"
        path.write_bytes(bytes(broken))
        found[f"signed-{case}"] = path
    return found


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("out", type=Path)
    parser.add_argument("--apk", type=Path, action="append", default=[], help="a real APK to read (never rewritten)")
    args = parser.parse_args()
    inputs = args.out / "inputs"
    inputs.mkdir(parents=True, exist_ok=True)
    rec = Recorder(args.out)
    key_der, cert_der = (KEY / "key.pk8").read_bytes(), (KEY / "cert.der").read_bytes()
    manifest = None
    for apk in args.apk:
        with zipfile.ZipFile(apk) as archive:
            manifest = archive.read("AndroidManifest.xml")
        break
    if manifest is None:
        manifest = (ROOT / "tools" / "research" / "fixtures" / "AndroidManifest.xml").read_bytes()
    debug = patch(manifest, True)
    sources = synthetic(inputs, manifest)

    signed: dict[str, Path] = {}
    for case, source in sources.items():
        for label, replacements in (("same", {}), ("debuggable", {"AndroidManifest.xml": debug})):
            target = inputs / f"{case}-{label}.rewritten.apk"
            try:
                apk_tools.rewrite_apk(source, target, replacements)
                result = {"ok": listing(target)}
            except Exception as error:  # noqa: BLE001 - the failure is the result
                result = failure(error)
                target.unlink(missing_ok=True)
            rec.write("rewrite", {"case": f"{case}-{label}", "source": str(source),
                                  "replacements": {name: data.hex() for name, data in replacements.items()}},
                      result)
            if target.is_file():
                out = inputs / f"{case}-{label}.signed.apk"
                try:
                    apk_tools.sign_v2(target, out, key_der, cert_der)
                    result = {"ok": sha(out)}
                    signed[f"{case}-{label}"] = out
                except Exception as error:  # noqa: BLE001
                    result = failure(error)
                rec.write("sign", {"case": f"{case}-{label}", "source": str(target), "target": str(out)}, result)
    # Re-signing replaces the block already there.
    again = inputs / "resigned.apk"
    for case, source in (("resign", signed["plain-debuggable"]), ("notzip", sources["notzip"])):
        try:
            apk_tools.sign_v2(source, again, key_der, cert_der)
            result = {"ok": sha(again)}
        except Exception as error:  # noqa: BLE001
            result = failure(error)
        rec.write("sign", {"case": case, "source": str(source), "target": str(again)}, result)
    corrupt = corrupt_blocks(signed["plain-debuggable"], inputs)
    # Re-signing over a corrupt block: a size past the central directory fails the `<I` pack.
    for case, source in corrupt.items():
        try:
            apk_tools.sign_v2(source, again, key_der, cert_der)
            result = {"ok": sha(again)}
        except Exception as error:  # noqa: BLE001
            result = failure(error)
        rec.write("sign", {"case": f"resign-{case}", "source": str(source), "target": str(again)}, result)
    targets = {**sources, **signed, **corrupt}
    for apk in args.apk:
        targets[f"real:{apk.name}"] = apk
    other_cert = None
    from cryptography.hazmat.primitives.serialization import pkcs7 as p7
    with zipfile.ZipFile(sources["foreign"]) as archive:
        other_cert = p7.load_der_pkcs7_certificates(archive.read("META-INF/OTHER.RSA"))[0]
    from cryptography.hazmat.primitives import serialization
    other_der = other_cert.public_bytes(serialization.Encoding.DER)
    for case, path in targets.items():
        for who, cert in (("ours", cert_der), ("foreign", other_der)):
            try:
                result = {"ok": apk_tools.signed_with(path, cert)}
            except Exception as error:  # noqa: BLE001
                result = failure(error)
            rec.write("signed_with", {"case": case, "apk": str(path), "cert": who}, result)
        try:
            result = {"ok": apk_tools.apk_identity(path)}
        except Exception as error:  # noqa: BLE001
            result = failure(error)
        rec.write("identity", {"case": case, "apk": str(path)}, result)
        print(f"{case}: {result if 'error' in result else 'ok'}", flush=True)
    (inputs / "foreign-cert.der").write_bytes(other_der)
    print(f"{rec.count} calls recorded in {args.out / 'calls.jsonl'}")


if __name__ == "__main__":
    main()
