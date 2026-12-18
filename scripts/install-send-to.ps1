param([Parameter(Mandatory=$true)][string]$Executable)
$ErrorActionPreference = "Stop"
$target = (Resolve-Path -LiteralPath $Executable).Path
$directory = [Environment]::GetFolderPath("SendTo")
$shell = New-Object -ComObject WScript.Shell
$shortcut = $shell.CreateShortcut((Join-Path $directory 'Bloop.lnk'))
$shortcut.TargetPath = $target
$shortcut.WorkingDirectory = Split-Path -Parent $target
$shortcut.Save()

# Per-user legacy context menu. Windows 11 exposes it in Show more options.
foreach ($kind in @('*','Directory')) {
    $verb = "Software\Classes\$kind\shell\Bloop.Send"
    $key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey($verb)
    try {
        $key.SetValue('', 'Send with Bloop')
        $key.SetValue('Icon', ('"{0}",0' -f $target))
        $command = $key.CreateSubKey('command')
        try { $command.SetValue('', ('"{0}" "%1"' -f $target)) }
        finally { $command.Dispose() }
    } finally { $key.Dispose() }
}
