"""Play the first mystery end to end through the native text interface."""
# Native stdio smoke test for `main.roc`/`build.sh` on `../roc-stdio/platform.roc`;
# invokes no Wasm guest ABI exports (see `../roc-world/ABI.md` for Wasm32 ABI v1).
from pathlib import Path
import re
import subprocess
import sys

native = Path(sys.argv[1]).resolve(strict=True)
commands = (
    "help", "clues", "read watch", "read register", "read ribbon", "read key",
    "read unknown", "options", "submit", "set mara gallery note", "set orin loft key",
    "set rhea loft ribbon", "set rhea dock ribbon", "submit", "clear orin", "set mara loft note",
    "set orin gallery key", "submit", "clear rhea", "restart", "quit",
)
run = subprocess.run(
    [str(native)], input="\n".join(commands) + "\n",
    check=True, capture_output=True, text=True, timeout=20,
)
frames = [part.splitlines() for part in re.split(r"(?m)(?=^ARCHIVIST )", run.stdout)
          if part.startswith("ARCHIVIST ")]
assert len(frames) == len(commands) + 1 and all(len(f) == 3 for f in frames), frames
assert frames[0][:2] == ["ARCHIVIST investigating", "mara=- orin=- rhea=-"], frames
assert frames[2][-1] == "CLUES watch register ribbon key", frames
assert all(word in frames[i][-1] for i, word in [(3, "loft"), (4, "dock"), (5, "ribbon"), (6, "key")]), frames
assert frames[7][-1] == "ERROR unknown clue" and "gallery" in frames[8][-1], frames
assert frames[9][-1].startswith("Assign each person"), frames
assert frames[12][:-1] == frames[11][:-1] and "already assigned" in frames[12][-1], frames
assert frames[14][-1] == "CONTRADICTION watch; read that clue again.", frames
assert frames[18][:2] == ["ARCHIVIST solved", "mara=loft/note orin=gallery/key rhea=dock/ribbon"], frames
assert frames[19][:-1] == frames[18][:-1] and frames[19][-1].startswith("Case closed"), frames
assert frames[20] == frames[0] and frames[21][-1] == "BYE archivists-conspiracy", frames
print("ID_ARCHIVISTS_NATIVE_CASE_OK")

commands = ("set mara gallery note", "save", "restart", "load AC1:folio:gn,--,--:0",
            "set orin loft key", "set rhea dock ribbon", "submit",
            "load AC1:folio:gn,lk,dr:1", "load AC2:folio:ln,gk,dr:1", "save",
            "load AC1:folio:ln,gk,dr:1", "save", "clear rhea", "restart",
            "load AC1:folio:--,--,--:0", "save", "quit")
run = subprocess.run([str(native)], input="\n".join(commands) + "\n",
                     check=True, capture_output=True, text=True, timeout=20)
saved = [part.splitlines() for part in re.split(r"(?m)(?=^ARCHIVIST )", run.stdout)
         if part.startswith("ARCHIVIST ")]
assert len(saved) == len(commands) + 1 and all(len(f) == 3 for f in saved), saved
assert saved[2][-1] == "SAVE AC1:folio:gn,--,--:0" and saved[3] == frames[0], saved
assert saved[4][:-1] == saved[1][:-1] and saved[4][-1] == "LOADED AC1", saved
assert saved[7][-1] == "CONTRADICTION watch; read that clue again.", saved
assert all(f[:-1] == saved[7][:-1] and f[-1] == "ERROR invalid AC1 checkpoint" for f in saved[8:10]), saved
assert saved[10][-1] == "SAVE AC1:folio:gn,lk,dr:0", saved
assert saved[11][:-1] == frames[18][:-1] and saved[12][-1] == "SAVE AC1:folio:ln,gk,dr:1", saved
assert saved[13][:-1] == saved[11][:-1] and saved[13][-1].startswith("Case closed"), saved
assert saved[14] == frames[0] and saved[15][:-1] == frames[0][:-1], saved
assert saved[16][-1] == "SAVE AC1:folio:--,--,--:0", saved
print("ID_ARCHIVISTS_NATIVE_NOTEBOOK_OK")

commands = ("set mara loft note", "cases", "seal", "clues", "read tavi-route",
            "set ivo vault map", "set nera roof lens", "set sol archive seal", "set tavi cellar chalk",
            "submit", "clear sol", "set nera roof seal", "set sol archive lens", "submit",
            "folio", "save", "seal", "save", "restart", "folio", "save", "quit")
run = subprocess.run([str(native)], input="\n".join(commands) + "\n",
                     check=True, capture_output=True, text=True, timeout=20)
second = [part.splitlines() for part in re.split(r"(?m)(?=^ARCHIVIST )", run.stdout)
          if part.startswith("ARCHIVIST ")]
assert len(second) == len(commands) + 1 and all(len(f) == 3 for f in second), second
assert second[2][-1].startswith("CASES folio:") and second[3][0] == "ARCHIVIST seal investigating", second
assert second[4][-1] == "CLUES roof-watch tavi-route sol-note map-light chalk lens", second
assert "neither in the vault" in second[5][-1] and "CONTRADICTION lens" in second[10][-1], second
assert second[14][:2] == ["ARCHIVIST seal solved", "ivo=vault/map nera=roof/seal sol=archive/lens tavi=cellar/chalk"], second
assert second[15][:-1] == second[1][:-1] and second[16][-1] == "SAVE AC1:folio:ln,--,--:0", second
assert second[17][:-1] == second[14][:-1] and second[18][-1] == "SAVE AC1:seal:vm,rs,al,cc:1", second
assert second[19][:-1] == second[3][:-1] and second[21][-1] == second[16][-1], second
print("ID_ARCHIVISTS_NATIVE_SEAL_OK")

commands = ("set mara loft note", "seal", "set nera archive seal", "save", "restart",
            "load AC1:folio:ln,--,--:0", "load AC1:seal:--,as,--,--:0",
            "load AC1:seal:vm,as,rl,cc:1", "save", "load AC1:seal:vm,rs,al,cc:1",
            "clear nera", "folio", "save", "quit")
run = subprocess.run([str(native)], input="\n".join(commands) + "\n",
                     check=True, capture_output=True, text=True, timeout=20)
resume = [part.splitlines() for part in re.split(r"(?m)(?=^ARCHIVIST )", run.stdout)
          if part.startswith("ARCHIVIST ")]
assert len(resume) == len(commands) + 1 and all(len(f) == 3 for f in resume), resume
assert resume[4][-1] == "SAVE AC1:seal:--,as,--,--:0", resume
assert resume[6][:-1] == resume[5][:-1] and resume[6][-1] == "ERROR invalid AC1 checkpoint", resume
assert resume[7][:-1] == resume[4][:-1] and resume[7][-1] == "LOADED AC1", resume
assert resume[8][:-1] == resume[7][:-1] and resume[8][-1] == "ERROR invalid AC1 checkpoint", resume
assert resume[9] == resume[4], resume
assert resume[10][0] == "ARCHIVIST seal solved" and resume[11][:-1] == resume[10][:-1], resume
assert resume[13][-1] == "SAVE AC1:folio:ln,--,--:0", resume
print("ID_ARCHIVISTS_NATIVE_SEAL_RESUME_OK")

commands = ("set mara loft note", "seal", "set ivo vault map", "bell", "options", "read relief",
            "set edda dawn quill", "set faris midday compass", "set lio dusk clapper",
            "set uma midnight ledger", "submit", "clear faris", "set edda dawn compass",
            "set faris midday quill", "submit", "seal", "save", "folio", "save", "bell",
            "clear lio", "restart", "quit")
run = subprocess.run([str(native)], input="\n".join(commands) + "\n",
                     check=True, capture_output=True, text=True, timeout=20)
bell = [part.splitlines() for part in re.split(r"(?m)(?=^ARCHIVIST )", run.stdout)
        if part.startswith("ARCHIVIST ")]
assert len(bell) == len(commands) + 1 and all(len(f) == 3 for f in bell), bell
assert bell[4][0] == "ARCHIVIST bell investigating" and "WATCHES dawn midday dusk midnight" in bell[5][-1], bell
assert "relieved Lio on the very next watch" in bell[6][-1], bell
assert bell[11][-1] == "CONTRADICTION compass; read that clue again.", bell
assert bell[15][:2] == ["ARCHIVIST bell solved", "edda=dawn/compass faris=midday/quill lio=dusk/clapper uma=midnight/ledger"], bell
assert bell[17][-1] == "SAVE AC1:seal:vm,--,--,--:0" and bell[19][-1] == "SAVE AC1:folio:ln,--,--:0", bell
assert bell[20][:-1] == bell[15][:-1] and bell[21][-1].startswith("Case closed."), bell
assert bell[22][:-1] == bell[4][:-1] and bell[23][-1] == "BYE archivists-conspiracy", bell
print("ID_ARCHIVISTS_NATIVE_BELL_OK")

commands = ("set mara loft note", "seal", "set ivo vault map", "bell",
            "set faris dusk quill", "save", "restart", "load AC1:seal:vm,--,--,--:0",
            "load AC1:bell:--,uq,--,--:0", "load AC1:bell:dq,mc,ub,nl:1",
            "save", "load AC1:bell:dc,mq,ub,nl:1", "clear lio", "save",
            "seal", "save", "folio", "save", "quit")
run = subprocess.run([str(native)], input="\n".join(commands) + "\n",
                     check=True, capture_output=True, text=True, timeout=20)
bell_saved = [part.splitlines() for part in re.split(r"(?m)(?=^ARCHIVIST )", run.stdout)
              if part.startswith("ARCHIVIST ")]
assert len(bell_saved) == len(commands) + 1 and all(len(f) == 3 for f in bell_saved), bell_saved
assert bell_saved[6][-1] == "SAVE AC1:bell:--,uq,--,--:0", bell_saved
assert bell_saved[8][:-1] == bell_saved[7][:-1] and bell_saved[8][-1] == "ERROR invalid AC1 checkpoint", bell_saved
assert bell_saved[9][:-1] == bell_saved[6][:-1] and bell_saved[9][-1] == "LOADED AC1", bell_saved
assert bell_saved[10][:-1] == bell_saved[9][:-1] and bell_saved[10][-1] == "ERROR invalid AC1 checkpoint", bell_saved
assert bell_saved[11] == bell_saved[6] and bell_saved[12][0] == "ARCHIVIST bell solved", bell_saved
assert bell_saved[13][:-1] == bell_saved[12][:-1] and bell_saved[13][-1].startswith("Case closed."), bell_saved
assert bell_saved[14][-1] == "SAVE AC1:bell:dc,mq,ub,nl:1", bell_saved
assert bell_saved[16][-1] == "SAVE AC1:seal:vm,--,--,--:0" and bell_saved[18][-1] == "SAVE AC1:folio:ln,--,--:0", bell_saved
print("ID_ARCHIVISTS_NATIVE_BELL_RESUME_OK")

commands = ("bell", "timeline", "set uma midnight ledger", "set edda midday quill",
            "timeline", "save", "folio", "bell", "timeline", "restart", "timeline", "quit")
run = subprocess.run([str(native)], input="\n".join(commands) + "\n",
                     check=True, capture_output=True, text=True, timeout=20)
chronology = [part.splitlines() for part in re.split(r"(?m)(?=^ARCHIVIST )", run.stdout)
              if part.startswith("ARCHIVIST ")]
assert len(chronology) == len(commands) + 1 and all(len(f) == 3 for f in chronology), chronology
assert chronology[2][-1] == "TIMELINE dawn=- midday=- dusk=- midnight=-", chronology
assert chronology[5][:-1] == chronology[4][:-1], chronology
assert chronology[5][-1] == "TIMELINE dawn=- midday=edda/quill dusk=- midnight=uma/ledger", chronology
assert chronology[6][-1] == "SAVE AC1:bell:mq,--,--,nl:0", chronology
assert chronology[9] == chronology[5] and chronology[11] == chronology[2], chronology
print("ID_ARCHIVISTS_NATIVE_BELL_TIMELINE_OK")

def notebook_frames(commands):
    result = subprocess.run([str(native)], input="\n".join(commands) + "\n",
                            check=True, capture_output=True, text=True, timeout=20)
    return [part.splitlines() for part in re.split(r"(?m)(?=^ARCHIVIST )", result.stdout)
            if part.startswith("ARCHIVIST ")]

bundle = "ACA1|seal|AC1:folio:ln,--,--:0|AC1:seal:vm,rs,al,cc:1|AC1:bell:--,uq,--,--:0"
stored = notebook_frames(("set mara loft note", "bell", "set faris dusk quill", "seal",
                          "load AC1:seal:vm,rs,al,cc:1", "save all", "quit"))
assert stored[6][-1] == "SAVE ALL " + bundle, stored
malformed = (bundle.replace("|seal|", "|unknown|"),
             bundle.replace("AC1:bell", "AC1:folio"),
             bundle.replace("AC1:seal:vm,rs,al,cc:1", "AC1:seal:vm,rs,al,--:1"),
             bundle + "|extra", "X" * 180)
loaded = notebook_frames(("load all " + bundle,
                         *("load all " + value for value in malformed),
                         "save all", "bell", "save", "folio", "save", "seal", "clear ivo", "quit"))
assert loaded[1][0] == "ARCHIVIST seal solved" and loaded[1][-1] == "LOADED ACA1", loaded
for frame in loaded[2:7]:
    assert frame[:-1] == loaded[1][:-1] and frame[-1] == "ERROR invalid ACA1 bundle", frame
assert loaded[7][-1] == "SAVE ALL " + bundle, loaded
assert loaded[9][-1] == "SAVE AC1:bell:--,uq,--,--:0", loaded
assert loaded[11][-1] == "SAVE AC1:folio:ln,--,--:0", loaded
assert loaded[13][-1].startswith("Case closed."), loaded
print("ID_ARCHIVISTS_NATIVE_BUNDLE_OK")

progress = notebook_frames(("progress", "load all " + bundle, "progress", "bell", "progress",
                            "clear faris", "set edda dawn quill", "set faris midday compass",
                            "set lio dusk clapper", "set uma midnight ledger", "progress",
                            "submit", "progress", "restart", "progress", "quit"))
assert progress[1][-1] == "PROGRESS active=folio folio=0/3(open) seal=0/4(open) bell=0/4(open)", progress
assert progress[3][:-1] == progress[2][:-1], progress
assert progress[3][-1] == "PROGRESS active=seal folio=1/3(open) seal=4/4(closed) bell=1/4(open)", progress
assert progress[5][:-1] == progress[4][:-1], progress
assert progress[5][-1] == "PROGRESS active=bell folio=1/3(open) seal=4/4(closed) bell=1/4(open)", progress
assert progress[11][:-1] == progress[10][:-1], progress
assert progress[11][-1] == "PROGRESS active=bell folio=1/3(open) seal=4/4(closed) bell=4/4(review)", progress
assert progress[12][-1].startswith("CONTRADICTION ") and progress[13][-1] == progress[11][-1], progress
assert progress[15][-1] == "PROGRESS active=bell folio=1/3(open) seal=4/4(closed) bell=0/4(open)", progress
print("ID_ARCHIVISTS_NATIVE_PROGRESS_OK")
