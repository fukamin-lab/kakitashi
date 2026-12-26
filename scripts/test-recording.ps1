# SPDX-License-Identifier: Apache-2.0
# Run from the repository root in PowerShell. No user media or desktop input.
$ErrorActionPreference = 'Stop'
$vs = & "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
$vc = Join-Path $vs 'VC\Auxiliary\Build\vcvars64.bat'
$dir = Join-Path (Get-Location) ("target\record-tests\" + [guid]::NewGuid().ToString('N'))
[void][IO.Directory]::CreateDirectory($dir)
function Build-RecordingTest([string]$name) {
    $source = "crates\app\record\$name" + "_test.cpp"
    cmd.exe /d /c "call `"$vc`" >nul && cl /nologo /EHsc /utf-8 /std:c++17 /O2 /MT /Fo:`"$dir\$name.obj`" /Fe:`"$dir\$name.exe`" $source user32.lib gdi32.lib ole32.lib uuid.lib winmm.lib"
    if ($LASTEXITCODE) {throw "Build failed: $name"}
}
function Test-RecordingFile($mode, $inputFile, $outputFile, $expected=0) {
    & "$dir\encoder.exe" $mode "$dir\$inputFile.mp4" "$dir\$outputFile.mp4"
    if ($LASTEXITCODE -ne $expected) {throw "Encoder test failed: $mode"}
}
Build-RecordingTest encoder
Test-RecordingFile h fragments ordinary
Test-RecordingFile s software sw-final
Test-RecordingFile x interrupted unused 23
Test-RecordingFile r interrupted recovered
$bytes = [IO.File]::ReadAllBytes("$dir\fragments.mp4")
[Array]::Resize([ref]$bytes, $bytes.Length - 7512)
[IO.File]::WriteAllBytes("$dir\short.mp4", $bytes)
Test-RecordingFile r short repaired
foreach ($file in 'ordinary','sw-final','recovered','repaired') {
    if ([Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes("$dir\$file.mp4")).Contains('moof')) {throw 'Still fragmented'}
}
Build-RecordingTest audio
& "$dir\audio.exe"
if ($LASTEXITCODE) {throw 'Audio clock test failed'}

Build-RecordingTest screen
& "$dir\screen.exe" "$dir\pattern.mp4" "$dir\output.mp4" 6
if ($LASTEXITCODE) {throw 'Video and audio sync test failed'}


Build-RecordingTest worker
function Test-RecordingPipe([string]$mode,[int]$expected) {
    $p=[Diagnostics.Process]::new()
    $p.StartInfo.FileName=Join-Path $dir 'worker.exe'
    $p.StartInfo.WorkingDirectory=$dir
    $p.StartInfo.Arguments="$mode.mp4 $mode-saved.mp4"
    $p.StartInfo.UseShellExecute=$false
    $p.StartInfo.CreateNoWindow=$true
    $p.StartInfo.RedirectStandardInput=$true
    $p.StartInfo.RedirectStandardOutput=$true
    [void]$p.Start()
    $reader=[IO.BinaryReader]::new($p.StandardOutput.BaseStream)
    if ($reader.ReadUInt32() -ne 1) { throw 'Not ready' }
    if ($mode -ne 'cancel') {
        $p.StandardInput.BaseStream.WriteByte(66)
        $p.StandardInput.BaseStream.Flush()
        Start-Sleep -Milliseconds 6200
    }
    switch ($mode) {
        'crash' {$p.Kill()}
        'lost' {$p.StandardInput.Close()}
        default {$p.StandardInput.BaseStream.WriteByte(83);$p.StandardInput.BaseStream.Flush()}
    }
    if (!$p.WaitForExit(15000)) {throw 'worker timeout'}
    if ($mode -eq 'crash') { Test-RecordingFile r crash crash-recovered }
    elseif ($p.ExitCode -ne $expected) { throw "$mode failed: $($p.ExitCode)" }
    if ($mode -eq 'cancel' -and (Test-Path "$dir\cancel.mp4")) {throw 'cancel left a file'}
    Write-Output "$mode passed"
}
Test-RecordingPipe stop 0
Test-RecordingPipe cancel 1
Test-RecordingPipe lost 7
Test-RecordingPipe crash -1

if ($env:KAKITASHI_RECORD_LONG -eq '1') {
    & "$dir\screen.exe" "$dir\ten.mp4" "$dir\ten-final.mp4" 600 paced
    if ($LASTEXITCODE) {throw 'Real-time 1080p timing test failed'}
    & "$dir\screen.exe" "$dir\half-hour.mp4" "$dir\half-hour-final.mp4" 1800
    if ($LASTEXITCODE) {throw 'Half-hour synthetic clock test failed'}
}
if ($env:KAKITASHI_RECORD_LIMIT -eq '1') {
    Build-RecordingTest limit
    & "$dir\limit.exe" "$dir\limit.mp4" "$dir\limit-final.mp4"
    if ($LASTEXITCODE) {throw '3.5 GB test failed'}
}
if ($env:KAKITASHI_RECORD_CYCLES -eq '1') {
    $env:KAKITASHI_TEST_DIR=$dir
    cargo test --locked --offline --release -p kakitashi -- --ignored --exact record::tests::ten_isolated_recordings
    if ($LASTEXITCODE) {throw 'Repeated recording test failed'}
}
