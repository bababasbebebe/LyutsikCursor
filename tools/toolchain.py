"""Optional portable Rust installation. No registry, rustup or user PATH changes."""
import concurrent.futures
import hashlib
from pathlib import Path
import shutil
import tarfile
import urllib.request

ROOT = Path(__file__).resolve().parents[1] / "target"
BASE = "https://static.rust-lang.org/dist/2026-12-24/"
TARGET = "1.101.0-x86_64-pc-windows-msvc"
PACKAGES = {
    "rustc": "53cc02e86e43f2c41a73a12f4e585ba17421cb3dab492c88cf92152d0a74ac6e",
    "rust-std": "449e2e577f4b3418d6e121bd7f17825819ea2c19daae07b8aedfe6ed52d01378",
    "cargo": "1b76b2463ca8f8f1635cbcc423ab392ae3177fa4c4adde185418fc6983b1d43a",
    "rustfmt": "baa10b42a42547cc82b0b5ec07d9295230a80c824b1dfdbfde9acadd834e6bd3",
    "clippy": "4dfd16bea10e817da89e4552e4d1006c168918f81f4307d87a0197450d703e16",
}


def install(package):
    file = ROOT / f"{package}-{TARGET}.tar.xz"
    if not file.exists() or hashlib.sha256(file.read_bytes()).hexdigest() != PACKAGES[package]:
        with urllib.request.urlopen(BASE + file.name, timeout=90) as src, file.open("wb") as dst:
            shutil.copyfileobj(src, dst)
    if hashlib.sha256(file.read_bytes()).hexdigest() != PACKAGES[package]:
        raise ValueError(f"SHA256: {file}")
    prefix = (ROOT / "rust").resolve()
    with tarfile.open(file, "r|xz") as archive:
        for member in archive:
            parts = member.name.split("/")[2:]
            if not member.isfile() or not parts or parts[0] not in ("bin", "lib", "libexec", "share"):
                continue
            dst = prefix.joinpath(*parts).resolve()
            if not dst.is_relative_to(prefix):
                raise ValueError(member.name)
            dst.parent.mkdir(parents=True, exist_ok=True)
            with dst.open("wb") as out:
                shutil.copyfileobj(archive.extractfile(member), out)
    print(package, "OK", file.stat().st_size, flush=True)


if __name__ == "__main__":
    ROOT.mkdir(exist_ok=True)
    with concurrent.futures.ThreadPoolExecutor(3) as pool:
        list(pool.map(install, PACKAGES))
