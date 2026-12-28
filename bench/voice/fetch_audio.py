"""Fetch openly licensed benchmark audio into bench/audio and write manifest.json. Run: python -I fetch_audio.py

Every row has a split. `tune` and `held` share no clip and no speaker, and noise clips no source recording. Sources, all
real recordings: CMU ARCTIC Indian speakers (free licence), OpenSLR 104 Hindi-English lectures (CC BY-SA 4.0), Google
Speech Commands test set (CC BY 4.0), AMI meetings (CC BY 4.0), ESC-50 clips whose own Freesound licence is CC0 or CC BY."""
import html, json, os, re, subprocess, tarfile, urllib.request, wave, zipfile, zlib
from concurrent.futures import ThreadPoolExecutor

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(os.path.dirname(HERE), "audio")
get = lambda u: urllib.request.urlopen(u, timeout=60).read()
rows = []

def pack(url, name):
    path = f"{OUT}/{name}"
    os.makedirs(os.path.dirname(path), exist_ok=True)
    if not os.path.exists(path):
        subprocess.run(["curl", "-sfL", "--retry", "3", "-o", path + ".part", url], check=True)
        os.replace(path + ".part", path)
    return path

def put(file, data):
    os.makedirs(os.path.dirname(f"{OUT}/{file}"), exist_ok=True)
    with open(f"{OUT}/{file}", "wb") as f: f.write(data)

# Read sentences, different ones for every speaker.
prompts = dict(re.findall(r'\(\s*(arctic_\w+)\s+"(.*?)"\s*\)', get("http://festvox.org/cmu_arctic/cmu_arctic/cmu_us_ksp_arctic/etc/txt.done.data").decode("latin1")))
def arctic(job):
    i, (spk, split, count) = job
    found = []
    with tarfile.open(pack(f"http://festvox.org/cmu_arctic/packed/cmu_us_{spk}_arctic.tar.bz2", f"arctic/{spk}.tar.bz2")) as t:
        for m in t:
            k = os.path.basename(m.name)[:-4]
            if m.name.endswith(".wav") and "/wav/" in m.name and re.fullmatch(r"arctic_a\d{4}", k) and 0 <= int(k[-4:]) - (201 + i * 20) < count:
                put(f"arctic/{spk}_{k}.wav", t.extractfile(m).read())
                found.append(dict(file=f"arctic/{spk}_{k}.wav", set="indian_english", split=split, text=prompts[k], speaker=spk))
    return found
with ThreadPoolExecutor(5) as p:
    for r in p.map(arctic, enumerate([("aup", "tune", 8), ("axb", "tune", 8), ("ksp", "tune", 8), ("gka", "held", 12), ("slp", "held", 12)])): rows += r

# Lectures: two code-switched segments per speaker, never the ones used before the split existed.
with tarfile.open(pack("https://openslr.trmal.net/resources/104/Hindi-English_test.tar.gz", "hinglish/test.tar.gz")) as t:
    members = {m.name: m for m in t if m.isfile()}
    read = lambda n: t.extractfile(members["test/transcripts/" + n]).read().decode("utf8").splitlines()
    text = dict(l.split(None, 1) for l in read("text") if " " in l)
    speaker = dict(l.split() for l in read("utt2spk"))
    order = sorted(set(speaker.values()))
    taken = {}
    for l in read("segments"):
        utt, rec, a, b = l.split(); a, b, who = float(a), float(b), speaker[utt]
        if a > 60 and 2.5 < b - a < 7 and re.search(r"[a-zA-Z]{3}", text.get(utt, "")) and re.search(r"[\u0900-\u097f]", text.get(utt, "")) and taken.get(who, 0) < 2:
            taken[who] = taken.get(who, 0) + 1
            with wave.open(t.extractfile(members[f"test/{rec}.wav"])) as w:
                rate = w.getframerate(); w.setpos(int(a * rate)); pcm = w.readframes(int((b - a) * rate)); params = w.getparams()
            with wave.open(f"{OUT}/hinglish/{utt}.wav", "wb") as w: w.setparams(params); w.writeframes(pcm)
            rows.append(dict(file=f"hinglish/{utt}.wav", set="hinglish", split=["tune", "held"][order.index(who) % 2], text=text[utt].strip(), speaker=who))

# One-second single words from many people, often on poor microphones. One clip per speaker.
with tarfile.open(pack("http://download.tensorflow.org/data/speech_commands_test_set_v0.02.tar.gz", "commands/test.tar.gz")) as t:
    seen, count = set(), {}
    for m in sorted((m for m in t if m.isfile()), key=lambda m: zlib.crc32(m.name.encode())):
        word, name = m.name.split("/")[-2:]
        who = name.split("_")[0]
        key = "stop" if word == "stop" else "word"
        split = ["tune", "held"][zlib.crc32(who.encode()) % 2]
        if word in ("stop", "left", "right", "yes", "no", "down", "go") and who not in seen and count.get((key, split), 0) < 24:
            seen.add(who); count[key, split] = count.get((key, split), 0) + 1
            put(f"commands/{word}_{name}", t.extractfile(m).read())
            rows.append(dict(file=f"commands/{word}_{name}", set="real_" + key, split=split, text=word, speaker=who))

# ESC-50 never spreads one source recording over two folds.
lic = get("https://raw.githubusercontent.com/karolpiczak/ESC-50/master/LICENSE").decode()
want = {"typing": "keyboard_typing", "cough": "coughing", "fan": "vacuum_cleaner", "click": "mouse_click", "laugh": "laughing", "knock": "door_wood_knock", "sneeze": "sneezing"}
noise = []
for line in get("https://raw.githubusercontent.com/karolpiczak/ESC-50/master/meta/esc50.csv").decode().splitlines()[1:]:
    name, fold, _, cat = line.split(",")[:4]
    label, split = next((a for a, b in want.items() if b == cat), None), "tune" if int(fold) <= 3 else "held"
    m = re.search(re.escape(name[:name.rfind("-")]) + r"\.ogg\].*\[(.*?)\]", lic)
    if label and m and m[1] in ("CC0", "CC-BY") and sum(r["label"] == label and r["split"] == split for r in noise) < 8:
        noise.append(dict(file=f"esc50/{name}", set="noise", split=split, label=label, licence=m[1]))
with ThreadPoolExecutor(8) as p: list(p.map(lambda r: os.path.exists(f"{OUT}/{r['file']}") or put(r["file"], get("https://raw.githubusercontent.com/karolpiczak/ESC-50/master/audio/" + r["file"][6:])), noise))
rows += noise

# Free conversation from native Hindi, Tamil and Telugu speakers, each on a headset: their busiest 8 minutes of a meeting, with the
# time of every word and whether a sentence ends there. Shows how often a pause in mid-sentence gets taken for the end.
AMI = "https://groups.inf.ed.ac.uk/ami/AMICorpus"
with zipfile.ZipFile(pack(AMI + "Annotations/ami_public_manual_1.6.2.zip", "ami/annotations.zip")) as z:
    for meeting, agent, channel, who, split in [("IS1000b", "C", 2, "MIO050", "tune"), ("IS1004c", "C", 2, "MIO022", "tune"), ("IS1007d", "D", 3, "MIO072", "tune"),
            ("IS1008b", "A", 0, "MIO086", "held"), ("IS1009c", "C", 2, "FIO084", "held"), ("ES2005c", "B", 1, "MEO020", "held")]:
        file, said = f"ami/{meeting}_{who}.wav", []
        for t in re.finditer(r'<w [^>]*?starttime="([\d.]+)" endtime="([\d.]+)"([^>]*)>([^<]*)', z.read(f"words/{meeting}.{agent}.words.xml").decode("latin1")):
            if "punc=" not in t[3]: said.append([float(t[1]), float(t[2]), False, html.unescape(t[4])])
            elif said and t[4] in ".?!": said[-1][2] = True
        begin = max(range(0, int(said[-1][1]), 30), key=lambda b: sum(b < w[0] < b + 478 for w in said))
        said = [[round(a - begin, 2), round(b - begin, 2), end, word] for a, b, end, word in said if begin < a and b < begin + 478]
        if not os.path.exists(f"{OUT}/{file}"):
            first = 44 + begin * 32000
            raw = subprocess.run(["curl", "-sfL", "--retry", "20", "--retry-all-errors", "--retry-delay", "3", "-r", f"{first}-{first + 480 * 32000 - 1}", f"{AMI}Mirror/amicorpus/{meeting}/audio/{meeting}.Headset-{channel}.wav"], check=True, stdout=subprocess.PIPE).stdout
            with wave.open(f"{OUT}/{file}", "wb") as w: w.setparams((1, 2, 16000, 0, "NONE", "")); w.writeframes(raw)
        rows.append(dict(file=file, set="meeting", split=split, speaker=who, said=said))

with open(f"{HERE}/manifest.json", "w", encoding="utf8") as f: json.dump(rows, f, ensure_ascii=False, indent=0)
print({k: sum((r["set"], r["split"]) == k for r in rows) for k in sorted({(r["set"], r["split"]) for r in rows})})
