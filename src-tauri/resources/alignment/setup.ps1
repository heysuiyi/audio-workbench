param([Parameter(Mandatory = $true)][Alias('Home')][string]$RuntimeHome, [string]$Python = '')
$ErrorActionPreference = 'Stop'
if ($RuntimeHome -notmatch '^(?:[A-Za-z]:[\\/]|\\\\[^\\]+\\[^\\]+)') { throw 'Home must be an absolute directory.' }
function Invoke-Checked {
    param([string]$Executable, [string[]]$Arguments)
    & $Executable @Arguments
    if ($LASTEXITCODE -ne 0) { throw "Alignment setup failed (exit $LASTEXITCODE)." }
}
if ($Python) {
    $Bootstrap = $Python
    $Prefix = @()
} else {
    $Bootstrap = 'py'
    $Prefix = @('-3.11')
}
Invoke-Checked $Bootstrap ($Prefix + @('-c', 'import sys, struct; assert sys.version_info[:2] == (3,11) and struct.calcsize(chr(80)) == 8'))
Invoke-Checked $Bootstrap ($Prefix + @('-m', 'venv', (Join-Path $RuntimeHome 'venv')))
$Python = Join-Path $RuntimeHome 'venv/Scripts/python.exe'
Invoke-Checked $Python @('-m', 'pip', 'install', '--index-url', 'https://download.pytorch.org/whl/cpu', 'torch==2.8.0', 'torchaudio==2.8.0', 'torchvision==0.23.0')
Invoke-Checked $Python @('-m', 'pip', 'install', '-r', (Join-Path $PSScriptRoot 'requirements.txt'))
Invoke-Checked $Python @('-m', 'pip', 'check')
Invoke-Checked $Python @((Join-Path $PSScriptRoot 'prepare.py'), '--home', $RuntimeHome)
Write-Host 'Local alignment environment is ready. Set AUDIO_WORKBENCH_ALIGN_HOME to this absolute directory.'
