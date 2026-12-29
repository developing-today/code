"""Verify the native MML exporter and MIDI file-writing CLI together."""
# Subprocess CLI smoke harness invoking `export.py` against the native
# `roc-stdio` binary; invokes no `roc_init`/`roc_update`/`roc_view` callbacks
# or Wasm32 guest ABI exports directly (see `../roc-stdio/platform.roc`,
# `../roc-stdio/README.md`, and `../roc-world/ABI.md`).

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

with TemporaryDirectory() as directory:
    path = Path(directory)
    source = path / "variable.mml"
    output = path / "variable.mid"
    source.write_text("t90 r8 t60 c8 t240 r8", encoding="utf-8")
    command = [sys.executable, str(exporter), str(source), str(output), "--binary", str(binary)]
    subprocess.run(command, check=True, capture_output=True, timeout=20)
    expected = bytes.fromhex("4d546864 00000006 0000 0001 0010 4d54726b 00000021"
                             " 00ff51030a2c2a 08ff51030f4240 00903c50"
                             " 08803c00 00ff510303d090 08ff2f00")
    assert output.read_bytes() == expected, output.read_bytes().hex()
    output = path / "bad.mid"
    command[3] = str(output)
    source.write_text("r8 t401 c", encoding="utf-8")
    invalid = subprocess.run(command, capture_output=True, timeout=20)
    assert invalid.returncode != 0 and b"invalid inline tempo at byte 4" in invalid.stderr, invalid
    assert not output.exists()
print("ID_MML_SOURCE_TEMPOS_OK")

with TemporaryDirectory() as directory:
    path = Path(directory)
    source = path / "tie.mml"
    target = path / "tie.mid"
    source.write_text("c8&t60 c8", encoding="utf-8")
    command = [sys.executable, str(exporter), str(source), str(target), "--binary", str(binary)]
    subprocess.run(command, check=True, capture_output=True, timeout=20)
    expected = bytes.fromhex("4d546864 00000006 0000 0001 0010 4d54726b 0000001a"
                             " 00ff510307a120 00903c50 08ff51030f4240 08803c00 00ff2f00")
    assert target.read_bytes() == expected, target.read_bytes().hex()
    command[3] = str(path / "bad.mid")
    source.write_text("c8&d8", encoding="utf-8")
    failed = subprocess.run(command, capture_output=True, timeout=20)
    assert failed.returncode and b"invalid tie at byte 2" in failed.stderr, failed
    assert not Path(command[3]).exists()
print("ID_MML_TIES_NATIVE_OK")

with TemporaryDirectory() as directory:
    path = Path(directory)
    source = path / "phrase.mml"
    output = path / "phrase.mid"
    source.write_text("c4 r8", encoding="utf-8")
    command = [sys.executable, str(exporter), str(source), str(output), "--binary", str(binary),
               "--repeat", "2", "--gap-ticks", "4"]
    subprocess.run(command, check=True, capture_output=True, timeout=20)
    expected = bytes.fromhex("4d546864 00000006 0000 0001 0010 4d54726b 0000001b"
                             " 00ff510307a120 00903c50 10803c00 0c903c50 10803c00 08ff2f00")
    assert output.read_bytes() == expected, output.read_bytes().hex()
    command[3] = str(path / "too-many-tempos.mid")
    source.write_text("r8 t90 c8", encoding="utf-8")
    command[-3] = "65"
    invalid = subprocess.run(command, capture_output=True, timeout=20)
    assert invalid.returncode and b"too many tempo changes" in invalid.stderr, invalid
    assert not Path(command[3]).exists()
    command[-3] = "2"
    source.write_text("c4 r8", encoding="utf-8")
    command[-1] = "12288"
    invalid = subprocess.run(command, capture_output=True, timeout=20)
    assert invalid.returncode and b"repeated phrase exceeds" in invalid.stderr, invalid
    assert not Path(command[3]).exists()
print("ID_MML_REPEAT_NATIVE_OK")

with TemporaryDirectory() as directory:
    path = Path(directory)
    source = path / "phrase.mml"
    output = path / "variable.mid"
    source.write_text("c8 t90 d8", encoding="utf-8")
    command = [sys.executable, str(exporter), str(source), str(output), "--binary", str(binary),
               "--repeat", "2", "--gap-ticks", "4"]
    subprocess.run(command, check=True, capture_output=True, timeout=20)
    # t=8 sets 90 BPM. It spans the four silent ticks until t=20 resets to 120.
    # At t=8/28, note-off precedes tempo change, which precedes note-on.
    expected = bytes.fromhex("4d546864 00000006 0000 0001 0010 4d54726b 00000040"
                             " 00ff510307a120 00903c50 08803c00 00ff51030a2c2a"
                             " 00903e50 08803e00 04ff510307a120 00903c50"
                             " 08803c00 00ff51030a2c2a 00903e50 08803e00 00ff2f00")
    assert output.read_bytes() == expected, output.read_bytes().hex()
print("ID_MML_VARIABLE_REPEAT_NATIVE_OK")

with TemporaryDirectory() as directory:
    path = Path(directory)
    source = path / "shift.mml"
    output = path / "shift.mid"
    source.write_text("c8 t90 d8", encoding="utf-8")
    command = [sys.executable, str(exporter), str(source), str(output), "--binary", str(binary),
               "--repeat", "2", "--gap-ticks", "4", "--transpose", "-12"]
    subprocess.run(command, check=True, capture_output=True, timeout=20)
    expected = bytes.fromhex("4d546864 00000006 0000 0001 0010 4d54726b 00000040"
                             " 00ff510307a120 00903050 08803000 00ff51030a2c2a"
                             " 00903250 08803200 04ff510307a120 00903050"
                             " 08803000 00ff51030a2c2a 00903250 08803200 00ff2f00")
    assert output.read_bytes() == expected, output.read_bytes().hex()
    command[3] = str(path / "outside.mid")
    command[-1] = "127"
    invalid = subprocess.run(command, capture_output=True, timeout=20)
    assert invalid.returncode and b"moves note 1 outside MIDI range" in invalid.stderr, invalid
    assert not Path(command[3]).exists()
    command[-1] = "-128"
    invalid = subprocess.run(command, capture_output=True, timeout=20)
    assert invalid.returncode and b"pitch shift must be between -127 and 127" in invalid.stderr, invalid
    assert not Path(command[3]).exists()
print("ID_MML_NATIVE_TRANSPOSE_OK")
