param([Parameter(Mandatory=$true)][string]$Executable)
$ErrorActionPreference = "Stop"
$target = (Resolve-Path -LiteralPath $Executable).Path
$directory = [Environment]::GetFolderPath("SendTo")
$shell = New-Object -ComObject WScript.Shell
$shortcut = $shell.CreateShortcut((Join-Path $directory 'Bloop.lnk'))
$shortcut.TargetPath = $target
$shortcut.WorkingDirectory = Split-Path -Parent $target
$shortcut.Save()
