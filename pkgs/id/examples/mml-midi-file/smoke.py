"""Verify the native MML exporter and MIDI file-writing CLI together."""

from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

binary = Path(sys.argv[1]).resolve(strict=True)
exporter = Path(__file__).with_name("export.py")

with TemporaryDirectory() as directory:
    path = Path(directory)
    source = path / "sample.mml"
    output = path / "sample.mid"
    source.write_text("r8\nc4 r8\n", encoding="utf-8")
    command = [sys.executable, str(exporter), str(source), str(output), "--binary", str(binary)]
    subprocess.run(command, check=True, capture_output=True, timeout=20)
    data = output.read_bytes()
    expected = bytes.fromhex("4d546864 00000006 0000 0001 0010 4d54726b 00000013"
                            " 00ff510307a120 08903c50 10803c00 08ff2f00")
    assert data == expected, data.hex()
    duplicate = subprocess.run(command, capture_output=True, timeout=20)
    assert duplicate.returncode != 0 and output.read_bytes() == expected, duplicate.stderr
    source.write_text("o9c", encoding="utf-8")
    invalid_path = path / "invalid.mid"
    command[3] = str(invalid_path)
    invalid = subprocess.run(command, capture_output=True, timeout=20)
    assert invalid.returncode != 0 and b"invalid octave at byte 1" in invalid.stderr, invalid
    assert not invalid_path.exists()
print("ID_MML_MIDI_FILE_OK")
