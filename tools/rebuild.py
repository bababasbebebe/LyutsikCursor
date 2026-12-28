"""Build twice offline, including an independent copy without donors or prepared objects."""
from pathlib import Path
import hashlib
import os
import shutil
import subprocess as sp
import sys
import tempfile
import zipfile
import argparse

ROOT = Path(__file__).resolve().parents[1]
INPUTS = (".cargo/config.toml", "Cargo.toml", "Cargo.lock", "build.rs", "profiles/lyutsik.json",
          "tools/package.py")
EXE = "Люцик.exe"


def copy_inputs(dest):
    inputs = [ROOT / f for f in INPUTS]
    inputs += [p for d in ("assets","src") for p in (ROOT / d).rglob("*") if p.is_file()]
    files = hashlib.sha256()
    for path in sorted(inputs):
        relative = path.relative_to(ROOT)
        target = dest / relative
        target.parent.mkdir(exist_ok=True,parents=True)
        shutil.copyfile(path,target)
        files.update(relative.as_posix().encode() + b"\0" + hashlib.sha256(path.read_bytes()).digest())
    print("build inputs", len(inputs), "sha256", files.hexdigest(), flush=True)


def build(directory, zip_only=False):
    env = os.environ.copy()
    env["CARGO_TARGET_DIR"] = str(directory / "target")
    sp.run(["cargo","build","--frozen","--release","--bin","lyutsik"],cwd=directory,env=env,check=True)
    options = ["--zip-only"] if zip_only else []
    sp.run([sys.executable,"-B","-X","utf8","tools/package.py",*options],cwd=directory,check=True)
    exe = (directory / "target/release/lyutsik.exe").read_bytes()
    if not zip_only and (directory / "out" / EXE).read_bytes()!=exe:
        raise ValueError("standalone EXE differs from release")
    archive = directory / "out/Lyutsik.zip"
    with zipfile.ZipFile(archive) as z:
        if z.namelist()!=[EXE] or z.testzip() or z.read(EXE)!=exe:
            raise ValueError("invalid ZIP")
    return exe, archive.read_bytes()


if __name__=="__main__":
    os.chdir(ROOT)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--zip-only", action="store_true")
    args = parser.parse_args()
    sp.run(["rustc","-Vv"],check=True)
    sp.run(["cargo","-V"],check=True)
    first,zip_a=build(ROOT, args.zip_only)
    with tempfile.TemporaryDirectory(prefix="Чистая сборка ",dir=ROOT/"target") as tmp:
        other = Path(tmp)
        copy_inputs(other)
        second,zip_b=build(other)
    if first!=second or zip_a!=zip_b:
        (ROOT/"target/second.exe").write_bytes(second)
        raise ValueError("different builds")
    print("clean binary and ZIP byte-identical")
