# Checks the code signatures of a Windows release before it is published (release.yml, sign-test.yml).
# Every program given, and every program inside the packages and zips given (Velopack's .nupkg is a zip),
# must have a valid Authenticode signature with a timestamp: a program that vpk left unsigned stops the
# release here. vpk leaves a program that is already signed as it is, so more than one signer is only a
# warning (the list says who signed what).
#
#   pwsh scripts/check_signatures.ps1 Releases/rustypad-win-x64-Setup.exe Releases/rustypad-0.9.0-win-x64-full.nupkg
#
# Wildcards are allowed. Windows only (Get-AuthenticodeSignature checks the chain with Windows' own store).
param(
    [Parameter(Mandatory = $true, ValueFromRemainingArguments = $true)]
    [string[]]$Path
)
$ErrorActionPreference = 'Stop'

$work = Join-Path ([IO.Path]::GetTempPath()) "rustypad-signatures-$([Guid]::NewGuid())"
New-Item -ItemType Directory $work | Out-Null
try {
    $programs = @()
    $i = 0
    foreach ($p in $Path) {
        $found = @(Get-ChildItem -Path $p -File -ErrorAction SilentlyContinue)
        if ($found.Count -eq 0) { throw "nothing matches $p" }
        foreach ($f in $found) {
            if ($f.Extension -in '.exe', '.dll') {
                $programs += [pscustomobject]@{ Name = $f.Name; File = $f.FullName }
            } elseif ($f.Extension -in '.zip', '.nupkg') {
                $i++
                $dir = Join-Path $work "$i"
                # Expand-Archive only takes .zip names
                $zip = Join-Path $work "$i.zip"
                Copy-Item $f.FullName $zip
                Expand-Archive $zip $dir
                $inside = @(Get-ChildItem $dir -Recurse -File | Where-Object Extension -in '.exe', '.dll')
                if ($inside.Count -eq 0) { throw "$($f.Name) has no programs in it" }
                foreach ($e in $inside) {
                    $programs += [pscustomobject]@{ Name = "$($f.Name): $($e.FullName.Substring($dir.Length + 1))"; File = $e.FullName }
                }
            } else {
                throw "$($f.Name): not a program, package or zip"
            }
        }
    }

    $failed = 0
    $signers = @{}
    foreach ($p in $programs) {
        $sig = Get-AuthenticodeSignature -FilePath $p.File
        $signer = $sig.SignerCertificate
        $problem = if ($sig.Status -ne 'Valid') { "$($sig.Status): $($sig.StatusMessage)" }
                   elseif (-not $sig.TimeStamperCertificate) { 'signed without a timestamp' }
        if ($signer) { $signers[$signer.Thumbprint] = $signer.Subject }
        if ($problem) {
            $failed++
            Write-Output "::error::$($p.Name): $problem"
        } else {
            Write-Output "ok  $($p.Name)  ($($signer.GetNameInfo('SimpleName', $false)), timestamp by $($sig.TimeStamperCertificate.GetNameInfo('SimpleName', $false)))"
        }
    }
    if ($failed -gt 0) { exit 1 }
    $list = ($signers.GetEnumerator() | ForEach-Object { "$($_.Value) (certificate $($_.Key))" }) -join '; '
    if ($signers.Count -gt 1) { Write-Output "::warning::signed by more than one certificate: $list" }
    Write-Output "All $($programs.Count) programs are signed and timestamped. Signers: $list"
} finally {
    Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
}
