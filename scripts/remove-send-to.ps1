$ErrorActionPreference = "Stop"
foreach ($kind in @('*','Directory')) {
    [Microsoft.Win32.Registry]::CurrentUser.DeleteSubKeyTree("Software\Classes\$kind\shell\Bloop.Send", $false)
}
$link = Join-Path ([Environment]::GetFolderPath("SendTo")) "Bloop.lnk"
if (Test-Path -LiteralPath $link) { Remove-Item -LiteralPath $link }
