# Installs or updates heffatron2000 on Windows and puts the ht2 command on PATH.
#
#   irm https://raw.githubusercontent.com/OliverHeffernan/heffatron2000/main/scripts/install.ps1 | iex
#
# Run it again to update to the latest release.
# Set HT2_RELEASE_URL to download from somewhere else (for testing).

# iex runs this in the user's session, so everything lives in a script block
# that returns or throws instead of calling exit.
& {
    $ErrorActionPreference = 'Stop'
    $default = 'https://github.com/OliverHeffernan/heffatron2000/releases/latest/download'
    $base = if ($env:HT2_RELEASE_URL) { $env:HT2_RELEASE_URL.TrimEnd('/') } else { $default }
    $asset = 'heffatron2000-windows-x64-setup.exe'

    # Tauri's NSIS installer saves its install folder as the default value of
    # HKCU\Software\<manufacturer>\<product> (the manufacturer defaults to the
    # identifier's second part); without it, it installs to %LOCALAPPDATA%\<product>.
    function Get-InstallDir {
        $saved = Get-ItemProperty -Path 'HKCU:\Software\heffatron2000\heffatron2000' -ErrorAction SilentlyContinue
        if ($saved -and $saved.'(default)') { return $saved.'(default)' }
        Join-Path $env:LOCALAPPDATA 'heffatron2000'
    }

    if ($env:OS -ne 'Windows_NT') { throw 'This installer is for Windows. On macOS use install.sh.' }
    # The machine-wide value is the native architecture, even when this PowerShell is emulated.
    $arch = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager\Environment').PROCESSOR_ARCHITECTURE
    if ($arch -eq 'ARM64') {
        Write-Host 'heffatron2000 is built for x64 only; on this ARM64 PC it runs under Windows x64 emulation.'
    } elseif ($arch -ne 'AMD64') {
        throw "heffatron2000 needs 64-bit Windows (this PC reports $arch)."
    }
    if ($PSVersionTable.PSVersion.Major -lt 6) {
        [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
    }

    $exe = Join-Path (Get-InstallDir) 'margin.exe'
    # The silent installer would close a running copy without asking.
    $running = Get-Process -Name margin -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq $exe }
    if ($running) { throw "heffatron2000 is running from $exe. Quit heffatron2000 first, then run this again." }
    $uninstall = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\heffatron2000' -ErrorAction SilentlyContinue
    $previous = if ($uninstall) { $uninstall.DisplayVersion } else { $null }

    $tmp = Join-Path ([IO.Path]::GetTempPath()) "ht2-install-$([Guid]::NewGuid())"
    New-Item -ItemType Directory -Path $tmp | Out-Null
    try {
        # WebClient works in 5.1 and 7, shows no slow progress bar, and accepts file:// URLs.
        $web = New-Object Net.WebClient
        $manifest = Join-Path $tmp 'latest.json'
        $web.DownloadFile("$base/latest.json", $manifest)
        $version = (Get-Content -Raw -Path $manifest | ConvertFrom-Json).version
        if (-not $version) { throw 'Could not read the version from latest.json.' }

        Write-Host "Downloading heffatron2000 $version..."
        $setup = Join-Path $tmp $asset
        $web.DownloadFile("$base/$asset", $setup)

        Write-Host 'Running the installer...'
        $process = Start-Process -FilePath $setup -ArgumentList '/S' -Wait -PassThru
        if ($process.ExitCode -ne 0) { throw "The installer failed with exit code $($process.ExitCode)." }
    } finally {
        Remove-Item -Recurse -Force -Path $tmp -ErrorAction SilentlyContinue
    }

    $dir = Get-InstallDir
    $exe = Join-Path $dir 'margin.exe'
    if (-not (Test-Path -LiteralPath $exe)) { throw "The installer finished, but $exe is missing." }
    # margin.exe is a GUI program that attaches to this console; -Wait makes PowerShell wait for it.
    $process = Start-Process -FilePath $exe -ArgumentList '--cli', 'install' -Wait -NoNewWindow -PassThru
    if ($process.ExitCode -ne 0) { throw "heffatron2000 is installed, but installing ht2 failed (exit code $($process.ExitCode))." }
    # The command above adds this to the user PATH for new terminals; this one needs it too.
    $bin = Join-Path $env:LOCALAPPDATA 'heffatron2000\bin'
    if (($env:Path -split ';') -notcontains $bin) { $env:Path = "$bin;$env:Path" }

    Write-Host ''
    if ($previous) {
        Write-Host "Updated heffatron2000 from $previous to $version in $dir."
    } else {
        Write-Host "Installed heffatron2000 $version in $dir."
    }
    Write-Host 'Open it from the Start menu. ht2 works in this window and in new terminals.'
    Write-Host ''
    Write-Host 'Note: the installer is not code-signed. Installing from PowerShell like this does not show a'
    Write-Host 'SmartScreen prompt, but if you download the installer in a browser, SmartScreen may warn'
    Write-Host 'before it runs: choose More info, then Run anyway.'
}
