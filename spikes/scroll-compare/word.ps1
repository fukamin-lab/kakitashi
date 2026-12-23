# SPDX-License-Identifier: Apache-2.0
param([switch]$Consent172, [string[]]$Methods = @("off","wgc","dxgi","cap","gdi"))
$ErrorActionPreference = "Stop"
if (!$Consent172) { throw "Interactive test approval required" }
$word = New-Object -ComObject Word.Application
try {
    $doc = $word.Documents.Add()
    $doc.Content.Text = ((1..450 | ForEach-Object {
        "S0   $_     $($_*89103)    =   $('x'*($_%24))    Scroll test $_"
    }) -join [char]13)
    $word.Visible = $true
    $word.WindowState = 1
    $view = $doc.ActiveWindow
    $view.View.Type = 1
    $view.View.Zoom.Percentage = 100
    $doc.Activate()
    Start-Sleep -Seconds 4
    foreach ($method in $Methods) {
        $view.VerticalPercentScrolled = 0
        Start-Sleep -Seconds 3
        Write-Output "start $($view.VerticalPercentScrolled)%"
        python -u "$PSScriptRoot/run.py" --consent-17-2 word $view.Hwnd $method
        if ($LASTEXITCODE) { throw "Word measurement stopped" }
        Start-Sleep -Seconds 2
        Write-Output "end $($view.VerticalPercentScrolled)%"
    }
} finally {
    if ($doc) { $doc.Close(0) }
    if ($word.Documents.Count -eq 0) { $word.Quit(0) }
}
