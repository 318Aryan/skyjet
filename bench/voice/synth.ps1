# Synthetic command clips from the local Windows voices (Heera and Ravi are en-IN). SYNTHETIC: easier than real speech.
# stops.txt: what stops or corrects a running task, and from line 16 on what only sounds like it.
# tune: Heera and Mark. held: Ravi and Zira, at other speeds, with phrases that tuning never sees.
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Media.SpeechSynthesis.SpeechSynthesizer, Windows.Media.SpeechSynthesis, ContentType = WindowsRuntime]
$asTask = [WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' }
$out = Join-Path $PSScriptRoot '..\audio\synthetic'; New-Item -ItemType Directory -Force $out | Out-Null
$rows = @()
foreach ($job in @('tune', 'Heera', 1.0, 'commands_tune'), @('tune', 'Mark', 1.1, 'commands_tune'), @('held', 'Ravi', 1.0, 'commands_held'), @('held', 'Zira', 1.2, 'commands_held'),
  @('tune', 'Heera', 1.0, 'stops'), @('tune', 'Mark', 1.1, 'stops'), @('held', 'Ravi', 1.0, 'stops'), @('held', 'Zira', 1.2, 'stops')) {
  $split, $name, $rate, $list = $job
  $set = if ($list -eq 'stops') { 'stops' } else { 'synthetic' }
  $prefix = if ($list -eq 'stops') { 'stops' } else { $split }
  $s = New-Object Windows.Media.SpeechSynthesis.SpeechSynthesizer
  $s.Voice = [Windows.Media.SpeechSynthesis.SpeechSynthesizer]::AllVoices | Where-Object DisplayName -eq "Microsoft $name"
  $s.Options.SpeakingRate = $rate
  $i = 0
  foreach ($line in [IO.File]::ReadAllLines("$PSScriptRoot\$list.txt")) {
    $task = $asTask.MakeGenericMethod([Windows.Media.SpeechSynthesis.SpeechSynthesisStream]).Invoke($null, @($s.SynthesizeTextToStreamAsync($line)))
    $f = [IO.File]::Create((Join-Path (Resolve-Path $out) "$($prefix)_$($name)_$i.wav")); [IO.WindowsRuntimeStreamExtensions]::AsStreamForRead($task.Result).CopyTo($f); $f.Close()
    $rows += [ordered]@{ file = "synthetic/$($prefix)_$($name)_$i.wav"; set = $set; split = $split; text = $line; speaker = $name }
    $i++
  }
}
[IO.File]::WriteAllText("$PSScriptRoot\manifest_synthetic.json", ($rows | ConvertTo-Json))
