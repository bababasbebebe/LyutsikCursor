"""Package an already-built release. One entry, fixed ZIP metadata, no test files."""
from pathlib import Path
import argparse
import hashlib
import struct
import zipfile

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--zip-only", action="store_true",
                    help="Leave the loose executable alone if testing while it is in use.")
args = parser.parse_args()
root = Path(__file__).resolve().parents[1]
src = root / "target/release/lyutsik.exe"
data = src.read_bytes()
header = struct.unpack_from("<I",data,0x3c)[0]
if data[:2] != b"MZ" or data[header:header+6] != b"PE\0\0\x64\x86" or struct.unpack_from("<H",data,header+92)[0] != 2:
    raise SystemExit("Expected Windows x64 GUI executable")
out = root / "out"
out.mkdir(exist_ok=True)
name = "Люцик.exe"
tmp = out / "Lyutsik.part"
with zipfile.ZipFile(tmp, "w") as archive:
    member = zipfile.ZipInfo(name)
    member.create_system = 0
    member.external_attr = 0x20
    archive.writestr(member, data, compress_type=zipfile.ZIP_DEFLATED, compresslevel=9)
with zipfile.ZipFile(tmp) as archive:
    if archive.namelist() != [name] or archive.testzip() or archive.read(name) != data:
        raise SystemExit("Corrupt ZIP")
if not args.zip_only:
    loose = out / name
    loose.write_bytes(data)
    if loose.read_bytes() != data:
        raise SystemExit("Corrupt executable")
tmp.replace(out / "Lyutsik.zip")
print(name, len(data), hashlib.sha256(data).hexdigest())
archive = out / "Lyutsik.zip"
print(archive.name, archive.stat().st_size, hashlib.sha256(archive.read_bytes()).hexdigest())
if args.zip_only:
    print("ZIP only, loose EXE untouched")
