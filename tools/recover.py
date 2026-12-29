"""Inspect or restore a downloaded CloudVault snapshot without the desktop app."""
import argparse
import base64
import getpass
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import struct
import tempfile

CHUNK = 1024 * 1024
OBJECT = re.compile(r"^[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}\.cvobj$")
RESERVED = re.compile(r"^(CON|PRN|AUX|NUL|CONIN\$|CONOUT\$|COM[1-9¹²³]|LPT[1-9¹²³])(?:\.|$)", re.I)


def decode(value):
    return base64.b64decode(value, validate=True)


def relative_path(value):
    if not isinstance(value, str) or not value or "\\" in value or ":" in value:
        raise ValueError("Unsafe path")
    parts = value.split("/")
    if any(not p or p in (".", "..") or p.endswith((" ", ".")) or RESERVED.match(p)
           or any(ord(c) < 32 or c in '<>"|?*' for c in p) for p in parts):
        raise ValueError("Unsafe path")
    return Path(*parts)


def no_links(path):
    for part in (path, *path.parents):
        try:
            info = part.lstat()
        except FileNotFoundError:
            continue
        if stat.S_ISLNK(info.st_mode) or getattr(info, "st_file_attributes", 0) & 0x400:
            raise ValueError("Links and junctions are not permitted")


def decrypt(data, aad, nonce, key):
    from nacl.bindings import crypto_aead_xchacha20poly1305_ietf_decrypt
    return crypto_aead_xchacha20poly1305_ietf_decrypt(data, aad, nonce, key)


def recovery_key(path, key_id):
    from argon2.low_level import Type, hash_secret_raw
    record = json.loads(path.read_text(encoding="utf-8"))
    if record["version"] != 1 or record["id"] != key_id:
        raise ValueError("Recovery key does not match the manifest")
    salt = decode(record["salt"])
    if len(salt) != 16:
        raise ValueError("Invalid recovery salt")
    password = getpass.getpass("Recovery password: ")
    wrapping = hash_secret_raw(password.encode(), salt, 2, 19 * 1024, 1, 32, Type.ID)
    key = decrypt(decode(record["data"]), f"CloudVault recovery v1:{key_id}".encode(),
                  decode(record["nonce"]), wrapping)
    if len(key) != 32:
        raise ValueError("Invalid recovery key")
    return key


def read_exact(stream, size):
    data = stream.read(size)
    if len(data) != size:
        raise ValueError("Incomplete encrypted file")
    return data


def decrypt_chunks(source, output, key, digest):
    if read_exact(source, 8) != b"CVENC001":
        raise ValueError("Invalid encrypted file header")
    prefix = read_exact(source, 16)
    size = 0
    for index in range(2**64):
        length = struct.unpack(">I", read_exact(source, 4))[0]
        if not 16 <= length <= CHUNK + 16:
            raise ValueError("Invalid encrypted chunk")
        final = length == 16
        counter = index.to_bytes(8, "big")
        plain = decrypt(read_exact(source, length), counter + bytes([final]), prefix + counter, key)
        if final:
            if source.read(1):
                raise ValueError("Unexpected trailing data")
            return size
        output.write(plain)
        digest.update(plain)
        size += len(plain)
    raise ValueError("Too many chunks")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--manifest", required=True, type=Path)
    parser.add_argument("--objects", required=True, type=Path, help="Downloaded CloudVault/Backups folder")
    parser.add_argument("--key-file", type=Path)
    parser.add_argument("--destination", type=Path)
    parser.add_argument("--restore", action="store_true", help="Write verified files into the destination")
    args = parser.parse_args()
    if args.manifest.stat().st_size > 64 * 1024 * 1024:
        raise ValueError("Manifest is too large")
    manifest = json.loads(args.manifest.read_text(encoding="utf-8"))
    key = None
    if "keyId" in manifest and "data" in manifest:
        if not args.key_file or manifest["version"] != 1:
            raise ValueError("An encrypted manifest requires its recovery key file")
        key_id = manifest["keyId"]
        key = recovery_key(args.key_file, key_id)
        manifest = json.loads(decrypt(decode(manifest["data"]), f"CloudVault manifest v1:{key_id}".encode(),
                                      decode(manifest["nonce"]), key))
    if manifest.get("format") != 1 or not manifest.get("verified"):
        raise ValueError("Unsupported or incomplete manifest")
    entries = manifest["entries"]
    seen = set()
    for entry in entries:
        path = relative_path(entry["path"])
        if str(path).casefold() in seen or not OBJECT.fullmatch(entry["objectName"]):
            raise ValueError("Duplicate path or invalid object name")
        seen.add(str(path).casefold())
    print(f"Snapshot {manifest['id']} contains {len(entries)} files.")
    if not args.restore:
        print("Use --restore --destination <folder> to write verified files.")
        return
    if not args.destination:
        raise ValueError("--destination is required for restore")
    destination = args.destination.absolute()
    no_links(destination)
    destination.mkdir(parents=True, exist_ok=True)
    objects = args.objects.absolute()
    no_links(objects)
    for entry in entries:
        target = destination / relative_path(entry["path"])
        source = objects / entry["objectName"]
        no_links(target)
        no_links(source)
        if target.exists():
            raise ValueError(f"Destination already exists: {target}")
        target.parent.mkdir(parents=True, exist_ok=True)
        no_links(target.parent)
        fd, temp_name = tempfile.mkstemp(dir=target.parent)
        temp = Path(temp_name)
        try:
            digest = hashlib.sha256()
            with os.fdopen(fd, "wb") as out, source.open("rb") as inp:
                if key:
                    size = decrypt_chunks(inp, out, key, digest)
                else:
                    size = 0
                    while chunk := inp.read(CHUNK):
                        out.write(chunk)
                        digest.update(chunk)
                        size += len(chunk)
                out.flush()
                os.fsync(out.fileno())
            if size != entry["size"] or digest.hexdigest() != entry["sha256"]:
                raise ValueError(f"Verification failed: {entry['path']}")
            no_links(target)
            if os.name == "nt":
                os.rename(temp, target)
            else:
                os.link(temp, target)
                temp.unlink()
        finally:
            temp.unlink(missing_ok=True)
    print(f"Restored and verified {len(entries)} files.")


if __name__ == "__main__":
    main()
