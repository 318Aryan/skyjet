"""Fetch the openly licensed benchmark audio into bench/audio and write manifest rows. Run: python -I fetch_audio.py
Sources: CMU ARCTIC accented speakers (free licence, real Indian-English read speech), OpenSLR 104 Hindi-English test
(CC BY-SA 4.0, real Hinglish lecture speech), ESC-50 clips whose own Freesound licence is CC0 or CC BY."""
import json, os, re, subprocess, tarfile, urllib.request, wave
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(os.path.dirname(HERE), "audio")
get = lambda u: urllib.request.urlopen(u, timeout=60).read()

def save(url, path):
    if not os.path.exists(path):
        data = get(url)
        with open(path, "wb") as f: f.write(data)

rows, jobs = [], []
os.makedirs(f"{OUT}/arctic", exist_ok=True); os.makedirs(f"{OUT}/esc50", exist_ok=True); os.makedirs(f"{OUT}/hinglish", exist_ok=True)

def arctic(job):
    i, spk = job
    pack = f"{OUT}/arctic/{spk}.tar.bz2"
    save(f"http://festvox.org/cmu_arctic/packed/cmu_us_{spk}_arctic.tar.bz2", pack)
    found = []
    with tarfile.open(pack) as t:
        # Not every speaker's archive ships the prompts, so they come from ksp's; the sentence set is shared.
        for m in t:
            k = os.path.basename(m.name)[:-4]
            if m.name.endswith(".wav") and "/wav/" in m.name and re.fullmatch(r"arctic_a\d{4}", k) and 21 + i * 12 <= int(k[-4:]) < 33 + i * 12:
                f = f"arctic/{spk}_{k}.wav"
                with open(f"{OUT}/{f}", "wb") as o: o.write(t.extractfile(m).read())
                found.append(dict(file=f, set="arctic_indian_english", kind="real", text=PROMPTS[k], speaker=spk))
    return found

PROMPTS = dict(re.findall(r'\(\s*(arctic_\w+)\s+"(.*?)"\s*\)', get("http://festvox.org/cmu_arctic/cmu_arctic/cmu_us_ksp_arctic/etc/txt.done.data").decode("latin1")))
with ThreadPoolExecutor(5) as p:
    for r in p.map(arctic, enumerate(["ksp", "aup", "axb", "gka", "slp"])): rows += r

lic = get("https://raw.githubusercontent.com/karolpiczak/ESC-50/master/LICENSE").decode()
want = {"typing": "keyboard_typing", "cough": "coughing", "vacuum": "vacuum_cleaner", "click": "mouse_click", "laugh": "laughing", "knock": "door_wood_knock", "sneeze": "sneezing"}
for line in get("https://raw.githubusercontent.com/karolpiczak/ESC-50/master/meta/esc50.csv").decode().splitlines()[1:]:
    name, _, _, cat = line.split(",")[:4]
    label = next((a for a, b in want.items() if b == cat), None)
    m = re.search(re.escape(name[:name.rfind("-")]) + r"\.ogg\].*\[(.*?)\]", lic)
    if label and m and m[1] in ("CC0", "CC-BY") and sum(r["label"] == label for r in rows if "label" in r) < 8:
        f = f"esc50/{label}_{name}"
        jobs.append((f"https://raw.githubusercontent.com/karolpiczak/ESC-50/master/audio/{name}", f"{OUT}/{f}"))
        rows.append(dict(file=f, set="noise_real", kind="nonspeech", label=label, licence=m[1]))
with ThreadPoolExecutor(8) as p: list(p.map(lambda j: save(*j), jobs))

tgz = f"{OUT}/hinglish/test.tar.gz"
if not os.path.exists(tgz):
    subprocess.run(["curl", "-sfL", "-o", tgz, "https://openslr.trmal.net/resources/104/Hindi-English_test.tar.gz"], check=True)
with tarfile.open(tgz) as t:
    members = {m.name: m for m in t if m.isfile()}
    read = lambda end: t.extractfile(next(m for n, m in members.items() if n.endswith(end))).read().decode("utf8").splitlines()
    text = dict(l.split(None, 1) for l in read("transcripts/text") if " " in l)
    picked, seen = [], set()
    for l in read("transcripts/segments"):
        utt, rec, a, b = l.split(); a, b = float(a), float(b)
        # One clip per lecture, 3 to 8 s, and really code-switched.
        if rec not in seen and 3 < b - a < 8 and re.search(r"[a-zA-Z]{3}", text.get(utt, "")) and re.search(r"[\u0900-\u097f]", text.get(utt, "")):
            seen.add(rec); picked.append((utt, rec, a, b))
    for utt, rec, a, b in picked[:40]:
        f = f"hinglish/{utt}.wav"
        with wave.open(t.extractfile(next(m for n, m in members.items() if n.endswith(f"/{rec}.wav")))) as w:
            r = w.getframerate(); w.setpos(int(a * r)); pcm = w.readframes(int((b - a) * r)); p = w.getparams()
        with wave.open(f"{OUT}/{f}", "wb") as w: w.setparams(p); w.writeframes(pcm)
        rows.append(dict(file=f, set="slr104_hinglish", kind="real", text=text[utt].strip(), speaker=rec))

with open(f"{HERE}/manifest_real.json", "w", encoding="utf8") as f: json.dump(rows, f, ensure_ascii=False, indent=0)
print({s: sum(r["set"] == s for r in rows) for s in {r["set"] for r in rows}})
