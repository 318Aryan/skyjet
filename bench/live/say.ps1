# Speaks the requests of tasks.mjs with the Windows voices, one after the other, into <folder>\<number>.wav. SYNTHETIC: clearer than people are.
param([string]$Folder)
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Media.SpeechSynthesis.SpeechSynthesizer, Windows.Media.SpeechSynthesis, ContentType = WindowsRuntime]
$asTask = [WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' }
$s = New-Object Windows.Media.SpeechSynthesis.SpeechSynthesizer
$voices = 'Heera', 'Ravi', 'Mark' | ForEach-Object { $n = $_; [Windows.Media.SpeechSynthesis.SpeechSynthesizer]::AllVoices | Where-Object DisplayName -eq "Microsoft $n" }
$i = 0
foreach ($line in [IO.File]::ReadAllLines("$Folder\say.txt")) {
  $s.Voice = $voices[$i % $voices.Count]
  $task = $asTask.MakeGenericMethod([Windows.Media.SpeechSynthesis.SpeechSynthesisStream]).Invoke($null, @($s.SynthesizeTextToStreamAsync($line)))
  $f = [IO.File]::Create("$Folder\$i.wav"); [IO.WindowsRuntimeStreamExtensions]::AsStreamForRead($task.Result).CopyTo($f); $f.Close(); $i++
}
