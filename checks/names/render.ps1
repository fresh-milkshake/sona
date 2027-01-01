# Windows PowerShell 5.1. Use only installed voices. Never play audio.
param([Parameter(Mandatory=$true)][string]$JobDir)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$type = [Windows.Media.SpeechSynthesis.SpeechSynthesizer,Windows.Media.SpeechSynthesis,ContentType=WindowsRuntime]
$audioType = [Windows.Media.SpeechSynthesis.SpeechSynthesisStream,Windows.Media.SpeechSynthesis,ContentType=WindowsRuntime]
$asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {
    $_.Name -eq 'AsTask' -and $_.IsGenericMethodDefinition -and
    $_.GetParameters().Length -eq 1 -and $_.GetGenericArguments().Length -eq 1 -and
    $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1'
}
$method = $asTask.MakeGenericMethod($audioType)
$voices = @{}
foreach ($v in $type::AllVoices) {
    if ($v.Language -eq 'ru-RU') { $voices[$v.DisplayName] = $v }
}
$speaker = [Activator]::CreateInstance($type)
try {
    $queue = Get-Content -Raw -Encoding UTF8 -LiteralPath (Join-Path $JobDir 'queue.json') | ConvertFrom-Json
    foreach ($row in $queue) {
        if ($row.id -notmatch '^(train|test|negative)-[0-9]+$') { throw 'Invalid clip ID' }
        if (!$voices.ContainsKey($row.voice)) { throw "Local Russian voice unavailable: $($row.voice)" }
        $speaker.Voice = $voices[$row.voice]
        $op = $speaker.SynthesizeTextToStreamAsync([string]$row.spoken)
        $result = $method.Invoke($null, @($op)).GetAwaiter().GetResult()
        $stream = [System.IO.WindowsRuntimeStreamExtensions]::AsStreamForRead($result)
        try {
            $f = [IO.File]::Open((Join-Path $JobDir ($row.id + '.wav')), [IO.FileMode]::CreateNew)
            try { $stream.CopyTo($f) } finally { $f.Dispose() }
        } finally { $stream.Dispose() }
    }
} finally { $speaker.Dispose() }
