# Installs WebGBT for the current Windows user, without administrator rights:
#   irm https://raw.githubusercontent.com/brutalstein/webgbt/main/scripts/install.ps1 | iex
& {
    $ErrorActionPreference = 'Stop'
    $ProgressPreference = 'SilentlyContinue'
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

    $arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'aarch64' } else { 'x86_64' }
    $file = "webgbt-$arch-pc-windows-msvc.zip"
    $from = 'https://github.com/brutalstein/webgbt/releases/latest/download'
    $folder = Join-Path $env:LOCALAPPDATA 'Programs\webgbt'
    $temp = Join-Path ([IO.Path]::GetTempPath()) ("webgbt-" + [Guid]::NewGuid().ToString('N'))

    New-Item -ItemType Directory -Path $temp | Out-Null
    try {
        Invoke-WebRequest "$from/$file" -OutFile "$temp\$file" -UseBasicParsing
        Invoke-WebRequest "$from/SHA256SUMS.txt" -OutFile "$temp\sums.txt" -UseBasicParsing
        $line = Get-Content "$temp\sums.txt" | Where-Object { $_ -match "\s\*?$([regex]::Escape($file))$" }
        $hash = (Get-FileHash "$temp\$file" -Algorithm SHA256).Hash
        if (-not $line -or ($line -split '\s+')[0] -ne $hash) { throw "The downloaded file does not match its checksum. Nothing was installed." }
        Expand-Archive "$temp\$file" -DestinationPath "$temp\files"
        New-Item -ItemType Directory -Path $folder -Force | Out-Null
        try { Copy-Item "$temp\files\*" $folder -Force } catch { throw "WebGBT is still running. Close it with Ctrl+C in its window, then try again." }
    } finally {
        Remove-Item $temp -Recurse -Force -ErrorAction SilentlyContinue
    }

    $path = [Environment]::GetEnvironmentVariable('Path', 'User')
    if (($path -split ';') -notcontains $folder) {
        [Environment]::SetEnvironmentVariable('Path', (@($path, $folder) | Where-Object { $_ }) -join ';', 'User')
    }
    if (($env:Path -split ';') -notcontains $folder) { $env:Path += ";$folder" }
    Write-Host "Installed $(& "$folder\webgbt.exe" --version). Start with:  webgbt open <your project folder> --write --commands"
}
