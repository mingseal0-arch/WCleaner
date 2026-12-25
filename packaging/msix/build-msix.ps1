param(
    [Parameter(Mandatory = $true)]
    [string]$ExePath,

    [Parameter(Mandatory = $true)]
    [string]$OutputMsix,

    [string]$Version = "1.0.0.0",
    [string]$IdentityName = "WCleaner.OpenSource.Preview",
    [string]$Publisher = "CN=WCleaner Open Source",
    [string]$PublisherDisplayName = "WCleaner Open Source"
)

$ErrorActionPreference = "Stop"

if (-not (Test-Path -LiteralPath $ExePath)) {
    throw "Executable not found: $ExePath"
}

if ($Version -notmatch '^\d+\.\d+\.\d+\.\d+$') {
    throw "MSIX Version must be four numeric parts (e.g. 1.0.0.0), got: $Version"
}

$scriptDir = Split-Path -Parent $MyInvocation.MyCommand.Path
$templatePath = Join-Path $scriptDir "AppxManifest.xml.template"
$assetsSrc = Join-Path $scriptDir "Assets"

if (-not (Test-Path -LiteralPath $templatePath)) {
    throw "Manifest template not found: $templatePath"
}

# Locate latest Windows SDK x64 bin folder dynamically
$sdkRoot = "C:\Program Files (x86)\Windows Kits\10\bin"
$sdkBins = Get-ChildItem -Path $sdkRoot -Directory -ErrorAction SilentlyContinue |
    Where-Object { $_.Name -match '^\d+\.\d+\.\d+\.\d+$' } |
    Sort-Object { [version]$_.Name } -Descending

$makeAppx = $null
$makePri = $null
foreach ($dir in $sdkBins) {
    $candidate = Join-Path $dir.FullName "x64\makeappx.exe"
    if (Test-Path -LiteralPath $candidate) {
        $makeAppx = $candidate
        $priCandidate = Join-Path $dir.FullName "x64\makepri.exe"
        if (Test-Path -LiteralPath $priCandidate) {
            $makePri = $priCandidate
        }
        break
    }
}

if (-not $makeAppx) {
    throw "makeappx.exe not found under $sdkRoot. Install Windows 10/11 SDK."
}

$outDir = Split-Path -Parent ([System.IO.Path]::GetFullPath($OutputMsix))
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

$stageDir = Join-Path ([System.IO.Path]::GetTempPath()) ("wcleaner-msix-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path (Join-Path $stageDir "Assets") | Out-Null

try {
    Copy-Item -LiteralPath $ExePath -Destination (Join-Path $stageDir "WCleaner.exe") -Force

    # Copy package visual assets (exclude Partner Center store listing icon)
    Get-ChildItem -LiteralPath $assetsSrc -Filter "*.png" |
        Where-Object { $_.Name -notlike "StoreListingIcon-*" } |
        ForEach-Object {
            Copy-Item -LiteralPath $_.FullName -Destination (Join-Path $stageDir "Assets\$($_.Name)") -Force
        }

    # XML-escape identity fields
    $escName = [System.Security.SecurityElement]::Escape($IdentityName)
    $escPub = [System.Security.SecurityElement]::Escape($Publisher)
    $escDisplay = [System.Security.SecurityElement]::Escape($PublisherDisplayName)

    $manifest = Get-Content -LiteralPath $templatePath -Raw -Encoding UTF8
    $manifest = $manifest.Replace("__PACKAGE_IDENTITY_NAME__", $escName)
    $manifest = $manifest.Replace("__PACKAGE_PUBLISHER__", $escPub)
    $manifest = $manifest.Replace("__PUBLISHER_DISPLAY_NAME__", $escDisplay)
    $manifest = $manifest.Replace("__VERSION__", $Version)

    $utf8NoBom = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText((Join-Path $stageDir "AppxManifest.xml"), $manifest, $utf8NoBom)

    # Generate resources.pri so scale-* and targetsize-* asset qualifiers resolve cleanly
    if ($makePri) {
        $priConfig = Join-Path $stageDir "priconfig.xml"
        & $makePri createconfig /cf $priConfig /dq zh-CN_en-US /o
        if ($LASTEXITCODE -ne 0) {
            throw "makepri createconfig failed with exit code $LASTEXITCODE"
        }
        & $makePri new /pr $stageDir /cf $priConfig /mn (Join-Path $stageDir "AppxManifest.xml") /of (Join-Path $stageDir "resources.pri") /o
        if ($LASTEXITCODE -ne 0) {
            throw "makepri new failed with exit code $LASTEXITCODE"
        }
        Remove-Item -LiteralPath $priConfig -Force
    }

    if (Test-Path -LiteralPath $OutputMsix) {
        Remove-Item -LiteralPath $OutputMsix -Force
    }

    & $makeAppx pack /d $stageDir /p $OutputMsix /o
    if ($LASTEXITCODE -ne 0) {
        throw "makeappx pack failed with exit code $LASTEXITCODE"
    }

    Write-Host "MSIX built successfully: $OutputMsix"
}
finally {
    if (Test-Path -LiteralPath $stageDir) {
        Remove-Item -LiteralPath $stageDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
