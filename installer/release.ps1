# The keys that sign a release (src\renew.rs), with Windows' own cryptography. release.py starts it.
#   -Make <folder> <n>       a new key pair: key-<n>.dat, locked for this Windows account, and with -Spare also spare-key.txt, to be kept somewhere else.
#                            Prints the public half. Never writes over a key that is there
#   -Sign <folder> <n> <file>   prints the signature of that file's bytes, made with key-<n>.dat
param([switch]$Make, [switch]$Sign, [switch]$Spare, [string]$Folder, [int]$N, [string]$File)
$ErrorActionPreference = 'Stop'; Add-Type -AssemblyName System.Security, System.Core
function Get-Hex($b) { -join ($b | ForEach-Object { $_.ToString('x2') }) }
$key = Join-Path $Folder "key-$N.dat"
if ($Make) {
    if (Test-Path $key) { throw "There is a key $N already." }
    $p = New-Object Security.Cryptography.CngKeyCreationParameters
    $p.ExportPolicy = [Security.Cryptography.CngExportPolicies]::AllowPlaintextExport
    $k = [Security.Cryptography.CngKey]::Create([Security.Cryptography.CngAlgorithm]::ECDsaP256, [NullString]::Value, $p)          # (without a name it is in memory only; $null would become a name)
    $b = $k.Export([Security.Cryptography.CngKeyBlobFormat]::EccPrivateBlob)
    [IO.File]::WriteAllBytes($key, [Security.Cryptography.ProtectedData]::Protect($b, $null, 'CurrentUser'))
    if ($Spare) { [IO.File]::WriteAllText((Join-Path $Folder 'spare-key.txt'), "Vabrik: the spare key that may sign releases. Keep it away from this PC and show it to nobody.`r`n" + [Convert]::ToBase64String($b) + "`r`n") }
    Get-Hex ($k.Export([Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob)[8..71])
}
if ($Sign) {
    $b = [Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($key), $null, 'CurrentUser')
    $e = New-Object Security.Cryptography.ECDsaCng ([Security.Cryptography.CngKey]::Import($b, [Security.Cryptography.CngKeyBlobFormat]::EccPrivateBlob))
    $e.HashAlgorithm = [Security.Cryptography.CngAlgorithm]::Sha256
    Get-Hex ($e.SignData([IO.File]::ReadAllBytes($File)))
}
