# Where the test speech comes from

`fetch_audio.py` downloads the recordings; they are not in this repository.

| Set | Source | Licence |
|---|---|---|
| Indian English | [CMU ARCTIC](http://festvox.org/cmu_arctic/) | Free for any use |
| Hinglish | [OpenSLR 104](https://www.openslr.org/104/) | CC BY-SA 4.0 |
| Single words | [Google Speech Commands](http://download.tensorflow.org/data/speech_commands_test_set_v0.02.tar.gz) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| Conversation | [AMI Meeting Corpus](https://groups.inf.ed.ac.uk/ami/corpus/) | [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/) |
| Coughs, typing, other noise | [ESC-50](https://github.com/karolpiczak/ESC-50), only clips whose own Freesound licence is CC0 or CC BY | CC0 or CC BY |
| Read Hindi sentences (`hindi.py`) | [FLEURS](https://huggingface.co/datasets/google/fleurs), Hindi test set | CC BY 4.0 |
| Hindi commands (`hindi.py`) | Made with the Piper voice [`rohan`](https://huggingface.co/rhasspy/piper-voices/tree/main/hi/hi_IN/rohan/medium), trained on IIT Madras Indic TTS, COPYRIGHT 2016 TTS Consortium, TDIL, Meity | [IITM](https://www.iitm.ac.in/donlab/indictts/downloads/license.pdf), royalty-free |
| Commands | Made with Windows voices by `synth.ps1` | MIT, like this project |

The Hinglish transcripts inside `manifest.json` are taken from OpenSLR 104 and stay under
[CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). The conversation
transcripts in it are shortened from the AMI Meeting Corpus, under CC BY 4.0. They are used for measuring only and are not part of the app.
