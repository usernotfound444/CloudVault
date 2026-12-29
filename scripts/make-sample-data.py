"""Create synthetic files for a local Storage Analyzer demonstration."""
import argparse
import csv
import random
import zipfile
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("destination", type=Path)
args = parser.parse_args()
args.destination.mkdir(parents=True, exist_ok=False)
rng = random.Random(42)
(args.destination / "Notes").mkdir()
(args.destination / "Media").mkdir()
(args.destination / "Notes" / "project-notes.md").write_text(
    "# Sample project\n\nThis synthetic file is safe to use in demonstrations.\n", encoding="utf-8"
)
with (args.destination / "Notes" / "measurements.csv").open("w", newline="", encoding="utf-8") as f:
    writer = csv.writer(f)
    writer.writerow(["sample", "value"])
    writer.writerows((i, rng.randrange(1000)) for i in range(12000))
for name, size in [("sample-clip.bin", 4 * 1024 * 1024), ("sample-frame.bin", 1024 * 1024)]:
    (args.destination / "Media" / name).write_bytes(rng.randbytes(size))
with zipfile.ZipFile(args.destination / "sample-archive.zip", "w", zipfile.ZIP_DEFLATED) as z:
    z.writestr("readme.txt", "Synthetic archive for CloudVault demonstrations.\n" * 2000)
