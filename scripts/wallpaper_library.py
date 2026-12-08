#!/usr/bin/env python3
"""Audit, repair, and extend the installed Dynamite wallpaper library."""

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import time

from PIL import Image, ImageDraw, ImageFile, ImageOps


ImageFile.LOAD_TRUNCATED_IMAGES = False
THUMB_SIZES = ((154, 96), (225, 138))
WALLPAPER_NAME = re.compile(r"wallhaven-([a-z0-9]{6})\.(jpg|png)\Z")
MAX_JPEG_PIXELS = 24 * 1024 * 1024


def atomic_write(path, data, mode=0o644):
    path.parent.mkdir(parents=True, exist_ok=True)
    descriptor, temporary = tempfile.mkstemp(prefix=f".{path.name}-", dir=path.parent)
    temporary = Path(temporary)
    try:
        with os.fdopen(descriptor, "wb") as output:
            output.write(data)
            output.flush()
            os.fsync(output.fileno())
        temporary.chmod(path.stat().st_mode & 0o777 if path.exists() else mode)
        temporary.replace(path)
    finally:
        temporary.unlink(missing_ok=True)


def write_json(path, value):
    mode = path.stat().st_mode & 0o777 if path.exists() else 0o644
    atomic_write(
        path, (json.dumps(value, indent=2, ensure_ascii=True) + "\n").encode(), mode
    )


def validate_image(path):
    with Image.open(path) as image:
        image.verify()
    with Image.open(path) as image:
        if image.format not in ("JPEG", "PNG"):
            raise ValueError(f"unsupported image format: {image.format}")
        image.load()
        return image.size


def thumbnail_bytes(path):
    result = {}
    with Image.open(path) as original:
        original.load()
        original = ImageOps.exif_transpose(original).convert("RGB")
        for width, height in THUMB_SIZES:
            image = ImageOps.fit(original, (width, height), Image.Resampling.LANCZOS)
            mask = Image.new("L", (width, height))
            ImageDraw.Draw(mask).rounded_rectangle(
                (0, 0, width - 1, height - 1), radius=12, fill=255
            )
            image.putalpha(mask)
            result[width] = image.tobytes()
    return result


class Wallhaven:
    def __init__(self, allow_known_tags=False):
        self.last_api_call = 0
        self.allow_known_tags = allow_known_tags

    def info(self, wallpaper_id):
        if not re.fullmatch(r"[a-z0-9]{6}", wallpaper_id):
            raise ValueError(f"invalid Wallhaven ID: {wallpaper_id}")
        time.sleep(max(0, 1.5 - (time.monotonic() - self.last_api_call)))
        self.last_api_call = time.monotonic()
        response = subprocess.run(
            self.curl_args() + [f"https://wallhaven.cc/api/v1/w/{wallpaper_id}"],
            check=True, capture_output=True,
        )
        data = json.loads(response.stdout)["data"]
        if data["id"] != wallpaper_id:
            raise ValueError("Wallhaven returned a different image")
        if data["purity"] != "sfw":
            raise ValueError(f"{wallpaper_id} is not SFW")
        blocked_tags = {
            "women", "woman", "female", "girls", "body", "big boobs", "huge breasts",
            "big breasts", "cleavage", "nsfw", "nude", "naked", "watermarked",
            "watermark", "ai generated", "ai art",
        }
        tags = [tag["name"].lower() for tag in data.get("tags", [])]
        if not self.allow_known_tags and blocked_tags.intersection(tags):
            raise ValueError(f"{wallpaper_id} has unsuitable or watermarked tags")
        extension = {"image/jpeg": "jpg", "image/png": "png"}[data["file_type"]]
        filename = f"wallhaven-{wallpaper_id}.{extension}"
        expected_url = f"https://w.wallhaven.cc/full/{wallpaper_id[:2]}/{filename}"
        if data["path"] != expected_url:
            raise ValueError(f"unexpected image URL: {data['path']}")
        return data

    @staticmethod
    def curl_args():
        return [
            "curl", "--fail", "--silent", "--show-error", "--location",
            "--retry", "3", "--retry-all-errors", "--connect-timeout", "10",
            "--max-time", "120",
        ]

    def download(self, data, destination):
        destination.parent.mkdir(parents=True, exist_ok=True)
        descriptor, temporary = tempfile.mkstemp(
            prefix=f".{destination.name}-", dir=destination.parent
        )
        os.close(descriptor)
        temporary = Path(temporary)
        try:
            subprocess.run(
                self.curl_args() + ["--output", str(temporary), data["path"]],
                check=True,
            )
            if temporary.stat().st_size != data["file_size"]:
                raise ValueError(f"incomplete download: {destination.name}")
            dimensions = validate_image(temporary)
            if dimensions != (data["dimension_x"], data["dimension_y"]):
                raise ValueError(f"incorrect dimensions: {destination.name}")
            if destination.suffix == ".jpg" and dimensions[0] * dimensions[1] > MAX_JPEG_PIXELS:
                raise ValueError(f"JPEG exceeds the island's 24 MP decode cap: {destination.name}")
            with temporary.open("rb") as downloaded:
                os.fsync(downloaded.fileno())
            temporary.chmod(0o644)
            temporary.replace(destination)
        finally:
            temporary.unlink(missing_ok=True)


class Library:
    def __init__(self, root):
        self.root = root
        self.manifest = json.loads((root / "themes.json").read_text())
        provenance = root / "sources.json"
        self.sources = json.loads(provenance.read_text()) if provenance.exists() else {}
        self.backup = root / "backups" / time.strftime("%Y%m%d-%H%M%S")

    def entries(self):
        for theme, definition in self.manifest["themes"].items():
            for filename in definition["wallpapers"]:
                if not WALLPAPER_NAME.fullmatch(filename):
                    raise ValueError(f"invalid wallpaper filename: {filename}")
                yield theme, filename

    def preserve(self, path):
        backup = self.backup / path.relative_to(self.root)
        if path.exists() and not backup.exists():
            backup.parent.mkdir(parents=True, exist_ok=True)
            shutil.copy2(path, backup)

    def audit(self):
        problems = {}
        count = 0
        for theme, filename in self.entries():
            count += 1
            errors = []
            try:
                validate_image(self.root / "images" / filename)
            except (OSError, ValueError, SyntaxError) as error:
                errors.append(f"image: {error}")
            for width, height in THUMB_SIZES:
                thumb = self.root / "thumbs" / f"{Path(filename).stem}-{width}.rgba"
                if not thumb.exists() or thumb.stat().st_size != width * height * 4:
                    errors.append(f"missing or invalid {width}px thumbnail")
            if errors:
                problems[filename] = errors
                print(f"BROKEN {theme}/{filename}: {'; '.join(errors)}", flush=True)
        print(f"Audited {count} wallpapers: {len(problems)} broken", flush=True)
        return problems

    def rebuild_thumbs(self, filename):
        image = self.root / "images" / filename
        for width, data in thumbnail_bytes(image).items():
            thumb = self.root / "thumbs" / f"{image.stem}-{width}.rgba"
            self.preserve(thumb)
            atomic_write(thumb, data)

    def record_source(self, theme, filename, data):
        self.preserve(self.root / "sources.json")
        self.sources[filename] = {
            "theme": theme,
            "id": data["id"],
            "url": data["url"],
            "path": data["path"],
            "file_size": data["file_size"],
            "resolution": data["resolution"],
            "purity": data["purity"],
            "tags": [tag["name"] for tag in data.get("tags", [])],
            "verified_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        }
        write_json(self.root / "sources.json", self.sources)

    def repair(self, client, rebuild_all=False):
        problems = self.audit()
        for theme, filename in self.entries():
            if filename in problems:
                if any(error.startswith("image:") for error in problems[filename]):
                    data = client.info(WALLPAPER_NAME.fullmatch(filename)[1])
                    if Path(data["path"]).name != filename:
                        raise ValueError(f"Wallhaven changed the format of {filename}")
                    destination = self.root / "images" / filename
                    self.preserve(destination)
                    client.download(data, destination)
                    self.record_source(theme, filename, data)
                self.rebuild_thumbs(filename)
                print(f"REPAIRED {theme}/{filename}", flush=True)
            elif rebuild_all:
                self.rebuild_thumbs(filename)

    def add(self, client, additions):
        known_themes = self.manifest["themes"]
        unknown = set(additions) - set(known_themes)
        if unknown:
            raise ValueError(f"unknown themes: {sorted(unknown)}")
        existing_ids = {WALLPAPER_NAME.fullmatch(name)[1] for _, name in self.entries()}
        staged = []
        staged_ids = set()
        for theme, wallpaper_ids in additions.items():
            for wallpaper_id in wallpaper_ids:
                if wallpaper_id in existing_ids or wallpaper_id in staged_ids:
                    continue
                data = client.info(wallpaper_id)
                if data["dimension_x"] < 1920 or data["dimension_y"] < 1080:
                    raise ValueError(f"{wallpaper_id} is below desktop resolution")
                if data["dimension_x"] < data["dimension_y"]:
                    raise ValueError(f"{wallpaper_id} is not landscape")
                filename = Path(data["path"]).name
                destination = self.root / "images" / filename
                self.preserve(destination)
                client.download(data, destination)
                self.rebuild_thumbs(filename)
                self.record_source(theme, filename, data)
                staged.append((theme, filename, wallpaper_id))
                staged_ids.add(wallpaper_id)
                print(f"ADDED {theme}/{filename}", flush=True)
        for theme, filename, wallpaper_id in staged:
            known_themes[theme]["wallpapers"].append(filename)
            existing_ids.add(wallpaper_id)
        self.preserve(self.root / "themes.json")
        write_json(self.root / "themes.json", self.manifest)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--library", type=Path,
        default=Path.home() / ".config/dynamite-rust/library",
    )
    parser.add_argument("--repair", action="store_true")
    parser.add_argument("--rebuild-thumbs", action="store_true")
    parser.add_argument("--add", type=Path, help="JSON mapping existing themes to Wallhaven IDs")
    args = parser.parse_args()
    if args.rebuild_thumbs and not args.repair:
        parser.error("--rebuild-thumbs requires --repair")
    library = Library(args.library)
    client = Wallhaven(allow_known_tags=args.repair)
    if args.repair:
        library.repair(client, args.rebuild_thumbs)
    if args.add:
        library.add(client, json.loads(args.add.read_text()))
    return bool(library.audit())


if __name__ == "__main__":
    raise SystemExit(main())
