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
