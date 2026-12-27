# Synthetic command clips from the local Windows voices (Heera and Ravi are en-IN). SYNTHETIC: easier than real speech.
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Media.SpeechSynthesis.SpeechSynthesizer, Windows.Media.SpeechSynthesis, ContentType = WindowsRuntime]
$asTask = [WindowsRuntimeSystemExtensions].GetMethods() | Where-Object { $_.Name -eq 'AsTask' -and $_.IsGenericMethod -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' }
$out = Join-Path $PSScriptRoot '..\audio\synthetic'; New-Item -ItemType Directory -Force $out | Out-Null
$rows = @(); $lines = [IO.File]::ReadAllLines("$PSScriptRoot\commands.txt")
foreach ($name in 'Heera', 'Ravi', 'Mark') {
  $s = New-Object Windows.Media.SpeechSynthesis.SpeechSynthesizer
  $s.Voice = [Windows.Media.SpeechSynthesis.SpeechSynthesizer]::AllVoices | Where-Object DisplayName -eq "Microsoft $name"
  for ($i = 0; $i -lt $lines.Count; $i++) {
    $task = $asTask.MakeGenericMethod([Windows.Media.SpeechSynthesis.SpeechSynthesisStream]).Invoke($null, @($s.SynthesizeTextToStreamAsync($lines[$i])))
    $f = [IO.File]::Create((Join-Path (Resolve-Path $out) "$($name)_$i.wav")); [IO.WindowsRuntimeStreamExtensions]::AsStreamForRead($task.Result).CopyTo($f); $f.Close()
    $rows += [ordered]@{ file = "synthetic/$($name)_$i.wav"; set = 'synthetic_commands'; kind = 'synthetic'; text = $lines[$i]; speaker = $name }
  }
}
[IO.File]::WriteAllText("$PSScriptRoot\manifest_synthetic.json", ($rows | ConvertTo-Json))
