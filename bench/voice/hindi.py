"""Make the clips for examples/bench_hindi.rs in bench/audio/hindi. Run in an environment with `pip install piper-tts`:
python -I hindi.py

SYNTHETIC: the commands of crates/skyfall-brain/tests/speech_*.tsv, Devanagari by Piper's `rohan`, Latin script by Windows'
Heera and Ravi, who read Hindi words with English rules. REAL: read sentences from FLEURS. Sources: SOURCES.md."""
import io, os, subprocess, tarfile, urllib.request, wave

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(os.path.dirname(HERE), "audio", "hindi")
os.makedirs(OUT, exist_ok=True)
os.chdir(OUT)
get = lambda u: urllib.request.urlopen(u, timeout=60).read()
def put(name, lines):
    with open(name, "w", encoding="utf8", newline="\n") as f: f.write("\n".join(lines))
def lines(name): return open(name, encoding="utf8").read().split("\n")

for split in ("dev", "heldout"):
    rows = [l.split("\t") for l in lines(f"{HERE}/../../crates/skyfall-brain/tests/speech_{split}.tsv") if l and l[0] != "#"]
    for kind in ("hinglish", "devanagari"):
        put(f"{kind}_{split}.txt", [r[2] for r in rows if r[0] == kind])
        put(f"{kind}_{split}.want", [r[1] for r in rows if r[0] == kind])
stop = {"रुको": "stop", "रुक जाओ": "stop", "रुकिए": "stop", "रोको": "stop", "बस": "stop", "बंद करो": "stop", "हाँ": "approve", "नहीं": "deny", "ठीक है": "approve", "रद्द करो": "stop", "रुको रुको": "stop", "मत करो": "deny"}
put("stop_heldout.txt", stop); put("stop_heldout.want", [f"control:{v}" for v in stop.values()])

if not os.path.isdir("fleurs"):
    base = "https://huggingface.co/datasets/google/fleurs/resolve/main/data/hi_in/"
    with open("fleurs.tsv", "wb") as f: f.write(get(base + "test.tsv"))
    with tarfile.open(fileobj=io.BytesIO(get(base + "audio/test.tar.gz"))) as t:
        os.mkdir("fleurs")
        for m in t:
            if m.isfile():
                with open("fleurs/" + os.path.basename(m.name), "wb") as f: f.write(t.extractfile(m).read())

for ext in ("onnx", "onnx.json"):
    if not os.path.exists("rohan." + ext):
        with open("rohan." + ext, "wb") as f: f.write(get(f"https://huggingface.co/rhasspy/piper-voices/resolve/main/hi/hi_IN/rohan/medium/hi_IN-rohan-medium.{ext}"))
from piper import PiperVoice, SynthesisConfig
rohan = PiperVoice.load("rohan.onnx")
for name, voice, scale in (("devanagari_dev", "rohan", 1.0), ("devanagari_heldout", "rohan", 0.9), ("stop_heldout", "r0", 0.85), ("stop_heldout", "r1", 1.0), ("stop_heldout", "r2", 1.2)):
    for i, line in enumerate(lines(name + ".txt")):
        with wave.open(f"{name}_{voice}_{i}.wav", "wb") as w: rohan.synthesize_wav(line, w, syn_config=SynthesisConfig(length_scale=scale, noise_scale=0.5, noise_w_scale=0.333))

subprocess.run(["powershell", "-NoProfile", "-Command", r"""
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Media.SpeechSynthesis.SpeechSynthesizer, Windows.Media.SpeechSynthesis, ContentType = WindowsRuntime]
$asTask = [WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' }
foreach ($split in 'dev', 'heldout') { foreach ($name in 'Heera', 'Ravi') {
  $s = New-Object Windows.Media.SpeechSynthesis.SpeechSynthesizer
  $s.Voice = [Windows.Media.SpeechSynthesis.SpeechSynthesizer]::AllVoices | Where-Object DisplayName -eq "Microsoft $name"
  $i = 0
  foreach ($line in [IO.File]::ReadAllLines("$PWD\hinglish_$split.txt")) {
    $r = $asTask.MakeGenericMethod([Windows.Media.SpeechSynthesis.SpeechSynthesisStream]).Invoke($null, @($s.SynthesizeTextToStreamAsync($line))).Result
    $f = [IO.File]::Create("$PWD\hinglish_$($split)_$($name)_$i.wav"); [IO.WindowsRuntimeStreamExtensions]::AsStreamForRead($r).CopyTo($f); $f.Close(); $i++
  }
} }"""], check=True)
print(len([f for f in os.listdir(".") if f.endswith(".wav")]), "clips")
