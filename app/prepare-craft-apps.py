"""Fetch and verify the upstream web releases used by StudioCraft."""

import concurrent.futures
import hashlib
import json
import shutil
import tempfile
import urllib.request
import zipfile
from pathlib import Path, PurePosixPath


ROOT = Path(__file__).resolve().parent
CACHE = ROOT / "target" / "upstream"
DESTINATION = ROOT / "target" / "craft-apps"


def digest(path):
    checksum = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            checksum.update(chunk)
    return checksum.hexdigest()


def prepare(app):
    app_id, version, sha256 = (app[key] for key in ("id", "version", "sha256"))
    folder = f"{app_id}-web-{version}"
    unpacked = DESTINATION / folder
    marker = unpacked / ".release-sha256"
    if marker.is_file() and marker.read_text() == sha256 and (unpacked / "index.html").is_file():
        return

    archive = CACHE / f"{folder}.zip"
    if not archive.is_file() or digest(archive) != sha256:
        url = f"https://github.com/storytold/{app_id}/releases/download/v{version}/{archive.name}"
        with tempfile.TemporaryDirectory(dir=CACHE) as staging:
            downloaded = Path(staging) / archive.name
            with urllib.request.urlopen(url, timeout=60) as response, downloaded.open("wb") as stream:
                shutil.copyfileobj(response, stream)
            if digest(downloaded) != sha256:
                raise ValueError(f"{archive.name} SHA-256 checksum mismatch")
            downloaded.replace(archive)

    with tempfile.TemporaryDirectory(dir=DESTINATION) as staging, zipfile.ZipFile(archive) as package:
        for name in package.namelist():
            path = PurePosixPath(name)
            if not path.parts or path.parts[0] != folder or ".." in path.parts:
                raise ValueError(f"Unexpected path in {archive.name}: {name}")
        package.extractall(staging)
        extracted = Path(staging) / folder
        if not (extracted / "index.html").is_file():
            raise ValueError(f"{archive.name} does not contain index.html")
        (extracted / marker.name).write_text(sha256)
        if unpacked.exists():
            shutil.rmtree(unpacked)
        extracted.replace(unpacked)
    print(f"{app_id} {version} hazır", flush=True)


if __name__ == "__main__":
    CACHE.mkdir(parents=True, exist_ok=True)
    DESTINATION.mkdir(parents=True, exist_ok=True)
    catalog = json.loads((ROOT / "craft-apps.json").read_text())
    with concurrent.futures.ThreadPoolExecutor() as pool:
        list(pool.map(prepare, (app for app in catalog if app.get("source") != "local")))
